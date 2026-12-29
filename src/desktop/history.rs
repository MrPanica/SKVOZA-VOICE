//! Optional local history. Only finalized, single-line transcripts reach this file.
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

pub const DEFAULT_LIMIT: usize = 30;
pub const MAX_LIMIT: usize = 1000;

pub struct History {
    pub enabled: bool,
    pub limit: usize,
    pub items: Vec<String>,
    pub error: Option<&'static str>,
    path: Option<PathBuf>,
    unreadable: bool,
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(dir)?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.write(true).create_new(true).open(&tmp)?;
    let result = (|| {
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[cfg(windows)]
fn protect(data: &[u8], encrypt: bool) -> io::Result<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
    let src = CRYPT_INTEGER_BLOB {
        cbData: data
            .len()
            .try_into()
            .map_err(|_| io::ErrorKind::InvalidData)?,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut dst = CRYPT_INTEGER_BLOB::default();
    // DPAPI's user scope, without a machine-wide key or any interactive prompts.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &src,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut dst,
            )
        } else {
            CryptUnprotectData(
                &src,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut dst,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        if dst.pbData.is_null() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let bytes = std::slice::from_raw_parts(dst.pbData, dst.cbData as usize).to_vec();
        LocalFree(dst.pbData.cast());
        Ok(bytes)
    }
}

#[cfg(not(windows))]
fn protect(data: &[u8], _: bool) -> io::Result<Vec<u8>> {
    Ok(data.to_vec())
}

impl History {
    pub fn load(config: &str, path: Option<PathBuf>) -> Self {
        let limit = super::option(config, "history_limit ")
            .and_then(|s| s.parse().ok())
            .filter(|n| (1..=MAX_LIMIT).contains(n))
            .unwrap_or(DEFAULT_LIMIT);
        let mut history = Self {
            enabled: super::option(config, "history ") == Some("1"),
            limit,
            path,
            items: Vec::new(),
            error: None,
            unreadable: false,
        };
        if let Some(path) = history.path.as_deref() {
            let bytes = match fs::read(path) {
                Ok(data) => data,
                Err(e) if e.kind() == io::ErrorKind::NotFound => return history,
                Err(_) => return history.failed_load(),
            };
            let Some(text) = protect(&bytes, false)
                .ok()
                .and_then(|data| String::from_utf8(data).ok())
            else {
                return history.failed_load();
            };
            history.items = text
                .lines()
                .filter(|s| !s.trim().is_empty())
                .take(limit)
                .map(str::to_owned)
                .collect();
        }
        history
    }

    fn failed_load(mut self) -> Self {
        self.unreadable = true;
        self.error = Some("История не читается. Файл сохранён без изменений.");
        self
    }

    // Publish the in-memory change only after a successful disk update.
    fn replace(&mut self, next: Vec<String>) -> bool {
        if self.unreadable && !next.is_empty() {
            return false;
        }
        if let Some(path) = self.path.as_deref() {
            let result = if next.is_empty() {
                match fs::remove_file(path) {
                    Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                    r => r,
                }
            } else {
                protect(next.join("\n").as_bytes(), true).and_then(|data| write_atomic(path, &data))
            };
            if result.is_err() {
                self.error = Some("Не удалось обновить файл истории.");
                return false;
            }
        }
        self.items = next;
        self.error = None;
        self.unreadable = false;
        true
    }

    pub fn push(&mut self, text: &str) {
        if !self.enabled || text.trim().is_empty() || self.unreadable {
            return;
        }
        let mut next = Vec::with_capacity((self.items.len() + 1).min(self.limit));
        next.push(text.replace(['\r', '\n'], " "));
        next.extend(self.items.iter().take(self.limit - 1).cloned());
        self.replace(next);
    }

    pub fn set_limit(&mut self, limit: usize) -> bool {
        if !(1..=MAX_LIMIT).contains(&limit) {
            return false;
        }
        if limit < self.items.len() && !self.replace(self.items[..limit].to_vec()) {
            return false;
        }
        self.limit = limit;
        true
    }

    pub fn delete(&mut self, index: Option<usize>) -> bool {
        if let Some(i) = index {
            if i >= self.items.len() {
                return false;
            }
            let mut next = self.items.clone();
            next.remove(i);
            self.replace(next)
        } else {
            self.replace(Vec::new())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn file(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "skvoza-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }
    #[test]
    fn history_is_opt_in_bounded_and_persistent() {
        let p = file("test");
        let mut h = History::load("", Some(p.clone()));
        h.push("Не записывать");
        assert!(!p.exists());
        assert_eq!(h.limit, 30);
        h.enabled = true;
        h.push("  ");
        assert!(!p.exists());
        assert!(h.set_limit(3));
        for text in ["Старое", "Раз", "Два", "Привіт 👋"] {
            h.push(text);
        }
        assert_eq!(h.items, ["Привіт 👋", "Два", "Раз"]);
        #[cfg(windows)]
        assert!(!String::from_utf8_lossy(&fs::read(&p).unwrap()).contains("Привіт"));
        let mut h = History::load("0 0 1\nhistory 1\nhistory_limit 3", Some(p.clone()));
        assert!(h.enabled && h.limit == 3);
        assert!(h.delete(Some(1)));
        assert_eq!(
            History::load("", Some(p.clone())).items,
            ["Привіт 👋", "Раз"]
        );
        assert!(h.set_limit(1));
        assert!(!h.set_limit(0));
        assert_eq!(History::load("", Some(p.clone())).items, ["Привіт 👋"]);
        assert!(h.delete(None));
        assert!(!p.exists());
    }
    #[test]
    fn unreadable_file_is_not_overwritten() {
        let p = file("invalid");
        fs::write(&p, [0xff, 0xff]).unwrap();
        let mut h = History::load("0\nhistory 1", Some(p.clone()));
        h.push("Тест");
        assert!(h.error.is_some());
        assert_eq!(fs::read(&p).unwrap(), [0xff, 0xff]);
        assert!(h.delete(None));
    }
}
