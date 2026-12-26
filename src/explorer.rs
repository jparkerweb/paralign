//! Paralign's entries in File Explorer's right-click menu.
//!
//! Explorer builds that menu from the current person's own registry keys each time it opens. "Compare with" is only
//! there once a left side has been picked, and picking one renames it to say what it will compare with.

use std::ffi::OsString;
use std::io::Result;
use std::path::{Path, PathBuf};
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

pub const PICK_ARG: &str = "--pick-left";
pub const COMPARE_ARG: &str = "--compare-with-left";

const FILES: &str = r"Software\Classes\*\shell";
const FOLDERS: &str = r"Software\Classes\Directory\shell";
/// Explorer lists entries in the order of these names.
const PICK: &str = "Paralign.1.Pick";
const COMPARE: &str = "Paralign.2.Compare";
const OWN: &str = r"Software\Paralign";
const LEFT: &str = "LeftToCompare";

pub struct Explorer {
    root: RegKey,
}

fn command(exe: &Path, arg: &str) -> OsString {
    let mut s = OsString::from("\"");
    s.push(exe);
    s.push(format!("\" {arg} \"%1\""));
    s
}

/// The entry's wording, short enough for a menu. A single & would vanish and underline the next letter.
fn compare_label(left: &Path) -> String {
    let name = left.file_name().unwrap_or(left.as_os_str()).to_string_lossy().into_owned();
    let n = name.chars().count();
    let short = if n > 44 {
        let head: String = name.chars().take(26).collect();
        let tail: String = name.chars().skip(n - 15).collect();
        format!("{head}...{tail}")
    } else {
        name
    };
    format!("Compare with \"{}\"", short.replace('&', "&&"))
}

impl Explorer {
    pub fn new() -> Self {
        Self { root: RegKey::predef(HKEY_CURRENT_USER) }
    }

    fn entry(&self, scope: &str, id: &str, label: &str, exe: &Path, arg: &str) -> Result<()> {
        let (k, _) = self.root.create_subkey(format!(r"{scope}\{id}"))?;
        k.set_value("MUIVerb", &label)?;
        k.set_value("MultiSelectModel", &"Single")?;
        if let Some(icon) = icon_file().filter(|f| f.is_file()) {
            k.set_value("Icon", &icon.as_os_str())?;
        }
        k.create_subkey("command")?.0.set_value("", &command(exe, arg))
    }

