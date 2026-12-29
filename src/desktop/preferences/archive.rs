//! Local history browser. List and detail pages share keyboard and pointer actions.
use super::{Action, App, Area, Art, EDGE, Edit, INK, PAPER, SECONDARY, SOFT, WARNING, mix};
use crate::desktop::{Chord, System, history::MAX_LIMIT};

pub(super) const HEIGHT: u32 = 684;
const ROWS: usize = 5;
const LINES: usize = 19;
const LIMIT: Area = [306., 145., 79., 36.];
const APPLY: Area = [391., 145., 57., 36.];
const PREV: Area = [332., 573., 53., 34.];
const NEXT: Area = [395., 573., 53., 34.];
const BACK: Area = [20., 631., 116., 38.];
const CLEAR: Area = [272., 631., 181., 38.];
const RED: u32 = 0xff9f9f;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Command {
    Back,
    Enable,
    Limit,
    Apply,
    Page(bool),
    Detail(usize),
    Copy(usize),
    Remove(usize),
    Clear,
    Confirm,
}

#[derive(Default)]
pub(crate) struct View {
    pub(crate) open: bool,
    page: usize,
    detail: Option<usize>,
    lines: Vec<String>,
    text_page: usize,
    confirm: Option<Command>,
    feedback: &'static str,
}
impl View {
    pub(super) fn confirming(&self) -> bool {
        self.confirm.is_some()
    }
}

fn pages(a: &App) -> (usize, usize) {
    let v = &a.prefs.archive;
    if v.detail.is_some() {
        (v.text_page, v.lines.len().div_ceil(LINES).max(1))
    } else {
        (v.page, a.history.items.len().div_ceil(ROWS).max(1))
    }
}
fn row(idx: usize) -> [Area; 3] {
    let y = 237. + (idx % ROWS) as f32 * 64.;
    [
        [22., y, 350., 60.],
        [375., y + 12., 36., 36.],
        [417., y + 12., 36., 36.],
    ]
}
fn detail_buttons() -> [Area; 2] {
    [[375., 632., 36., 36.], [417., 632., 36., 36.]]
}
fn show_clear(a: &App) -> bool {
    !a.history.items.is_empty() || a.history.error.is_some()
}

pub(super) fn controls(a: &App) -> Vec<(Action, Area)> {
    use Command::*;
    let v = &a.prefs.archive;
    let mut list = Vec::new();
    let mut add = |cmd, area| list.push((Action::Archive(cmd), area));
    if v.confirm.is_some() {
        add(Back, BACK);
        add(Confirm, CLEAR);
    } else {
        if let Some(i) = v.detail {
            let [copy, del] = detail_buttons();
            add(Copy(i), copy);
            add(Remove(i), del);
        } else {
            add(Enable, [24., 78., 428., 57.]);
            if matches!(a.prefs.edit, Edit::Limit(_)) {
                add(Limit, LIMIT);
                add(Apply, APPLY);
            } else {
                add(Limit, [LIMIT[0], LIMIT[1], 142., 36.]);
            }
            for i in v.page * ROWS..((v.page + 1) * ROWS).min(a.history.items.len()) {
                let [text, copy, del] = row(i);
                add(Detail(i), text);
                add(Copy(i), copy);
                add(Remove(i), del);
            }
            if show_clear(a) {
                add(Clear, CLEAR);
            }
        }
        let (page, total) = pages(a);
        if page > 0 {
            add(Page(false), PREV);
        }
        if page + 1 < total {
            add(Page(true), NEXT);
        }
        add(Back, BACK);
    }
    list.push((Action::Dismiss, [428., 8., 40., 38.]));
    list
}

pub(super) fn type_limit(a: &mut App, key: Chord) -> Option<Action> {
    let Edit::Limit(s) = &mut a.prefs.edit else {
        return None;
    };
    match key.key {
        8 => {
            s.pop();
        }
        13 => return Some(Action::Archive(Command::Apply)),
        9 => {
            a.prefs.focus = Some(Action::Archive(Command::Apply));
        }
        48..=57 | 96..=105 if key.mods == 0 && s.len() < 4 => {
            s.push((if key.key >= 96 { key.key - 48 } else { key.key }) as u8 as char);
        }
        _ => {}
    }
    a.prefs.archive.feedback = "";
    None
}

