//! Updating from inside the app: download the installer, check it, and hand it over when the window closes. Only
//! an installed Windows copy can do this. Nothing is loaded until the person asks, and only from Paralign's releases.

use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime};

/// Bytes the installer may have, and the checksum list.
const MOST: u64 = 200_000_000;
const MOST_LIST: u64 = 1_000_000;

/// How a download folder's name starts. The process id follows, then a dash and a count.
const FOLDER: &str = "paralign-update-";

/// Which copy of Paralign this is, which decides how it is updated.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// Put here by the Windows installer, so the installer can replace it.
    Installed,
    Zip,
    Mac,
    Linux,
}

/// Must match `AppId` in `installer/paralign.iss`.
#[cfg(windows)]
const APP_ID: &str = "{9CD2217F-1E50-49AC-8EDD-257BBA00C24C}";

pub fn kind() -> Kind {
    if cfg!(target_os = "macos") {
        Kind::Mac
    } else if !cfg!(windows) {
        Kind::Linux
    } else if installed() {
        Kind::Installed
    } else {
        Kind::Zip
    }
}

fn installed() -> bool {
    let exe = std::env::current_exe().ok();
    let here = exe.as_deref().and_then(Path::parent).and_then(Path::to_str);
    here.zip(install_folder()).is_some_and(|(here, there)| same_folder(here, &there))
}

/// Where the installer says it put Paralign for this person.
#[cfg(windows)]
fn install_folder() -> Option<String> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey(format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{APP_ID}_is1")).ok()?;
    key.get_value("InstallLocation").ok()
}

#[cfg(not(windows))]
fn install_folder() -> Option<String> {
    None
}

fn same_folder(a: &str, b: &str) -> bool {
    let plain = |s: &str| s.trim_end_matches(['\\', '/']).to_lowercase();
    !plain(a).is_empty() && plain(a) == plain(b)
}

/// A file's checksum in the release's list, in lower case. The name must match exactly.
fn listed(list: &str, name: &str) -> Option<String> {
    list.lines().find_map(|line| {
        let (sum, rest) = line.trim_end().split_once(' ')?;
        // Two spaces, or a space and a star, come before the name.
        let found = rest.strip_prefix([' ', '*'])? == name;
        (found && sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit())).then(|| sum.to_ascii_lowercase())
    })
}

