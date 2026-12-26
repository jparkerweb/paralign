//! Saved and recent sessions, kept in the person's own app-data folder.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Kind {
    Folder,
    Text,
    Merge,
    Table,
    Hex,
    Picture,
}

impl Kind {
    pub const ALL: [Kind; 6] = [Kind::Folder, Kind::Text, Kind::Merge, Kind::Table, Kind::Hex, Kind::Picture];
    pub fn label(self) -> &'static str {
        match self {
            Kind::Folder => "Folders",
            Kind::Text => "Text",
            Kind::Merge => "Three-way merge",
            Kind::Table => "Tables",
            Kind::Hex => "Bytes",
            Kind::Picture => "Pictures",
        }
    }
    pub fn blurb(self) -> &'static str {
        match self {
            Kind::Folder => "See what differs between two folders, then copy or sync",
            Kind::Text => "Line up two files and carry changes across",
            Kind::Merge => "Join two edited copies using the version they came from",
            Kind::Table => "Match spreadsheet rows by their key columns",
            Kind::Hex => "Check any two files byte by byte",
            Kind::Picture => "Spot the pixels that changed",
        }
    }
    /// Which viewer suits a file, judged by its name and first bytes.
    pub fn for_file(p: &std::path::Path) -> Kind {
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        match ext.as_str() {
            "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "ico" | "tif" | "tiff" => return Kind::Picture,
            "csv" | "tsv" => return Kind::Table,
            _ => {}
        }
        use std::io::Read;
        let mut head = [0u8; 4096];
        let n = std::fs::File::open(p).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
        let head = &head[..n];
        let utf16 = head.starts_with(&[0xFF, 0xFE]) || head.starts_with(&[0xFE, 0xFF]);
        if !utf16 && head.contains(&0) { Kind::Hex } else { Kind::Text }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Session {
    pub name: String,
    pub kind: Kind,
    pub paths: Vec<PathBuf>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Store {
    pub dark: bool,
    pub saved: Vec<Session>,
    pub recent: Vec<Session>,
    /// The person switched off looking for new versions. False means the check is on.
    pub no_update_check: bool,
    /// When any window last looked for a new version, in Unix seconds.
    pub last_check: Option<i64>,
    #[serde(skip)]
    pub read_only: bool,
}

impl Store {
    fn file() -> Option<PathBuf> {
        std::env::var_os("APPDATA")
            .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
            .or_else(|| std::env::var_os("HOME"))
            .map(|d| PathBuf::from(d).join("Paralign").join("sessions.json"))
    }

    fn on_disk() -> Option<Self> {
        serde_json::from_slice(&std::fs::read(Self::file()?).ok()?).ok()
    }

    pub fn load() -> Self {
        Self::on_disk().unwrap_or_default()
    }

    /// Picks up when another window last looked for a new version. Nothing is written.
    pub fn reload_check(&mut self) {
        if !self.read_only {
            if let Some(now) = Self::on_disk() {
                self.last_check = now.last_check;
            }
        }
    }

    /// Makes a change and saves it. Another window may have saved since, so its version is picked up first.
    pub fn change(&mut self, f: impl FnOnce(&mut Self)) {
        if !self.read_only {
            if let Some(now) = Self::on_disk() {
                *self = now;
            }
        }
        f(self);
        self.write();
    }

    fn write(&self) {
        if self.read_only {
            return;
        }
        if let (Some(f), Ok(text)) = (Self::file(), serde_json::to_string_pretty(self)) {
            if let Some(dir) = f.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            // Written beside the real file first, so another window never reads half of it.
            let part = f.with_extension(format!("{}.part", std::process::id()));
            if std::fs::write(&part, text).is_ok() {
                let _ = std::fs::rename(&part, &f);
            }
        }
    }

    pub fn remember(&mut self, s: Session) {
        if s.paths.iter().all(|p| p.as_os_str().is_empty()) {
            return;
        }
        self.change(|t| {
            t.recent.retain(|r| r.paths != s.paths || r.kind != s.kind);
            t.recent.insert(0, s);
            t.recent.truncate(20);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_sessions_file_keeps_the_check_on() {
        let s = serde_json::from_str::<Store>(r#"{"dark":true,"saved":[],"recent":[]}"#).unwrap();
        assert!(!s.no_update_check);
        assert_eq!(s.last_check, None);
    }
}