fn wrap(art: &Art, text: &str, width: f32, sz: f32, max: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut rest = text;
    while !rest.is_empty() && lines.len() < max {
        let mut end = 0;
        let mut space = 0;
        for (next, w) in art.advances(rest, sz, 0) {
            if w > width && end > 0 {
                break;
            }
            if rest.as_bytes()[next - 1] == b' ' {
                space = next;
            }
            end = next;
        }
        if end < rest.len() && space > 0 {
            end = space;
        }
        if lines.len() + 1 == max && end < rest.len() {
            lines.push(art.fit(rest, sz, 0, width));
            break;
        }
        lines.push(rest[..end].trim_end().to_owned());
        rest = rest[end..].trim_start();
    }
    lines
}

pub(crate) fn act(a: &mut App, os: &mut impl System, cmd: Command) {
    use Command::*;
    let v = &mut a.prefs.archive;
    v.feedback = "";
    let confirmed = cmd == Confirm;
    let cmd = if let Some(waiting) = v.confirm.take() {
        if !confirmed {
            a.prefs.edit = Edit::Idle;
            return;
        }
        waiting
    } else {
        cmd
    };
    if !matches!(cmd, Apply | Back | Limit) {
        a.prefs.edit = Edit::Idle;
    }
    match cmd {
        Back => {
            if matches!(a.prefs.edit, Edit::Limit(_)) {
                a.prefs.edit = Edit::Idle;
            } else if v.detail.take().is_some() {
                v.lines.clear();
                v.text_page = 0;
            } else {
                a.act(Action::Settings, os);
                return;
            }
        }
        Enable => {
            a.history.enabled = !a.history.enabled;
            a.save();
        }
        Limit => a.prefs.edit = Edit::Limit(String::new()),
        Apply => {
            let Edit::Limit(s) = &a.prefs.edit else {
                return;
            };
            let Some(n) = s
                .parse::<usize>()
                .ok()
                .filter(|n| (1..=MAX_LIMIT).contains(n))
            else {
                v.feedback = "Введите число от 1 до 1000";
                return;
            };
            if n < a.history.items.len() && !confirmed {
                v.confirm = Some(Apply);
                return;
            }
            if a.history.set_limit(n) {
                a.prefs.edit = Edit::Idle;
                v.page = 0;
                v.feedback = "Лимит сохранён";
                a.save();
            }
        }
        Page(forward) => {
            let (page, total) = pages(a);
            let next = if forward {
                (page + 1).min(total - 1)
            } else {
                page.saturating_sub(1)
            };
            if a.prefs.archive.detail.is_some() {
                a.prefs.archive.text_page = next;
            } else {
                a.prefs.archive.page = next;
            }
        }
        Detail(i) => {
            if let Some(text) = a.history.items.get(i) {
                v.detail = Some(i);
                v.text_page = 0;
                v.lines = wrap(&Art::new(1, 1, 1.), text, 412., 16., usize::MAX);
            }
        }
        Copy(i) => {
            if let Some(t) = a.history.items.get(i) {
                v.feedback = match os.copy(t) {
                    Ok(()) => "Скопировано",
                    Err(e) => e,
                };
            }
        }
        Remove(_) | Clear => {
            if !confirmed {
                v.confirm = Some(cmd);
                a.prefs.focus = None;
                a.prefs.over = None;
                return;
            }
            let idx = if let Remove(i) = cmd { Some(i) } else { None };
            let latest = idx.unwrap_or(0) == 0 && a.history.items.first() == Some(&a.last_text);
            if a.history.delete(idx) {
                if latest {
                    a.last_text.clear();
                }
                v.detail = None;
                v.lines.clear();
                v.text_page = 0;
                v.page = v.page.min(a.history.items.len().saturating_sub(1) / ROWS);
                v.feedback = if idx.is_none() {
                    "История очищена"
                } else {
                    "Запись удалена"
                };
            }
        }
        Confirm => {}
    }
    a.prefs.over = None;
}