    fn drop_entry(&self, scope: &str, id: &str) -> Result<()> {
        match self.root.delete_subkey_all(format!(r"{scope}\{id}")) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    pub fn is_on(&self) -> bool {
        [FILES, FOLDERS].iter().all(|s| self.root.open_subkey(format!(r"{s}\{PICK}\command")).is_ok())
    }

    pub fn turn_on(&self, exe: &Path) -> Result<()> {
        for scope in [FILES, FOLDERS] {
            self.entry(scope, PICK, "Select left to compare", exe, PICK_ARG)?;
        }
        self.show_compare(exe)
    }

    pub fn turn_off(&self) -> Result<()> {
        for scope in [FILES, FOLDERS] {
            self.drop_entry(scope, PICK)?;
            self.drop_entry(scope, COMPARE)?;
        }
        self.drop_entry("Software", "Paralign")
    }

    /// Points the entries at this copy of the app if it has moved since they were added.
    pub fn refresh(&self, exe: &Path) -> Result<()> {
        let now: Option<OsString> = self.root.open_subkey(format!(r"{FILES}\{PICK}\command")).and_then(|k| k.get_value("")).ok();
        if self.is_on() && now != Some(command(exe, PICK_ARG)) { self.turn_on(exe) } else { Ok(()) }
    }

    pub fn left(&self) -> Option<PathBuf> {
        let s: OsString = self.root.open_subkey(OWN).and_then(|k| k.get_value(LEFT)).ok()?;
        Some(PathBuf::from(s))
    }

    pub fn pick_left(&self, left: &Path, exe: &Path) -> Result<()> {
        self.root.create_subkey(OWN)?.0.set_value(LEFT, &left.as_os_str())?;
        self.show_compare(exe)
    }

    /// Offers "Compare with" on files after a file was picked, and on folders after a folder was.
    fn show_compare(&self, exe: &Path) -> Result<()> {
        let left = self.left();
        for (scope, dirs) in [(FILES, false), (FOLDERS, true)] {
            match &left {
                Some(l) if l.is_dir() == dirs => self.entry(scope, COMPARE, &compare_label(l), exe, COMPARE_ARG)?,
                _ => self.drop_entry(scope, COMPARE)?,
            }
        }
        Ok(())
    }
}

/// Where the picture beside the entries is kept.
pub fn icon_file() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("Paralign").join("paralign.ico"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A registry of its own in a throwaway file, so the real menu is never touched.
    fn apart(name: &str) -> (Explorer, PathBuf) {
        let dir = std::env::temp_dir().join(format!("paralign-menu-{}-{name}", std::process::id()));
        std::fs::create_dir_all(dir.join("Old & new")).unwrap();
        std::fs::write(dir.join("a.txt"), "a").unwrap();
        (Explorer { root: RegKey::load_app_key(dir.join("menu.dat"), true).unwrap() }, dir)
    }

    fn read(e: &Explorer, scope: &str, id: &str) -> Option<(String, String)> {
        let k = e.root.open_subkey(format!(r"{scope}\{id}")).ok()?;
        Some((k.get_value("MUIVerb").unwrap(), k.open_subkey("command").unwrap().get_value("").unwrap()))
    }

    #[test]
    fn the_menu_follows_what_was_picked() {
        let (e, dir) = apart("follow");
        let exe = Path::new(r"C:\My Apps\paralign.exe");
        assert!(!e.is_on());
        e.turn_on(exe).unwrap();
        assert!(e.is_on());
        for scope in [FILES, FOLDERS] {
            let (label, cmd) = read(&e, scope, PICK).unwrap();
            assert_eq!(label, "Select left to compare");
            assert_eq!(cmd, r#""C:\My Apps\paralign.exe" --pick-left "%1""#);
            assert_eq!(read(&e, scope, COMPARE), None, "nothing to compare with yet");
        }

        e.pick_left(&dir.join("a.txt"), exe).unwrap();
        assert_eq!(e.left(), Some(dir.join("a.txt")));
        let (label, cmd) = read(&e, FILES, COMPARE).unwrap();
        assert_eq!(label, "Compare with \"a.txt\"");
        assert_eq!(cmd, r#""C:\My Apps\paralign.exe" --compare-with-left "%1""#);
        assert_eq!(read(&e, FOLDERS, COMPARE), None, "a file isn't compared with a folder");

        e.pick_left(&dir.join("Old & new"), exe).unwrap();
        assert_eq!(read(&e, FILES, COMPARE), None);
        assert_eq!(read(&e, FOLDERS, COMPARE).unwrap().0, "Compare with \"Old && new\"");

        e.refresh(Path::new(r"D:\paralign.exe")).unwrap();
        assert_eq!(read(&e, FOLDERS, COMPARE).unwrap().1, r#""D:\paralign.exe" --compare-with-left "%1""#);

        e.turn_off().unwrap();
        e.turn_off().unwrap();
        assert!(!e.is_on() && e.left().is_none());
        assert_eq!(read(&e, FOLDERS, COMPARE), None);
        e.refresh(exe).unwrap();
        assert!(!e.is_on(), "starting the app doesn't switch the menu on by itself");
        drop(e);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn long_names_are_shortened_in_the_middle() {
        let l = compare_label(Path::new(&format!("C:\\x\\{}-final.txt", "n".repeat(90))));
        assert!(l.len() < 62 && l.contains("...") && l.ends_with("-final.txt\""));
    }
}
