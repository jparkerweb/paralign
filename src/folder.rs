//! Folder comparison without any window code: scan, judge, plan and carry out.

use crate::doc::Doc;
use crate::text_rules::TextRules;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Content {
    Crc,
    Binary,
    Rules,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Rules {
    pub size: bool,
    pub time: bool,
    pub tolerance: u32,
    pub ignore_dst: bool,
    pub ignore_zone: bool,
    pub name_case: bool,
    pub content: bool,
    pub method: Content,
    pub skip_if_quick_same: bool,
    pub overrides_quick: bool,
    pub skip_protected: bool,
    pub include: String,
    pub exclude: String,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            size: true,
            time: true,
            tolerance: 2,
            ignore_dst: false,
            ignore_zone: false,
            name_case: false,
            content: false,
            method: Content::Binary,
            skip_if_quick_same: false,
            overrides_quick: true,
            skip_protected: true,
            include: "*".into(),
            exclude: String::new(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Meta {
    pub size: u64,
    /// Milliseconds since 1970.
    pub time: i64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Same,
    /// Differs only in ways the text rules call unimportant.
    Minor,
    LeftNewer,
    RightNewer,
    Different,
    LeftOnly,
    RightOnly,
    Unreadable,
}

#[derive(Clone, Debug)]
pub struct Node {
    /// Name on each side; they can differ in upper and lower case.
    pub lname: Option<String>,
    pub rname: Option<String>,
    pub dir: bool,
    pub left: Option<Meta>,
    pub right: Option<Meta>,
    pub state: State,
    pub checked: bool,
    pub kids: Vec<Node>,
}

impl Node {
    pub fn name(&self) -> &str {
        self.lname.as_deref().or(self.rname.as_deref()).unwrap_or("")
    }
}

#[derive(Default)]
pub struct Progress {
    pub stop: AtomicBool,
    pub seen: AtomicUsize,
}

impl Progress {
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

/// `*` and `?` wildcards, ignoring case.
pub fn wild(pat: &str, name: &str) -> bool {
    let p: Vec<char> = pat.to_lowercase().chars().collect();
    let n: Vec<char> = name.to_lowercase().chars().collect();
    let (mut i, mut j, mut star, mut mark) = (0, 0, None, 0);
    while j < n.len() {
        if i < p.len() && p[i] == '*' {
            star = Some(i);
            mark = j;
            i += 1;
        } else if i < p.len() && (p[i] == '?' || p[i] == n[j]) {
            i += 1;
            j += 1;
        } else if let Some(s) = star {
            i = s + 1;
            mark += 1;
            j = mark;
        } else {
            return false;
        }
    }
    p[i..].iter().all(|c| *c == '*')
}

/// Masks are separated by `;`. One ending in a slash is about folders, the rest are about files.
fn masks(list: &str, dirs: bool) -> Vec<&str> {
    list.split(';')
        .map(str::trim)
        .filter(|m| !m.is_empty() && m.ends_with(['/', '\\']) == dirs)
        .map(|m| m.trim_end_matches(['/', '\\']))
        .collect()
}

fn wanted(name: &str, dir: bool, r: &Rules) -> bool {
    let inc = masks(&r.include, dir);
    let exc = masks(&r.exclude, dir);
    (inc.is_empty() || inc.iter().any(|m| wild(m, name))) && !exc.iter().any(|m| wild(m, name))
}

#[cfg(windows)]
fn protected(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes() & 0x6 == 0x6
}
#[cfg(not(windows))]
fn protected(_: &std::fs::Metadata) -> bool {
    false
}

struct Item {
    name: String,
    dir: bool,
    meta: Meta,
}

fn list(p: &Path, r: &Rules) -> std::io::Result<Vec<Item>> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(p)?.flatten() {
        let Ok(m) = e.metadata() else { continue };
        // Links are left alone, so a link to a parent can't loop and nothing is copied through one.
        if m.file_type().is_symlink() || (r.skip_protected && protected(&m)) {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        if wanted(&name, m.is_dir(), r) {
            let time = m.modified().map(millis).unwrap_or(0);
            out.push(Item { name, dir: m.is_dir(), meta: Meta { size: m.len(), time } });
        }
    }
    Ok(out)
}

pub fn millis(t: SystemTime) -> i64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_millis() as i64,
        Err(e) => -(e.duration().as_millis() as i64),
    }
}

/// Whether two timestamps count as equal, and otherwise which one is newer.
pub fn judge_time(l: i64, r: i64, rules: &Rules) -> std::cmp::Ordering {
    let tol = rules.tolerance as i64 * 1000;
    let gap = (l - r).abs();
    const HOUR: i64 = 3_600_000;
    let near = |x: i64| x.abs() <= tol;
    let to_hour = gap - (gap + HOUR / 2) / HOUR * HOUR;
    let same = near(gap)
        || (rules.ignore_dst && near(gap - HOUR))
        || (rules.ignore_zone && gap <= 26 * HOUR && near(to_hour));
    if same { std::cmp::Ordering::Equal } else { l.cmp(&r) }
}

pub fn quick(l: &Meta, r: &Meta, rules: &Rules) -> State {
    use std::cmp::Ordering::*;
    if rules.time {
        match judge_time(l.time, r.time, rules) {
            Greater => return State::LeftNewer,
            Less => return State::RightNewer,
            Equal => {}
        }
    }
    if rules.size && l.size != r.size { State::Different } else { State::Same }
}

pub fn crc_of(p: &Path, stop: &Progress) -> std::io::Result<u32> {
    let mut f = std::fs::File::open(p)?;
    let mut h = crc32fast::Hasher::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 || stop.stopped() {
            return Ok(h.finalize());
        }
        h.update(&buf[..n]);
    }
}

fn fill(f: &mut impl Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}

fn bytes_equal(a: &Path, b: &Path, stop: &Progress) -> std::io::Result<bool> {
    let (mut fa, mut fb) = (std::fs::File::open(a)?, std::fs::File::open(b)?);
    let (mut ba, mut bb) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
    loop {
        let (na, nb) = (fill(&mut fa, &mut ba)?, fill(&mut fb, &mut bb)?);
        if ba[..na] != bb[..nb] {
            return Ok(false);
        }
        if na == 0 || stop.stopped() {
            return Ok(true);
        }
    }
}

pub fn content(a: &Path, b: &Path, method: Content, text: &TextRules, stop: &Progress) -> std::io::Result<State> {
    let (sa, sb) = (std::fs::metadata(a)?.len(), std::fs::metadata(b)?.len());
    let same = match method {
        Content::Crc => sa == sb && crc_of(a, stop)? == crc_of(b, stop)?,
        _ => sa == sb && bytes_equal(a, b, stop)?,
    };
    if same {
        return Ok(State::Same);
    }
    // Files this large are judged by their bytes alone.
    if method == Content::Rules && sa.max(sb) < 32 << 20 {
        let (da, db) = (Doc::load(a)?, Doc::load(b)?);
        let keys = |d: &Doc| d.lines.iter().map(|l| text.key(l)).collect::<Vec<_>>();
        if keys(&da) == keys(&db) {
            return Ok(State::Minor);
        }
    }
    Ok(State::Different)
}

pub fn scan(l: Option<&Path>, r: Option<&Path>, rules: &Rules, text: &TextRules, pr: &Progress) -> std::io::Result<Vec<Node>> {
    let mut map: BTreeMap<(bool, String), Node> = BTreeMap::new();
    for (left, root) in [(true, l), (false, r)] {
        let Some(root) = root else { continue };
        for it in list(root, rules)? {
            pr.seen.fetch_add(1, Ordering::Relaxed);
            let key = if rules.name_case { it.name.clone() } else { it.name.to_lowercase() };
            let n = map.entry((!it.dir, key)).or_insert_with(|| Node {
                lname: None,
                rname: None,
                dir: it.dir,
                left: None,
                right: None,
                state: State::Same,
                checked: false,
                kids: Vec::new(),
            });
            if left {
                n.lname = Some(it.name);
                n.left = Some(it.meta);
            } else {
                n.rname = Some(it.name);
                n.right = Some(it.meta);
            }
        }
    }
    let mut out: Vec<Node> = map.into_values().collect();
    for n in &mut out {
        if pr.stopped() {
            break;
        }
        let lp = n.lname.as_ref().and_then(|x| Some(l?.join(x)));
        let rp = n.rname.as_ref().and_then(|x| Some(r?.join(x)));
        if n.dir {
            match scan(lp.as_deref(), rp.as_deref(), rules, text, pr) {
                Ok(kids) => {
                    n.kids = kids;
                    n.state = sum_up(n);
                }
                Err(_) => n.state = State::Unreadable,
            }
            continue;
        }
        n.state = match (&n.left, &n.right) {
            (Some(a), Some(b)) => quick(a, b, rules),
            (Some(_), None) => State::LeftOnly,
            _ => State::RightOnly,
        };
        if let (true, Some(a), Some(b)) = (rules.content, &lp, &rp) {
            if n.state != State::Same || !rules.skip_if_quick_same {
                n.checked = true;
                let found = content(a, b, rules.method, text, pr).unwrap_or(State::Unreadable);
                n.state = merge_verdict(n.state, found, rules.overrides_quick);
            }
        }
    }
    Ok(out)
}

/// Joins the quick test and the content test. Newer or older is kept for files that do differ.
pub fn merge_verdict(quick: State, found: State, overrides: bool) -> State {
    match found {
        State::Different if quick == State::Same => State::Different,
        State::Different => quick,
        State::Same | State::Minor if !overrides && quick != State::Same => quick,
        other => other,
    }
}

/// A folder's own state, taken from what's inside it.
pub fn sum_up(n: &Node) -> State {
    match (&n.left, &n.right) {
        (Some(_), None) => return State::LeftOnly,
        (None, Some(_)) => return State::RightOnly,
        _ => {}
    }
    let mut kinds = n.kids.iter().map(|k| k.state).filter(|s| *s != State::Same);
    match kinds.next() {
        None => State::Same,
        Some(first) if kinds.all(|s| s == first) => match first {
            State::LeftOnly => State::LeftNewer,
            State::RightOnly => State::RightNewer,
            other => other,
        },
        _ => State::Different,
    }
}

pub fn refresh_dirs(nodes: &mut [Node]) {
    for n in nodes.iter_mut().filter(|n| n.dir && n.state != State::Unreadable) {
        refresh_dirs(&mut n.kids);
        n.state = sum_up(n);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Preset {
    UpdateRight,
    UpdateLeft,
    UpdateBoth,
    MirrorRight,
    MirrorLeft,
}

impl Preset {
    pub const ALL: [Preset; 5] =
        [Preset::UpdateRight, Preset::UpdateLeft, Preset::UpdateBoth, Preset::MirrorRight, Preset::MirrorLeft];
    pub fn label(self) -> &'static str {
        match self {
            Preset::UpdateRight => "Update right",
            Preset::UpdateLeft => "Update left",
            Preset::UpdateBoth => "Update both",
            Preset::MirrorRight => "Mirror to right",
            Preset::MirrorLeft => "Mirror to left",
        }
    }
    pub fn about(self) -> &'static str {
        match self {
            Preset::UpdateRight => "Sends newer and left-only files to the right. Removes nothing.",
            Preset::UpdateLeft => "Sends newer and right-only files to the left. Removes nothing.",
            Preset::UpdateBoth => "Gives each side whatever is newer or missing. Removes nothing.",
            Preset::MirrorRight => "Makes the right side match the left, removing extras on the right.",
            Preset::MirrorLeft => "Makes the left side match the right, removing extras on the left.",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Copy { from: PathBuf, to: PathBuf },
    Delete { path: PathBuf },
    Move { from: PathBuf, to: PathBuf },
    MakeDir { path: PathBuf },
    /// Removes a folder only when nothing is left in it.
    DropDir { path: PathBuf },
    Touch { from: PathBuf, to: PathBuf },
}

#[derive(Clone, Debug)]
pub struct Step {
    pub op: Op,
    pub rel: String,
    /// True when the step changes the right side.
    pub to_right: bool,
    pub on: bool,
}

pub fn plan(nodes: &[Node], l: &Path, r: &Path, preset: Preset) -> Vec<Step> {
    let mut out = Vec::new();
    walk(nodes, l, r, "", preset, &mut out);
    out
}

fn walk(nodes: &[Node], l: &Path, r: &Path, rel: &str, preset: Preset, out: &mut Vec<Step>) {
    use Preset::*;
    for n in nodes {
        let lp = l.join(n.lname.as_deref().unwrap_or(n.name()));
        let rp = r.join(n.rname.as_deref().unwrap_or(n.name()));
        let rel = if rel.is_empty() { n.name().to_owned() } else { format!("{rel}/{}", n.name()) };
        let right = Step { op: Op::Copy { from: lp.clone(), to: rp.clone() }, rel: rel.clone(), to_right: true, on: true };
        let left = Step { op: Op::Copy { from: rp.clone(), to: lp.clone() }, rel: rel.clone(), to_right: false, on: true };
        let both = n.left.is_some() && n.right.is_some();
        // One-sided folders go file by file, so filtered-out files inside are never touched.
        if n.dir && (both || !n.kids.is_empty()) {
            walk(&n.kids, &lp, &rp, &rel, preset, out);
        }
        if n.dir && !both {
            let extra = if n.left.is_some() { (preset == MirrorLeft).then_some((lp.clone(), false)) } else { (preset == MirrorRight).then_some((rp.clone(), true)) };
            if let Some((path, to_right)) = extra {
                out.push(Step { op: Op::DropDir { path }, rel, to_right, on: true });
                continue;
            }
        }
        if n.dir && (both || !n.kids.is_empty()) {
            continue;
        }
        if n.dir {
            let (path, to_right) = if n.left.is_some() { (rp, true) } else { (lp, false) };
            let wants = match preset {
                UpdateBoth => true,
                UpdateRight | MirrorRight => to_right,
                UpdateLeft | MirrorLeft => !to_right,
            };
            if wants {
                out.push(Step { op: Op::MakeDir { path }, rel, to_right, on: true });
            }
            continue;
        }
        match (n.state, preset) {
            (State::Same | State::Unreadable, _) => {}
            (State::LeftOnly, UpdateRight | UpdateBoth | MirrorRight) => out.push(right),
            (State::LeftOnly, MirrorLeft) => out.push(Step { op: Op::Delete { path: lp }, rel, to_right: false, on: true }),
            (State::RightOnly, UpdateLeft | UpdateBoth | MirrorLeft) => out.push(left),
            (State::RightOnly, MirrorRight) => out.push(Step { op: Op::Delete { path: rp }, rel, to_right: true, on: true }),
            (State::LeftNewer, UpdateRight | UpdateBoth) => out.push(right),
            (State::RightNewer, UpdateLeft | UpdateBoth) => out.push(left),
            (State::LeftOnly | State::RightOnly, _) => {}
            (_, MirrorRight) => out.push(right),
            (_, MirrorLeft) => out.push(left),
            _ => {}
        }
    }
}

/// Copies the listed items to the other side file by file, leaving filtered-out files alone.
pub fn copy_steps(n: &Node, from: &Path, to: &Path, from_left: bool, rel: &str, out: &mut Vec<Step>) {
    let (src, dst) = if from_left { (&n.lname, &n.rname) } else { (&n.rname, &n.lname) };
    let Some(src) = src else { return };
    let (a, b) = (from.join(src), to.join(dst.as_ref().unwrap_or(src)));
    let rel = if rel.is_empty() { n.name().to_owned() } else { format!("{rel}/{}", n.name()) };
    if n.dir {
        out.push(Step { op: Op::MakeDir { path: b.clone() }, rel: rel.clone(), to_right: from_left, on: true });
        for k in &n.kids {
            copy_steps(k, &a, &b, from_left, &rel, out);
        }
    } else {
        out.push(Step { op: Op::Copy { from: a, to: b }, rel, to_right: from_left, on: true });
    }
}

fn inside(child: &Path, parent: &Path) -> bool {
    let canon = |p: &Path| {
        let mut base = p.to_owned();
        let mut rest = Vec::new();
        loop {
            if let Ok(c) = base.canonicalize() {
                return rest.iter().rev().fold(c, |a: PathBuf, x| a.join(x));
            }
            match (base.file_name().map(|x| x.to_owned()), base.parent().map(Path::to_owned)) {
                (Some(f), Some(up)) => {
                    rest.push(f);
                    base = up;
                }
                _ => return p.to_owned(),
            }
        }
    };
    canon(child).starts_with(canon(parent))
}

fn set_time(p: &Path, t: SystemTime) -> std::io::Result<()> {
    std::fs::File::options().write(true).open(p)?.set_times(std::fs::FileTimes::new().set_modified(t))
}

fn copy_all(from: &Path, to: &Path, pr: &Progress) -> std::io::Result<()> {
    let m = std::fs::symlink_metadata(from)?;
    if pr.stopped() || m.file_type().is_symlink() {
        return Ok(());
    }
    if m.is_dir() {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            copy_all(&e.path(), &to.join(e.file_name()), pr)?;
        }
        return Ok(());
    }
    if let Some(up) = to.parent() {
        std::fs::create_dir_all(up)?;
    }
    // Copied beside the target first, so a failed copy never leaves a damaged file behind.
    let mut name = to.file_name().unwrap_or_default().to_owned();
    name.push(".paralign-part");
    let part = to.with_file_name(name);
    let done = std::fs::copy(from, &part)
        .and_then(|_| set_time(&part, m.modified()?).or(Ok(())))
        .and_then(|_| std::fs::rename(&part, to));
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    pr.seen.fetch_add(1, Ordering::Relaxed);
    done
}

pub fn run(op: &Op, pr: &Progress) -> Result<(), String> {
    let say = |p: &Path, e: String| format!("{}: {e}", p.display());
    match op {
        Op::Copy { from, to } | Op::Move { from, to } => {
            if inside(to, from) {
                return Err(say(from, "a folder can't be put inside itself".into()));
            }
            if let Op::Move { .. } = op {
                if to.exists() {
                    return Err(say(to, "something with that name is already there".into()));
                }
                if let Some(up) = to.parent() {
                    std::fs::create_dir_all(up).map_err(|e| say(up, e.to_string()))?;
                }
                return std::fs::rename(from, to).map_err(|e| say(from, e.to_string()));
            }
            copy_all(from, to, pr).map_err(|e| say(from, e.to_string()))
        }
        // Goes to the recycle bin, so a mistake can be undone.
        Op::Delete { path } => trash::delete(path).map_err(|e| say(path, e.to_string())),
        Op::DropDir { path } => {
            let _ = std::fs::remove_dir(path);
            Ok(())
        }
        Op::MakeDir { path } => std::fs::create_dir_all(path).map_err(|e| say(path, e.to_string())),
        Op::Touch { from, to } => std::fs::metadata(from)
            .and_then(|m| set_time(to, m.modified()?))
            .map_err(|e| say(to, e.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("paralign-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(p.join("l/sub")).unwrap();
        std::fs::create_dir_all(p.join("r/sub")).unwrap();
        p
    }

    fn put(p: PathBuf, text: &str, secs: i64) {
        std::fs::write(&p, text).unwrap();
        set_time(&p, UNIX_EPOCH + std::time::Duration::from_secs(secs as u64)).unwrap();
    }

    fn state<'a>(n: &'a [Node], name: &str) -> &'a Node {
        n.iter().find(|x| x.name() == name).unwrap()
    }

    #[test]
    fn time_rules() {
        let mut r = Rules::default();
        use std::cmp::Ordering::*;
        assert_eq!(judge_time(10_000, 12_000, &r), Equal);
        assert_eq!(judge_time(10_000, 12_001, &r), Less);
        assert_eq!(judge_time(3_600_000, 0, &r), Greater);
        r.ignore_dst = true;
        assert_eq!(judge_time(3_601_000, 0, &r), Equal);
        assert_eq!(judge_time(7_200_000, 0, &r), Greater);
        r.ignore_zone = true;
        assert_eq!(judge_time(7_200_000, 0, &r), Equal);
        assert_eq!(judge_time(5_400_000, 0, &r), Greater);
    }

    #[test]
    fn wildcards() {
        assert!(wild("*.TXT", "notes.txt"));
        assert!(wild("a?c*", "abcdef"));
        assert!(!wild("*.txt", "notes.txt.bak"));
    }

    #[test]
    fn scan_then_sync_both_ways() {
        let t = temp("sync");
        let (l, r) = (t.join("l"), t.join("r"));
        put(l.join("same.txt"), "x", 1000);
        put(r.join("same.txt"), "x", 1001);
        put(l.join("newer.txt"), "new", 9000);
        put(r.join("newer.txt"), "old", 1000);
        put(l.join("sub/only.txt"), "left", 1000);
        put(r.join("extra.log"), "right", 1000);
        let (rules, text, pr) = (Rules::default(), TextRules::default(), Progress::default());
        let nodes = scan(Some(&l), Some(&r), &rules, &text, &pr).unwrap();
        assert_eq!(state(&nodes, "same.txt").state, State::Same);
        assert_eq!(state(&nodes, "newer.txt").state, State::LeftNewer);
        assert_eq!(state(&nodes, "extra.log").state, State::RightOnly);
        assert_eq!(state(&nodes, "sub").state, State::LeftNewer);

        let mirror = plan(&nodes, &l, &r, Preset::MirrorRight);
        assert_eq!(mirror.len(), 3);
        assert!(mirror.iter().any(|s| matches!(&s.op, Op::Delete { path } if path.ends_with("extra.log"))));

        for s in plan(&nodes, &l, &r, Preset::UpdateBoth) {
            run(&s.op, &pr).unwrap();
        }
        let after = scan(Some(&l), Some(&r), &rules, &text, &pr).unwrap();
        assert!(after.iter().all(|n| n.state == State::Same), "{after:?}");
        assert_eq!(std::fs::read_to_string(r.join("newer.txt")).unwrap(), "new");
        std::fs::remove_dir_all(t).unwrap();
    }

    #[test]
    fn content_beats_timestamps() {
        let t = temp("content");
        let (l, r) = (t.join("l"), t.join("r"));
        put(l.join("a.txt"), "Hello  there\n", 5000);
        put(r.join("a.txt"), "Hello there\n", 1000);
        put(l.join("b.txt"), "same", 5000);
        put(r.join("b.txt"), "same", 1000);
        let text = TextRules { ignore_inner: true, ..Default::default() };
        let rules = Rules { content: true, method: Content::Rules, ..Default::default() };
        let nodes = scan(Some(&l), Some(&r), &rules, &text, &Progress::default()).unwrap();
        assert_eq!(state(&nodes, "a.txt").state, State::Minor);
        assert_eq!(state(&nodes, "b.txt").state, State::Same);
        std::fs::remove_dir_all(t).unwrap();
    }

    #[test]
    fn a_folder_cannot_be_copied_into_itself() {
        let t = temp("self");
        let op = Op::Copy { from: t.join("l"), to: t.join("l/sub/l") };
        assert!(run(&op, &Progress::default()).is_err());
        std::fs::remove_dir_all(t).unwrap();
    }
}