fn button(art: &mut Art, a: &App, cmd: Command, r: Area, text: &str, color: u32) {
    art.link(a, Action::Archive(cmd), r);
    art.center(text, r, 13.5, 1, color);
}

fn icons(art: &mut Art, a: &App, i: usize, copy: Area, del: Area) {
    let c = Action::Archive(Command::Copy(i));
    let d = Action::Archive(Command::Remove(i));
    art.link(a, c, copy);
    art.link(a, d, del);
    let x = copy[0] + 18.;
    let y = copy[1] + 18.;
    let tint = a.tint();
    art.cv.line(
        &[
            (x - 5., y + 3.),
            (x - 7., y + 3.),
            (x - 7., y - 7.),
            (x + 3., y - 7.),
            (x + 3., y - 5.),
        ],
        1.6,
        tint,
    );
    art.cv.rect([x - 4., y - 4., 12., 12.], 2.7, tint);
    let bg = if a.prefs.pressed == Some(c) {
        EDGE
    } else if a.prefs.over == Some(c) || a.prefs.focus == Some(c) {
        SOFT
    } else {
        PAPER
    };
    art.cv.rect([x - 2.4, y - 2.4, 8.8, 8.8], 1.3, bg);
    let x = del[0] + 18.;
    let color = if a.prefs.over == Some(d) || a.prefs.focus == Some(d) {
        RED
    } else {
        SECONDARY
    };
    art.cv
        .line(&[(x - 7.5, y - 5.), (x + 7.5, y - 5.)], 1.6, color);
    art.cv.line(
        &[
            (x - 3., y - 5.),
            (x - 2., y - 8.),
            (x + 2., y - 8.),
            (x + 3., y - 5.),
        ],
        1.5,
        color,
    );
    art.cv.line(
        &[
            (x - 5.8, y - 5.),
            (x - 5., y + 7.),
            (x + 5., y + 7.),
            (x + 5.8, y - 5.),
        ],
        1.6,
        color,
    );
    for dx in [-2., 2.] {
        art.cv
            .line(&[(x + dx, y - 1.6), (x + dx, y + 4.)], 1.3, color);
    }
}

fn tooltip(art: &mut Art, a: &App) {
    let (i, index, label) = match a.prefs.over.or(a.prefs.focus) {
        Some(Action::Archive(Command::Copy(i))) => (i, 0, "Копировать"),
        Some(Action::Archive(Command::Remove(i))) => (i, 1, "Удалить"),
        _ => return,
    };
    let v = &a.prefs.archive;
    let area = if v.detail == Some(i) {
        detail_buttons()[index]
    } else if v.detail.is_none() && i / ROWS == v.page && i < a.history.items.len() {
        row(i)[index + 1]
    } else {
        return;
    };
    let w = art.text_width(label, 13., 1).ceil() + 22.;
    let left = (area[0] + 18. - w / 2.).min(460. - w);
    let tip = [left, area[1] - 34., w, 28.];
    art.cv.rect(tip, 7., INK);
    art.center(label, tip, 13., 1, PAPER);
}