fn checksum(path: &Path) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let mut sum = Sha256::new();
    let mut part = vec![0; 1 << 16];
    loop {
        match file.read(&mut part)? {
            0 => break,
            n => sum.update(&part[..n]),
        }
    }
    Ok(sum.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Where an update is in its run.
#[derive(Clone, PartialEq, Debug)]
pub enum Step {
    Downloading { got: u64, total: Option<u64> },
    Checking,
    /// The checked installer, waiting for Install and reopen.
    Ready(PathBuf),
    Failed(String),
    Stopped,
}

/// One update, on its own thread, reporting through a channel.
pub struct Job {
    rx: mpsc::Receiver<Step>,
    stop: Arc<AtomicBool>,
    pub now: Step,
}

impl Job {
    /// None unless the version is plain numbers, as the update check returns it.
    pub fn start(version: &str) -> Option<Job> {
        crate::updates::parts(version)?;
        let folder = crate::fetch::update_from().unwrap_or_else(|| format!("https://github.com/jparkerweb/paralign/releases/download/v{version}"));
        Some(Self::from(folder, format!("paralign-v{version}-windows-x64-setup.exe")))
    }

    /// Loads `name` and the checksum list from `folder`.
    fn from(folder: String, name: String) -> Job {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let halt = stop.clone();
        std::thread::spawn(move || {
            let dir = folder_for_now();
            let end = work(&dir, &folder, &name, &halt, &tx);
            // The folder is gone before the window hears, so a new start never meets it. A stop that came after the
            // check still counts: nothing is kept that no one will install.
            let stopped = halt.load(Ordering::SeqCst);
            if stopped || !matches!(end, Step::Ready(_)) {
                let _ = fs::remove_dir_all(&dir);
            }
            let _ = tx.send(if stopped { Step::Stopped } else { end });
        });
        Job { rx, stop, now: Step::Downloading { got: 0, total: None } }
    }

    /// A job that stands still at `now`, for screen tests.
    #[cfg(test)]
    pub fn at(now: Step) -> Job {
        Job { rx: mpsc::channel().1, stop: Arc::default(), now }
    }

    /// Picks up what the thread said. True when `now` changed.
    pub fn poll(&mut self) -> bool {
        let before = self.now.clone();
        for step in self.rx.try_iter() {
            self.now = step;
        }
        self.now != before
    }

    /// Stops a download. Once the file is checked there is nothing to stop.
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    /// Whether the thread is still at work.
    pub fn running(&self) -> bool {
        matches!(self.now, Step::Downloading { .. } | Step::Checking)
    }
}

/// A new folder name for this process. Each job has its own, so a stopping one can't tidy away the next.
fn folder_for_now() -> PathBuf {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let n = COUNT.fetch_add(1, Ordering::SeqCst);
    std::env::temp_dir().join(format!("{FOLDER}{}-{n}", std::process::id()))
}

/// Everything after Update now, ending in `Ready` or `Failed`.
fn work(dir: &Path, folder: &str, name: &str, stop: &AtomicBool, tx: &mpsc::Sender<Step>) -> Step {
    let fail = |why: &str| Step::Failed(why.to_owned());
    if fs::create_dir_all(dir).is_err() {
        return fail("The download couldn't be saved.");
    }
    let list = dir.join("SHA256SUMS.txt");
    if let Err(e) = crate::fetch::file(&format!("{folder}/SHA256SUMS.txt"), &list, MOST_LIST, stop, |_, _| {}) {
        return Step::Failed(e);
    }
    let Some(want) = fs::read(&list).ok().and_then(|b| listed(&String::from_utf8_lossy(&b), name)) else {
        return fail("The release has no checksum for the installer, so it can't be checked.");
    };
    let setup = dir.join(name);
    let mut last: Option<Instant> = None;
    let got = crate::fetch::file(&format!("{folder}/{name}"), &setup, MOST, stop, |got, total| {
        if last.is_none_or(|t| t.elapsed() >= Duration::from_millis(100)) {
            last = Some(Instant::now());
            let _ = tx.send(Step::Downloading { got, total });
        }
    });
    if let Err(e) = got {
        return Step::Failed(e);
    }
    let _ = tx.send(Step::Checking);
    match checksum(&setup) {
        Ok(sum) if sum == want => Step::Ready(setup),
        Ok(_) => {
            let _ = fs::remove_file(&setup);
            fail("The download doesn't match the release's checksum, so it wasn't kept.")
        }
        Err(_) => fail("The download couldn't be read."),
    }
}

/// Removes folders left by earlier updates from other runs, once they are over an hour old.
pub fn sweep() {
    sweep_in(&std::env::temp_dir(), SystemTime::now());
}

/// An installer may still be reading a fresh folder, and this run's own folders are its own business.
fn sweep_in(dir: &Path, now: SystemTime) {
    let me = std::process::id().to_string();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(rest) = name.strip_prefix(FOLDER) else { continue };
        let pid = rest.split('-').next().unwrap_or("");
        let ours = !pid.is_empty() && rest.bytes().all(|b| b.is_ascii_digit() || b == b'-') && pid != me;
        let old = entry.metadata().ok().and_then(|m| m.modified().ok()).is_some_and(|t| now.duration_since(t).is_ok_and(|d| d > Duration::from_secs(3600)));
        if ours && old && entry.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAME: &str = "paralign-v1.2.3-windows-x64-setup.exe";
    /// The checksum of "abc".
    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("paralign-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn installed_only_in_the_installers_folder() {
        let here = r"C:\Users\Me\AppData\Local\Programs\Paralign";
        assert!(same_folder(here, here));
        assert!(same_folder(here, r"c:\users\me\appdata\local\programs\PARALIGN"));
        assert!(same_folder(here, r"C:\Users\Me\AppData\Local\Programs\Paralign\"));
        assert!(same_folder("/opt/paralign/", "/opt/paralign"));
        assert!(!same_folder(here, r"C:\Users\Me\AppData\Local\Programs\Paralign2"));
        assert!(!same_folder(here, ""));
        assert!(!same_folder("", ""));
    }

    #[test]
    fn checksums_are_found_by_exact_name() {
        let other = "0".repeat(64);
        let list = format!("{other}  paralign-v1.2.3-windows-x64.zip\n{other}  old-{NAME}\n{other}  {NAME}.sig\n{ABC}  {NAME}\r\n");
        assert_eq!(listed(&list, NAME).as_deref(), Some(ABC));
        assert_eq!(listed(&format!("{} *{NAME}", ABC.to_uppercase()), NAME).as_deref(), Some(ABC));
        assert_eq!(listed(&format!("{other}  old-{NAME}\n{other}  {NAME}.sig"), NAME), None);
        assert_eq!(listed(&format!("{other}  {NAME}"), "paralign-v1.2.3"), None);
        assert_eq!(listed(&format!("{}  {NAME}", &ABC[1..]), NAME), None);
        assert_eq!(listed(&format!("{}g  {NAME}", &ABC[1..]), NAME), None);
        assert_eq!(listed("", NAME), None);
    }

    #[test]
    fn a_file_has_its_checksum() {
        let dir = temp("checksum");
        let file = dir.join("file");
        fs::write(&file, "abc").unwrap();
        assert_eq!(checksum(&file).unwrap(), ABC);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_plain_versions_start() {
        assert!(Job::start("1.2.3/../evil").is_none());
        assert!(Job::start("").is_none());
    }

    /// Serves a checksum list and an installer holding "abc" on this computer. With `slow`, the installer never ends.
    fn serve(sum: &str, slow: bool, name: &str) -> String {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let folder = format!("http://{}", listener.local_addr().unwrap());
        let list = format!("{sum}  {name}
");
        std::thread::spawn(move || {
            for mut to in listener.incoming().flatten() {
                let list = list.clone();
                std::thread::spawn(move || {
                    let mut ask = [0; 2048];
                    let n = to.read(&mut ask).unwrap_or(0);
                    let body = if String::from_utf8_lossy(&ask[..n]).contains("SHA256SUMS") { list.as_str() } else { "abc" };
                    let size = if slow && body == "abc" { 50_000_000 } else { body.len() };
                    let _ = write!(to, "HTTP/1.1 200 OK
Content-Length: {size}
Connection: close

{body}");
                    while slow && body == "abc" && to.write_all(&[0; 1000]).is_ok() {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                });
            }
        });
        folder
    }

    /// Waits for the job to reach a step `what` accepts.
    fn wait(job: &mut Job, what: impl Fn(&Step) -> bool) -> Step {
        let end = Instant::now() + Duration::from_secs(20);
        while !what(&job.now) {
            assert!(Instant::now() < end, "still {:?}", job.now);
            job.poll();
            std::thread::sleep(Duration::from_millis(10));
        }
        job.now.clone()
    }

    fn running(s: &Step) -> bool {
        matches!(s, Step::Downloading { .. } | Step::Checking)
    }

    /// The download folders this process has made so far.
    fn folders() -> Vec<PathBuf> {
        let me = format!("{FOLDER}{}-", std::process::id());
        fs::read_dir(std::env::temp_dir()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(&me)).map(|e| e.path()).collect()
    }

    #[test]
    fn a_download_is_checked_then_kept_or_refused() {
        let mut good = Job::from(serve(ABC, false, NAME), NAME.into());
        let Step::Ready(path) = wait(&mut good, |s| !running(s)) else { panic!("{:?}", good.now) };
        assert_eq!(fs::read_to_string(&path).unwrap(), "abc");
        fs::remove_dir_all(path.parent().unwrap()).unwrap();

        let mut bad = Job::from(serve(&"0".repeat(64), false, NAME), NAME.into());
        let end = wait(&mut bad, |s| !running(s));
        assert!(matches!(&end, Step::Failed(why) if why.contains("checksum")), "{end:?}");
        let mut none = Job::from(serve(ABC, false, NAME), "paralign-v9.9.9-windows-x64-setup.exe".into());
        let end = wait(&mut none, |s| !running(s));
        assert!(matches!(&end, Step::Failed(why) if why.contains("no checksum")), "{end:?}");
    }

    #[test]
    fn cancelling_stops_the_download_and_tidies_up() {
        // A name of its own, so another test's kept download isn't taken for this one's.
        let name = "paralign-v7.7.7-windows-x64-setup.exe";
        let mut job = Job::from(serve(ABC, true, name), name.into());
        let step = wait(&mut job, |s| matches!(s, Step::Downloading { got: 1.., total: Some(50_000_000) }));
        assert!(matches!(step, Step::Downloading { .. }));
        let holds = |f: &PathBuf| fs::read_dir(f).is_ok_and(|mut d| d.any(|e| e.is_ok_and(|e| e.file_name() == name)));
        assert_eq!(folders().iter().filter(|f| holds(f)).count(), 1);
        job.cancel();
        assert_eq!(wait(&mut job, |s| !running(s)), Step::Stopped);
        assert_eq!(folders().iter().filter(|f| holds(f)).count(), 0, "the folder is removed");
    }

    #[test]
    fn no_connection_says_so() {
        // Nothing listens on a port that was just given back.
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let mut job = Job::from(format!("http://127.0.0.1:{port}"), NAME.into());
        let end = wait(&mut job, |s| !running(s));
        assert!(matches!(&end, Step::Failed(why) if why.contains("internet connection")), "{end:?}");
    }

    #[test]
    fn sweeping_takes_only_old_folders_from_other_runs() {
        let dir = temp("sweep");
        let me = std::process::id();
        let other = me.wrapping_add(1);
        for name in [format!("{FOLDER}{other}-0"), format!("{FOLDER}{other}"), format!("{FOLDER}{me}-0"), format!("{FOLDER}notes"), format!("{FOLDER}"), "other".into()] {
            fs::create_dir(dir.join(&name)).unwrap();
            fs::write(dir.join(&name).join("file"), "x").unwrap();
        }
        fs::write(dir.join(format!("{FOLDER}{other}-5")), "a file, not a folder").unwrap();
        let listing = || {
            let mut left: Vec<_> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            left.sort();
            left
        };
        let all = listing();
        sweep_in(&dir, SystemTime::now());
        assert_eq!(listing(), all, "nothing is an hour old yet");
        sweep_in(&dir, SystemTime::now() + Duration::from_secs(2 * 3600));
        let mut want = vec![format!("{FOLDER}"), format!("{FOLDER}{me}-0"), format!("{FOLDER}{other}-5"), format!("{FOLDER}notes"), "other".to_owned()];
        want.sort();
        assert_eq!(listing(), want);
        fs::remove_dir_all(&dir).unwrap();
    }
}
