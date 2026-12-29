//! One set of settings, projected to the system menu on each platform.
use super::{Action, App};
pub const LANGS: [&str; 3] = ["Русский", "English", "Українська"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Menu {
    Item(String, Action, Option<bool>),
    Group(String, Vec<Menu>),
    Note(String),
    Rule,
}

impl App {
    pub fn menu(&self) -> Vec<Menu> {
        use Action::*;
        use Menu::*;
        let item = |s: &str, a| Item(s.into(), a, None);
        let mut rows = vec![];
        if self.mode.active() {
            if self.mode != super::Mode::Busy {
                rows.push(item("Завершить диктовку", Toggle));
            }
            rows.push(item("Отменить диктовку", Cancel));
            return rows;
        }
        rows.push(item("Настройки…", Settings));
        rows.push(item("История диктовок…", History));
        if !self.status.is_empty() && self.mode != super::Mode::Copied {
            rows.push(Note(self.status.chars().take(80).collect()));
            rows.push(Rule);
        }
        // Keep the full set of actions accessible to menu-only shells.
        if self.wayland {
            rows.push(Group(
                format!("Язык речи · {}", LANGS[self.lang]),
                LANGS
                    .iter()
                    .enumerate()
                    .map(|(i, name)| Item(name.to_string(), Language(i), Some(self.lang == i)))
                    .collect(),
            ));
            rows.push(Note(
                self.portal_label
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Wayland · skvoza-voice --toggle")
                    .to_string(),
            ));
        } else if !self.hold_mode() {
            rows.push(Item(
                "Вводить по ходу речи".into(),
                Live(!self.live),
                Some(self.live),
            ));
        }
        if !self.last_text.is_empty() {
            rows.push(item("Скопировать последнюю диктовку", Copy));
        }
        rows.extend([Rule, item("Выйти", Quit)]);
        rows
    }
}