pub(super) fn render(art: &mut Art, a: &App) {
    use Command::*;
    let v = &a.prefs.archive;
    let tint = a.tint();
    art.cv.rect([28., 618., 420., 1.], 0., EDGE);
    if let Some(cmd) = v.confirm {
        let (title, subtitle) = match cmd {
            Apply => (
                "Уменьшить лимит?",
                "Самые старые записи сверх лимита будут удалены.",
            ),
            Clear => (
                "Очистить историю?",
                "Все сохранённые диктовки будут удалены.",
            ),
            _ => (
                "Удалить запись?",
                "Текст этой диктовки будет удалён из истории.",
            ),
        };
        art.center(title, [16., 250., 444., 44.], 22., 2, INK);
        art.center(subtitle, [16., 300., 444., 36.], 14., 0, SECONDARY);
        button(art, a, Back, BACK, "Отмена", INK);
        button(art, a, Confirm, CLEAR, "Подтвердить", RED);
        return;
    }
    if let Some(i) = v.detail {
        art.text(
            &format!("Диктовка № {}", a.history.items.len() - i),
            28.,
            102.,
            14.,
            1,
            tint,
        );
        for (line, t) in v
            .lines
            .iter()
            .skip(v.text_page * LINES)
            .take(LINES)
            .enumerate()
        {
            art.text(t, 28., 138. + line as f32 * 23., 16., 0, INK);
        }
        let [copy, del] = detail_buttons();
        icons(art, a, i, copy, del);
    } else {
        art.text("Сохранять диктовки", 28., 96., 16., 1, INK);
        let hint = if !a.history.enabled && !a.history.items.is_empty() {
            "Новые записи не добавляются. Старые сохранены."
        } else if cfg!(windows) {
            "Только текст, зашифрованный в профиле Windows."
        } else {
            "Только текст в локальном файле профиля."
        };
        art.text(hint, 28., 119., 13., 0, SECONDARY);
        art.switch(a, Action::Archive(Enable), a.history.enabled, 106.);
        art.text("Лимит записей", 28., 154., 15., 1, INK);
        art.text("От 1 до 1000", 28., 175., 13., 0, SECONDARY);
        let editing = matches!(a.prefs.edit, Edit::Limit(_));
        art.field(a, Action::Archive(Limit), LIMIT, editing);
        if let Edit::Limit(s) = &a.prefs.edit {
            art.center(&format!("{s}|"), LIMIT, 14., 3, tint);
            button(art, a, Apply, APPLY, "ОК", tint);
        } else {
            art.center(&a.history.limit.to_string(), LIMIT, 14., 3, INK);
            button(art, a, Limit, APPLY, "Изм.", tint);
        }
        art.cv.rect([28., 198., 420., 1.], 0., EDGE);
        art.text(
            &format!("Последние · {}", a.history.items.len()),
            28.,
            219.,
            14.,
            1,
            SECONDARY,
        );
        if a.history.items.is_empty() {
            art.center("Пока нет записей", [24., 344., 428., 38.], 18., 1, INK);
            art.center(
                if a.history.enabled {
                    "Завершённые диктовки появятся здесь."
                } else {
                    "Включите сохранение диктовок выше."
                },
                [24., 385., 428., 32.],
                14.,
                0,
                SECONDARY,
            );
        }
        for (i, t) in a
            .history
            .items
            .iter()
            .enumerate()
            .skip(v.page * ROWS)
            .take(ROWS)
        {
            let [area, copy, del] = row(i);
            art.link(a, Action::Archive(Detail(i)), area);
            let lines = wrap(art, t, 337., 14., 2);
            for (j, text) in lines.iter().enumerate() {
                art.text(
                    text,
                    28.,
                    area[1]
                        + if lines.len() == 1 {
                            30.
                        } else {
                            19. + j as f32 * 21.
                        },
                    14.,
                    0,
                    INK,
                );
            }
            icons(art, a, i, copy, del);
            art.cv.rect([28., area[1] + 62., 420., 1.], 0., EDGE);
        }
        if show_clear(a) {
            button(art, a, Clear, CLEAR, "Очистить историю", RED);
        }
    }
    let (page, total) = pages(a);
    let status = if let Some(e) = a.history.error {
        e
    } else if a.status.starts_with("Не удалось сохранить") {
        &a.status
    } else {
        v.feedback
    };
    if !status.is_empty() {
        let text = art.fit(status, 13., 1, 294.);
        art.text(
            &text,
            28.,
            590.,
            13.,
            1,
            if status.starts_with("Не ") || a.history.error.is_some() {
                WARNING
            } else {
                tint
            },
        );
    } else if total > 1 {
        art.text(
            &format!("Страница {} из {}", page + 1, total),
            28.,
            590.,
            14.,
            1,
            SECONDARY,
        );
    }
    if total > 1 {
        for (enabled, r, cmd, label) in [
            (page > 0, PREV, Page(false), "←"),
            (page + 1 < total, NEXT, Page(true), "→"),
        ] {
            art.cv
                .rect(r, 7., if enabled { SOFT } else { mix(PAPER, SOFT, 0.3) });
            button(art, a, cmd, r, label, if enabled { INK } else { SECONDARY });
        }
    }
    button(art, a, Back, BACK, "←  Назад", tint);
    tooltip(art, a);
}
