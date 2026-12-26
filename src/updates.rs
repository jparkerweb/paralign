//! Whether a newer Paralign is out. A plain page load: nothing about you is sent.

use crate::store::Store;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Each release carries its own copy of `version.json`, so this only moves once the files are there.
const LATEST: &str = "https://github.com/jparkerweb/paralign/releases/latest/download/version.json";

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// The page to get a version from.
pub fn page(version: &str) -> String {
    format!("https://github.com/jparkerweb/paralign/releases/tag/v{version}")
}

/// The newer version, `Ok(None)` when this is the latest, `Err` when it couldn't be read.
pub fn check() -> Result<Option<String>, ()> {
    let text = crate::fetch::text(LATEST, Duration::from_secs(8)).map_err(|_| ())?;
    newer(&text, CURRENT)
}

fn newer(text: &str, current: &str) -> Result<Option<String>, ()> {
    let v: serde_json::Value = serde_json::from_str(text).map_err(|_| ())?;
    let (a, b, c) = parts(v["version"].as_str().ok_or(())?).ok_or(())?;
    Ok(((a, b, c) > parts(current).ok_or(())?).then(|| format!("{a}.{b}.{c}")))
}

/// Only plain numbers count, so nothing else in the file can reach the screen or a link.
pub fn parts(s: &str) -> Option<(u32, u32, u32)> {
    let mut n = s.split('.').map(|p| p.parse().ok());
    let found = (n.next()??, n.next()??, n.next()??);
    n.next().is_none().then_some(found)
}

/// Whether a check is due: never done, over a day ago, or dated in the future (a clock set back).
pub fn due(last: Option<i64>, now: i64) -> bool {
    last.is_none_or(|t| t > now || now - t > 86_400)
}

/// Looks for a new version at start and once a day, on its own thread. Only one window checks a day.
#[derive(Default)]
pub struct Checker {
    rx: Option<mpsc::Receiver<Result<Option<String>, ()>>>,
    next: Option<Instant>,
    /// The newer version found, if any.
    pub newer: Option<String>,
}

impl Checker {
    #[cfg(test)]
    fn with(rx: mpsc::Receiver<Result<Option<String>, ()>>) -> Self {
        Self { rx: Some(rx), next: None, newer: None }
    }

    /// Whether a check is under way.
    pub fn running(&self) -> bool {
        self.rx.is_some()
    }

    /// Starts a check when one is due and picks up its answer. True when `newer` changed.
    pub fn poll(&mut self, store: &mut Store, now_unix: i64) -> bool {
        if store.no_update_check {
            // A check already under way is dropped, so it neither keeps the window busy nor answers later.
            self.rx = None;
            return false;
        }
        let before = self.newer.clone();
        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(Ok(v)) => {
                    self.newer = v;
                    self.rx = None;
                }
                Ok(Err(())) | Err(mpsc::TryRecvError::Disconnected) => self.rx = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        } else if self.next.is_none_or(|t| Instant::now() >= t) {
            // Another window may have checked since, and that counts for this one too.
            store.reload_check();
            if due(store.last_check, now_unix) {
                store.change(|s| s.last_check = Some(now_unix));
                let (tx, rx) = mpsc::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(check());
                });
                self.rx = Some(rx);
            }
            // A window open for days checks again soon after the day is up.
            self.next = Some(Instant::now() + Duration::from_secs(3600));
        }
        self.newer != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers() {
        let ask = |v: &str| newer(&format!(r#"{{"version":"{v}"}}"#), "0.9.0");
        assert_eq!(ask("0.10.0"), Ok(Some("0.10.0".into())));
        assert_eq!(ask("0.9.0"), Ok(None));
        assert_eq!(ask("0.8.9"), Ok(None));
        assert_eq!(ask("1.0"), Err(()));
        assert_eq!(ask("1.0.0/../evil"), Err(()));
        assert_eq!(newer("Not Found", "0.9.0"), Err(()));
    }

    #[test]
    fn version_file_matches_the_app() {
        assert_eq!(newer(include_str!("../version.json"), CURRENT), Ok(None));
        assert!(include_str!("../version.json").contains(&format!("\"{CURRENT}\"")));
    }

    #[test]
    fn due_once_a_day() {
        let now = 1_000_000;
        assert!(due(None, now));
        assert!(!due(Some(now - 23 * 3600), now));
        assert!(due(Some(now - 25 * 3600), now));
        assert!(due(Some(now + 60), now));
    }

    /// A store that never touches the disk, with the check on.
    fn quiet() -> Store {
        Store { read_only: true, ..Store::default() }
    }

    /// What `poll` leaves in `newer` when a check started from `had` answers `answer`.
    fn answered(had: Option<&str>, answer: Result<Option<String>, ()>) -> (Option<String>, bool) {
        let (tx, rx) = mpsc::channel();
        tx.send(answer).unwrap();
        let mut c = Checker::with(rx);
        c.newer = had.map(str::to_owned);
        let changed = c.poll(&mut quiet(), 1_000_000);
        assert!(!c.running());
        (c.newer, changed)
    }

    #[test]
    fn checker_takes_the_answer() {
        assert_eq!(answered(None, Ok(Some("9.9.9".into()))), (Some("9.9.9".into()), true));
        assert_eq!(answered(Some("9.9.9"), Ok(None)), (None, true));
        assert_eq!(answered(Some("9.9.9"), Err(())), (Some("9.9.9".into()), false));
    }

    #[test]
    fn switched_off_never_checks() {
        let mut store = Store { no_update_check: true, ..quiet() };
        let mut c = Checker::default();
        assert!(!c.poll(&mut store, 1_000_000));
        assert!(!c.running());
        assert_eq!(store.last_check, None);
    }

    #[test]
    fn switching_off_drops_a_check_under_way() {
        let (tx, rx) = mpsc::channel();
        let mut c = Checker::with(rx);
        assert!(!c.poll(&mut Store { no_update_check: true, ..quiet() }, 1_000_000));
        assert!(!c.running());
        // Its answer has nowhere to go.
        assert!(tx.send(Ok(Some("9.9.9".into()))).is_err());
        assert_eq!(c.newer, None);
    }
}
