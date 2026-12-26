//! Loads files from the web with the computer's own curl.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

/// Where curl is, searching `PATH` the way a terminal would.
pub fn curl() -> Option<PathBuf> {
    let name = if cfg!(windows) { "curl.exe" } else { "curl" };
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    // Windows has its own curl here, even when PATH was cut short.
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SystemRoot") {
        dirs.push(PathBuf::from(root).join("System32"));
    }
    dirs.iter().map(|d| d.join(name)).find(|p| p.is_file())
}

/// A curl run that only ever follows HTTPS. The person's own `.curlrc` is still read, so a proxy set there works.
fn command(curl: &Path) -> Command {
    with_protocols(curl, "=https")
}

fn with_protocols(curl: &Path, protocols: &str) -> Command {
    let mut c = Command::new(curl);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // no console window
    }
    c.args(["--proto", protocols, "--proto-redir", protocols, "-sS", "-f", "-L"]);
    c
}

/// For trying a broken download by hand: a debug build set up with `PARALIGN_UPDATE_FROM` loads updates from that
/// folder instead of the GitHub release, and may use plain `http` there. Release builds never read it.
pub fn update_from() -> Option<String> {
    #[cfg(debug_assertions)]
    if let Ok(folder) = std::env::var("PARALIGN_UPDATE_FROM")
        && !folder.is_empty()
    {
        return Some(folder.trim_end_matches('/').to_owned());
    }
    None
}

/// Saves the file at `url` to `to`, at most `most` bytes, telling `progress` how much has come so far and of how
/// much. Setting `stop` ends curl and deletes what was saved. The error is a plain sentence.
pub fn file(url: &str, to: &Path, most: u64, stop: &AtomicBool, mut progress: impl FnMut(u64, Option<u64>)) -> Result<(), String> {
    // Tests serve their files on this computer.
    let http = update_from().is_some_and(|f| url.starts_with(&format!("{f}/"))) || (cfg!(test) && url.starts_with("http://127.0.0.1:"));
    let curl = curl().ok_or("Downloading needs curl, which isn't on this computer.")?;
    let headers = PathBuf::from(format!("{}.headers", to.display()));
    let mut child = with_protocols(&curl, if http { "=http,https" } else { "=https" })
        // Slow is fine, stalled isn't.
        .args(["--connect-timeout", "20", "--speed-limit", "500", "--speed-time", "30", "--max-filesize", &most.to_string()])
        .arg("-o")
        .arg(to)
        .arg("-D")
        .arg(&headers)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "The download couldn't be started.".to_owned())?;
    let mut total = None;
    let end = loop {
        let ended = child.try_wait();
        let got = std::fs::metadata(to).map_or(0, |m| m.len());
        // Read again each time: a read can catch curl halfway through a header.
        total = std::fs::read(&headers).ok().and_then(|h| length(&String::from_utf8_lossy(&h))).or(total);
        if stop.load(Ordering::SeqCst) || got > most {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(to);
            let _ = std::fs::remove_file(&headers);
            return Err(if got > most { trouble(Some(63)) } else { "The download was stopped.".to_owned() });
        }
        progress(got, total);
        match ended {
            Ok(None) => std::thread::sleep(Duration::from_millis(200)),
            Ok(Some(end)) => break end.code(),
            Err(_) => break None,
        }
    };
    let _ = std::fs::remove_file(&headers);
    if end == Some(0) { Ok(()) } else { Err(trouble(end)) }
}

/// The size of the file being sent, from the headers curl saved. Each redirect adds a block of its own.
fn length(headers: &str) -> Option<u64> {
    let (mut sent, mut size) = (false, None);
    for line in headers.lines() {
        if line.starts_with("HTTP/") {
            sent = line.split(' ').nth(1).is_some_and(|code| code.starts_with('2'));
            size = None;
        } else if let Some((name, value)) = line.split_once(':')
            && sent
            && name.eq_ignore_ascii_case("content-length")
        {
            size = value.trim().parse().ok().filter(|n| *n > 0);
        }
    }
    size
}

/// Why curl gave up, from its exit code.
fn trouble(code: Option<i32>) -> String {
    match code {
        Some(6 | 7) => "Couldn't reach GitHub. Check the internet connection.".to_owned(),
        Some(22) => "GitHub doesn't have that file.".to_owned(),
        Some(28) => "The download took too long.".to_owned(),
        Some(63) => "The file was bigger than expected.".to_owned(),
        Some(n) => format!("The download failed (curl error {n})."),
        None => "The download failed.".to_owned(),
    }
}

/// The text at `url`, or a plain sentence saying why it couldn't be had.
pub fn text(url: &str, limit: Duration) -> Result<String, String> {
    let curl = curl().ok_or("Looking for updates needs curl, which isn't on this computer.")?;
    let failed = || "The update check couldn't reach GitHub.".to_owned();
    let mut child = command(&curl)
        .args(["--max-time", &limit.as_secs().max(1).to_string(), "--max-filesize", "1000000", url])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| failed())?;
    let mut out = child.stdout.take().ok_or_else(failed)?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = tx.send(out.read_to_end(&mut bytes).map(|_| bytes));
    });
    // curl keeps to its own time limit; this is for one that hangs anyway.
    let got = rx.recv_timeout(limit + Duration::from_secs(2));
    if got.is_err() {
        let _ = child.kill();
    }
    let ok = child.wait().is_ok_and(|s| s.success());
    match got {
        Ok(Ok(bytes)) if ok => String::from_utf8(bytes).map_err(|_| failed()),
        _ => Err(failed()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_comes_from_the_last_answer() {
        let hop = "HTTP/1.1 302 Found
Content-Length: 12

";
        assert_eq!(length(hop), None);
        assert_eq!(length(&format!("{hop}HTTP/2 200
content-length: 5000

")), Some(5000));
        assert_eq!(length(&format!("{hop}HTTP/2 200
server: x

")), None);
    }

    #[test]
    fn curl_codes_read_plainly() {
        assert!(trouble(Some(7)).contains("internet connection"));
        assert_eq!(trouble(Some(22)), "GitHub doesn't have that file.");
        assert_eq!(trouble(Some(35)), "The download failed (curl error 35).");
    }
}
