//! Two folders side by side as one tree.

use super::{Cx, View, empty, group, overview, pad, path_box, plural};
use crate::folder::{self, Content, Node, Op, Preset, Progress, Rules, State, Step};
use crate::store::Kind;
use crate::text_rules::TextRules;
use crate::theme::{Icon, Pal, act, draw_icon, sep, toggle};
use egui::{Align2, Color32, FontId, Key, Modifiers, Rect, Sense, Stroke, Ui, pos2, vec2};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, mpsc};

type Trail = Vec<usize>;
type Todo = Box<dyn FnOnce(&mut FolderView, &mut Cx)>;

enum Done {
    Scan(std::io::Result<Vec<Node>>),
    Checked(Vec<(Trail, State)>),
    Ops { ok: usize, errors: Vec<String> },
}

struct Job {
    name: &'static str,
    progress: Arc<Progress>,
    rx: mpsc::Receiver<Done>,
    total: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Show {
    All,
    Diffs,
    Same,
    NoOrphans,
    Orphans,
    LeftNewer,
    RightNewer,
}

impl Show {
    const EXTRA: [(Show, &'static str); 4] = [
        (Show::NoOrphans, "In both folders"),
        (Show::Orphans, "On one side only"),
        (Show::LeftNewer, "Newer on the left"),
        (Show::RightNewer, "Newer on the right"),
    ];
    fn takes(self, s: State) -> bool {
        let one = matches!(s, State::LeftOnly | State::RightOnly);
        match self {
            Show::All => true,
            Show::Diffs => s != State::Same,
            Show::Same => s == State::Same,
            Show::NoOrphans => !one,
            Show::Orphans => one,
            Show::LeftNewer => s == State::LeftNewer,
            Show::RightNewer => s == State::RightNewer,
        }
    }
}

struct RowRef {
    trail: Trail,
    depth: usize,
}

enum Dialog {
    None,
    /// Steps waiting for a yes.
    Confirm { title: String, steps: Vec<Step> },
    Sync { preset: Preset, steps: Vec<Step> },
    Rename { trail: Trail, text: String },
    NewFolder { text: String, left: bool },
    Errors(Vec<String>),
}

pub struct FolderView {
    boxes: [String; 2],
    roots: [PathBuf; 2],
    rules: Rules,
    draft: Rules,
    text: TextRules,
    nodes: Vec<Node>,
    open: BTreeSet<String>,
    show: Show,
    rows: Vec<RowRef>,
    sel: BTreeSet<Trail>,
    cursor: Option<Trail>,
    anchor: usize,
    side_left: bool,
    job: Option<Job>,
    dialog: Dialog,
    rules_open: bool,
    error: Option<String>,
    top: f32,
    view_h: f32,
    scroll_to: Option<f32>,
    expand_first: bool,
}

const ROW_H: f32 = 22.0;

fn at<'a>(nodes: &'a [Node], t: &[usize]) -> Option<&'a Node> {
    let n = nodes.get(*t.first()?)?;
    if t.len() == 1 { Some(n) } else { at(&n.kids, &t[1..]) }
}

fn at_mut<'a>(nodes: &'a mut [Node], t: &[usize]) -> Option<&'a mut Node> {
    let n = nodes.get_mut(*t.first()?)?;
    if t.len() == 1 { Some(n) } else { at_mut(&mut n.kids, &t[1..]) }
}

/// The path of an item on one side, using the other side's name where it's missing.
fn full(nodes: &[Node], root: &Path, t: &[usize], left: bool) -> PathBuf {
    let mut p = root.to_owned();
    for k in 1..=t.len() {
        if let Some(n) = at(nodes, &t[..k]) {
            let own = if left { &n.lname } else { &n.rname };
            p.push(own.as_deref().unwrap_or(n.name()));
        }
    }
    p
}

fn rel(nodes: &[Node], t: &[usize]) -> String {
    (1..=t.len()).filter_map(|k| at(nodes, &t[..k])).map(|n| n.name().to_lowercase()).collect::<Vec<_>>().join("/")
}

fn when(ms: i64) -> String {
    use chrono::{Local, TimeZone};
    Local.timestamp_millis_opt(ms).single().map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_default()
}

fn size_text(n: u64) -> String {
    if n < 10_000_000 { group(n) } else { format!("{} KB", group(n / 1024)) }
}

fn dir_size(n: &Node, left: bool) -> u64 {
    if n.dir {
        n.kids.iter().map(|k| dir_size(k, left)).sum()
    } else {
        (if left { n.left } else { n.right }).map_or(0, |m| m.size)
    }
}

pub fn state_colour(s: State, pal: &Pal) -> Color32 {
    match s {
        State::Same => pal.text,
        State::Minor => pal.minor,
        State::LeftNewer | State::LeftOnly => pal.left,
        State::RightNewer | State::RightOnly => pal.right,
        State::Different => pal.diff,
        State::Unreadable => pal.conflict,
    }
}

fn state_words(s: State) -> &'static str {
    match s {
        State::Same => "Matching",
        State::Minor => "Only minor differences",
        State::LeftNewer => "Newer on the left",
        State::RightNewer => "Newer on the right",
        State::Different => "Different",
        State::LeftOnly => "Only on the left",
        State::RightOnly => "Only on the right",
        State::Unreadable => "Couldn't be read",
    }
}

/// The mark in the middle column.
fn state_mark(p: &egui::Painter, c: egui::Pos2, s: State, checked: bool, pal: &Pal) {
    let col = state_colour(s, pal);
    let r = Rect::from_center_size(c, vec2(15.0, 15.0));
    match s {
        State::Same if checked => draw_icon(p, r, Icon::Equal, pal.ok, pal),
        State::Same => {
            p.circle_filled(c, 2.0, pal.dim);
        }
        State::Minor => draw_icon(p, r, Icon::Minor, col, pal),
        State::LeftNewer => draw_icon(p, r, Icon::ToRight, col, pal),
        State::RightNewer => draw_icon(p, r, Icon::ToLeft, col, pal),
        State::Different => draw_icon(p, r, Icon::NotEqual, col, pal),
        State::LeftOnly | State::RightOnly => {
            let left = s == State::LeftOnly;
            let half = Rect::from_center_size(c + vec2(if left { -4.0 } else { 4.0 }, 0.0), vec2(6.0, 11.0));
            let other = Rect::from_center_size(c + vec2(if left { 4.0 } else { -4.0 }, 0.0), vec2(6.0, 11.0));
            p.rect_filled(half, 1.0, col);
            p.rect_stroke(other, 1.0, Stroke::new(1.0, pal.line), egui::StrokeKind::Inside);
        }
        State::Unreadable => draw_icon(p, r, Icon::Close, col, pal),
    }
}

impl FolderView {
    pub fn new(paths: Vec<PathBuf>) -> Self {
        let p = pad(paths, 2);
        let mut v = Self {
            boxes: [p[0].display().to_string(), p[1].display().to_string()],
            roots: [p[0].clone(), p[1].clone()],
            rules: Rules::default(),
            draft: Rules::default(),
            text: TextRules::default(),
            nodes: Vec::new(),
            open: BTreeSet::new(),
            show: Show::All,
            rows: Vec::new(),
            sel: BTreeSet::new(),
            cursor: None,
            anchor: 0,
            side_left: true,
            job: None,
            dialog: Dialog::None,
            rules_open: false,
            error: None,
            top: 0.0,
            view_h: 400.0,
            scroll_to: None,
            expand_first: true,
        };
        v.rescan();
        v
    }

    fn start(&mut self, name: &'static str, total: usize, work: impl FnOnce(&Progress) -> Done + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        let progress = Arc::new(Progress::default());
        let p = progress.clone();
        std::thread::spawn(move || {
            let _ = tx.send(work(&p));
        });
        self.job = Some(Job { name, progress, rx, total });
    }

    fn rescan(&mut self) {
        if let Some(j) = self.job.take() {
            j.progress.stop.store(true, Ordering::Relaxed);
        }
        self.error = None;
        let [l, r] = self.roots.clone();
        if l.as_os_str().is_empty() || r.as_os_str().is_empty() {
            return;
        }
        for p in [&l, &r] {
            if !p.is_dir() {
                self.error = Some(format!("{} isn't a folder that can be opened.", p.display()));
                self.nodes.clear();
                self.flatten();
                return;
            }
        }
        let (rules, text) = (self.rules.clone(), self.text.clone());
        self.start("Comparing", 0, move |p| Done::Scan(folder::scan(Some(&l), Some(&r), &rules, &text, p)));
    }

    fn run(&mut self, steps: Vec<Step>) {
        let ops: Vec<Op> = steps.into_iter().filter(|s| s.on).map(|s| s.op).collect();
        self.start("Working", ops.len(), move |p| {
            let (mut ok, mut errors) = (0, Vec::new());
            for op in ops {
                if p.stopped() {
                    errors.push("Stopped before everything was done.".into());
                    break;
                }
                match folder::run(&op, p) {
                    Ok(()) => ok += 1,
                    Err(e) => errors.push(e),
                }
            }
            Done::Ops { ok, errors }
        });
    }

    fn poll(&mut self, cx: &mut Cx) {
        let Some(j) = &self.job else { return };
        let done = match j.rx.try_recv() {
            Ok(d) => d,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => {
                self.job = None;
                self.error = Some("That stopped unexpectedly. Try refreshing.".into());
                return;
            }
        };
        let cut_short = j.progress.stopped();
        self.job = None;
        match done {
            Done::Scan(Ok(nodes)) => {
                if cut_short {
                    cx.say("Stopped early, so this list isn't complete. Refresh to finish it.");
                }
                let keep: BTreeSet<String> = self.sel.iter().map(|t| rel(&self.nodes, t)).collect();
                self.nodes = nodes;
                if std::mem::take(&mut self.expand_first) {
                    // Open the folders that hold differences, so they're seen straight away.
                    let mut open = BTreeSet::new();
                    each(&self.nodes, &mut Vec::new(), &mut |t, n| {
                        if n.dir && !matches!(n.state, State::Same | State::LeftOnly | State::RightOnly) {
                            open.insert(rel(&self.nodes, t));
                        }
                    });
                    self.open = open;
                }
                let mut sel = BTreeSet::new();
                each(&self.nodes, &mut Vec::new(), &mut |t, _| {
                    if keep.contains(&rel(&self.nodes, t)) {
                        sel.insert(t.clone());
                    }
                });
                self.cursor = sel.first().cloned();
                self.sel = sel;
                self.flatten();
            }
            Done::Scan(Err(e)) => self.error = Some(format!("Couldn't read a folder: {e}")),
            Done::Checked(list) => {
                let (mut same, mut diff) = (0, 0);
                for (t, s) in list {
                    if let Some(n) = at_mut(&mut self.nodes, &t) {
                        let quick = match (&n.left, &n.right) {
                            (Some(a), Some(b)) => folder::quick(a, b, &self.rules),
                            _ => n.state,
                        };
                        n.checked = true;
                        n.state = folder::merge_verdict(quick, s, true);
                        if matches!(s, State::Same | State::Minor) { same += 1 } else { diff += 1 }
                    }
                }
                folder::refresh_dirs(&mut self.nodes);
                self.flatten();
                cx.say(format!("Contents checked: {same} matching, {diff} different."));
            }
            Done::Ops { ok, errors } => {
                cx.say(format!("{} done.", plural(ok, "step", "steps")));
                if !errors.is_empty() {
                    self.dialog = Dialog::Errors(errors);
                }
                self.rescan();
            }
        }
    }

    fn flatten(&mut self) {
        fn any(n: &Node, show: Show) -> bool {
            if n.dir && !n.kids.is_empty() { n.kids.iter().any(|k| any(k, show)) } else { show.takes(n.state) }
        }
        fn go(v: &FolderView, nodes: &[Node], trail: &mut Trail, path: &str, out: &mut Vec<RowRef>) {
            for (i, n) in nodes.iter().enumerate() {
                if !any(n, v.show) {
                    continue;
                }
                trail.push(i);
                out.push(RowRef { trail: trail.clone(), depth: trail.len() - 1 });
                if n.dir {
                    let name = n.name().to_lowercase();
                    let p = if path.is_empty() { name } else { format!("{path}/{name}") };
                    if v.open.contains(&p) {
                        go(v, &n.kids, trail, &p, out);
                    }
                }
                trail.pop();
            }
        }
        let mut out = Vec::new();
        go(self, &self.nodes, &mut Vec::new(), "", &mut out);
        self.rows = out;
        self.sel.retain(|t| at(&self.nodes, t).is_some());
    }

    fn flip(&mut self, t: &[usize]) {
        let r = rel(&self.nodes, t);
        if !self.open.remove(&r) {
            self.open.insert(r);
        }
        self.flatten();
    }

    /// The selection without items already covered by a selected folder.
    fn picked(&self) -> Vec<Trail> {
        self.sel.iter().filter(|t| !(1..t.len()).any(|k| self.sel.contains(&t[..k]))).cloned().collect()
    }

    fn activate(&mut self, t: &[usize], cx: &mut Cx) {
        let Some(n) = at(&self.nodes, t) else { return };
        if n.dir {
            self.flip(t);
            return;
        }
        let (l, r) = (n.left.is_some(), n.right.is_some());
        let lp = if l { full(&self.nodes, &self.roots[0], t, true) } else { PathBuf::new() };
        let rp = if r { full(&self.nodes, &self.roots[1], t, false) } else { PathBuf::new() };
        let kind = Kind::for_file(if l { &lp } else { &rp });
        cx.open.push((kind, vec![lp, rp]));
    }

    fn ask_copy(&mut self, to_right: bool, cx: &mut Cx) {
        let mut steps = Vec::new();
        for t in self.picked() {
            let up = &t[..t.len() - 1];
            let from = full(&self.nodes, &self.roots[!to_right as usize], up, to_right);
            let to = full(&self.nodes, &self.roots[to_right as usize], up, !to_right);
            if let Some(n) = at(&self.nodes, &t) {
                folder::copy_steps(n, &from, &to, to_right, &rel(&self.nodes, up), &mut steps);
            }
        }
        if steps.is_empty() {
            cx.say("Nothing selected exists on that side.");
            return;
        }
        let files = steps.iter().filter(|s| matches!(s.op, Op::Copy { .. })).count();
        let title = format!("Copy {} to the {}?", plural(files, "file", "files"), if to_right { "right" } else { "left" });
        self.dialog = Dialog::Confirm { title, steps };
    }

    fn ask_delete(&mut self, sides: [bool; 2]) {
        let mut steps = Vec::new();
        for t in self.picked() {
            let Some(n) = at(&self.nodes, &t) else { continue };
            for (i, has) in [n.left.is_some(), n.right.is_some()].into_iter().enumerate() {
                if has && sides[i] {
                    let path = full(&self.nodes, &self.roots[i], &t, i == 0);
                    steps.push(Step { op: Op::Delete { path }, rel: rel(&self.nodes, &t), to_right: i == 1, on: true });
                }
            }
        }
        if !steps.is_empty() {
            let title = format!("Move {} to the recycle bin?", plural(steps.len(), "item", "items"));
            self.dialog = Dialog::Confirm { title, steps };
        }
    }

    fn match_dates(&mut self, from_left: bool) {
        let steps: Vec<Step> = self
            .picked()
            .iter()
            .filter(|t| at(&self.nodes, t).is_some_and(|n| !n.dir && n.left.is_some() && n.right.is_some()))
            .map(|t| {
                let (l, r) = (full(&self.nodes, &self.roots[0], t, true), full(&self.nodes, &self.roots[1], t, false));
                let (from, to) = if from_left { (l, r) } else { (r, l) };
                Step { op: Op::Touch { from, to }, rel: rel(&self.nodes, t), to_right: from_left, on: true }
            })
            .collect();
        if !steps.is_empty() {
            self.run(steps);
        }
    }

    fn check_contents(&mut self, method: Content) {
        let mut jobs = Vec::new();
        let trails: Vec<Trail> = if self.sel.is_empty() { (0..self.nodes.len()).map(|i| vec![i]).collect() } else { self.picked() };
        for t in trails {
            let Some(n) = at(&self.nodes, &t) else { continue };
            let mut add = |t: &Trail, n: &Node| {
                if !n.dir && n.left.is_some() && n.right.is_some() {
                    jobs.push((t.clone(), full(&self.nodes, &self.roots[0], t, true), full(&self.nodes, &self.roots[1], t, false)));
                }
            };
            add(&t, n);
            each(&n.kids, &mut t.clone(), &mut add);
        }
        let text = self.text.clone();
        self.start("Checking contents", jobs.len(), move |p| {
            let mut out = Vec::new();
            for (t, a, b) in jobs {
                let state = folder::content(&a, &b, method, &text, p).unwrap_or(State::Unreadable);
                // A check cut short proves nothing, so its answer isn't kept.
                if p.stopped() {
                    break;
                }
                out.push((t, state));
                p.seen.fetch_add(1, Ordering::Relaxed);
            }
            Done::Checked(out)
        });
    }

    /// Whether a row is a difference of its own. An open folder isn't: the rows under it say what differs.
    fn stands_out(&self, i: usize) -> bool {
        let row = &self.rows[i];
        let open = self.rows.get(i + 1).is_some_and(|r| r.depth > row.depth);
        !open && at(&self.nodes, &row.trail).is_some_and(|n| n.state != State::Same)
    }

    fn jump(&mut self, next: bool, cx: &mut Cx) {
        let now = self.cursor.as_ref().and_then(|c| self.rows.iter().position(|r| &r.trail == c));
        let hit = |i: &usize| self.stands_out(*i);
        let found = if next {
            (now.map_or(0, |n| n + 1)..self.rows.len()).find(hit)
        } else {
            (0..now.unwrap_or(0)).rev().find(hit)
        };
        match found {
            Some(i) => self.pick(i, Modifiers::NONE),
            None => cx.say(if next { "No more differences below." } else { "No more differences above." }),
        }
    }

    fn pick(&mut self, i: usize, m: Modifiers) {
        let Some(t) = self.rows.get(i).map(|r| r.trail.clone()) else { return };
        if m.shift {
            let last = self.rows.len() - 1;
            let (a, b) = (self.anchor.min(i).min(last), self.anchor.max(i).min(last));
            self.sel = self.rows[a..=b].iter().map(|r| r.trail.clone()).collect();
        } else if m.command {
            if !self.sel.remove(&t) {
                self.sel.insert(t.clone());
            }
            self.anchor = i;
        } else {
            self.sel = [t.clone()].into();
            self.anchor = i;
        }
        self.cursor = Some(t);
        let y = i as f32 * ROW_H;
        if y < self.top {
            self.scroll_to = Some(y);
        } else if y + ROW_H > self.top + self.view_h {
            self.scroll_to = Some(y + ROW_H - self.view_h);
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let pal = cx.pal;
        let idle = self.job.is_none();
        let some = !self.sel.is_empty() && idle;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (s, icon, name, tip) in [
                (Show::All, Icon::All, "All", "Show everything"),
                (Show::Diffs, Icon::NotEqual, "Changed", "Show only what differs"),
                (Show::Same, Icon::Equal, "Matching", "Show only what matches"),
            ] {
                if toggle(ui, pal, icon, name, tip, self.show == s) {
                    self.show = s;
                    self.flatten();
                }
            }
            let more = Show::EXTRA.iter().find(|e| e.0 == self.show).map_or("More", |e| e.1);
            ui.menu_button(more, |ui| {
                for (s, name) in Show::EXTRA {
                    if ui.selectable_label(self.show == s, name).clicked() {
                        self.show = s;
                        self.flatten();
                        ui.close();
                    }
                }
            });
            sep(ui, pal);
            if act(ui, pal, Icon::Up, "Previous", "Previous difference (Shift+F7)", true) {
                self.jump(false, cx);
            }
            if act(ui, pal, Icon::Down, "Next", "Next difference (F7)", true) {
                self.jump(true, cx);
            }
            if act(ui, pal, Icon::Expand, "Expand", "Open every folder", true) {
                let mut all = BTreeSet::new();
                each(&self.nodes, &mut Vec::new(), &mut |t, n| {
                    if n.dir {
                        all.insert(rel(&self.nodes, t));
                    }
                });
                self.open = all;
                self.flatten();
            }
            if act(ui, pal, Icon::Collapse, "Collapse", "Close every folder", true) {
                self.open.clear();
                self.flatten();
            }
            sep(ui, pal);
            if act(ui, pal, Icon::ToRight, "To right", "Copy the selection to the right (Ctrl+Right)", some) {
                self.ask_copy(true, cx);
            }
            if act(ui, pal, Icon::ToLeft, "To left", "Copy the selection to the left (Ctrl+Left)", some) {
                self.ask_copy(false, cx);
            }
            if act(ui, pal, Icon::Trash, "Delete", "Move the selection on the active side to the recycle bin", some) {
                self.ask_delete([self.side_left, !self.side_left]);
            }
            if act(ui, pal, Icon::Sync, "Sync", "Bring the two folders in line", idle && !self.nodes.is_empty()) {
                let preset = Preset::UpdateRight;
                let steps = folder::plan(&self.nodes, &self.roots[0], &self.roots[1], preset);
                self.dialog = Dialog::Sync { preset, steps };
            }
            sep(ui, pal);
            if act(ui, pal, Icon::Zoom, "Contents", "Read the files and compare what's inside", idle && !self.nodes.is_empty()) {
                self.check_contents(self.rules.method);
            }
            if act(ui, pal, Icon::Refresh, "Refresh", "Compare again (F5)", idle) {
                self.rescan();
            }
            if act(ui, pal, Icon::Swap, "Swap", "Swap the two sides", idle) {
                self.boxes.swap(0, 1);
                self.roots.swap(0, 1);
                self.sel.clear();
                self.rescan();
            }
            if toggle(ui, pal, Icon::Rules, "Rules", "Choose how files are compared", self.rules_open) {
                self.rules_open = !self.rules_open;
                self.draft = self.rules.clone();
            }
            sep(ui, pal);
            draw_icon(ui.painter(), Rect::from_center_size(ui.cursor().min + vec2(8.0, 21.0), vec2(14.0, 14.0)), Icon::Filter, pal.dim, pal);
            ui.add_space(18.0);
            let a = ui.add(egui::TextEdit::singleline(&mut self.rules.include).hint_text("Include, like *.txt").desired_width(105.0));
            let b = ui.add(egui::TextEdit::singleline(&mut self.rules.exclude).hint_text("Leave out, like *.tmp;.git/").desired_width(155.0));
            let a = a.on_hover_text("File names to show. Separate several with ; and end folder names with /");
            let b = b.on_hover_text("Names to leave out. Separate several with ; and end folder names with /");
            if (a.lost_focus() || b.lost_focus()) && ui.input(|i| i.key_pressed(Key::Enter)) {
                self.rescan();
            }
        });
    }

    fn keys(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if ui.ctx().egui_wants_keyboard_input() || !matches!(self.dialog, Dialog::None) || self.job.is_some() {
            return;
        }
        let hit = |m: Modifiers, k: Key| ui.input_mut(|i| i.consume_key(m, k));
        if hit(Modifiers::SHIFT, Key::F7) {
            self.jump(false, cx);
        }
        if hit(Modifiers::NONE, Key::F7) {
            self.jump(true, cx);
        }
        if hit(Modifiers::NONE, Key::F5) {
            self.rescan();
        }
        if hit(Modifiers::COMMAND, Key::ArrowRight) {
            self.ask_copy(true, cx);
        }
        if hit(Modifiers::COMMAND, Key::ArrowLeft) {
            self.ask_copy(false, cx);
        }
        if hit(Modifiers::COMMAND, Key::A) {
            self.sel = self.rows.iter().map(|r| r.trail.clone()).collect();
        }
        if hit(Modifiers::NONE, Key::Delete) {
            self.ask_delete([self.side_left, !self.side_left]);
        }
        let now = self.cursor.as_ref().and_then(|c| self.rows.iter().position(|r| &r.trail == c));
        let m = if ui.input(|i| i.modifiers.shift) { Modifiers::SHIFT } else { Modifiers::NONE };
        if ui.input(|i| i.key_pressed(Key::ArrowDown)) && !self.rows.is_empty() {
            self.pick(now.map_or(0, |n| (n + 1).min(self.rows.len() - 1)), m);
        }
        if ui.input(|i| i.key_pressed(Key::ArrowUp)) && !self.rows.is_empty() {
            self.pick(now.map_or(0, |n| n.saturating_sub(1)), m);
        }
        if let Some(t) = self.cursor.clone() {
            if hit(Modifiers::NONE, Key::Enter) {
                self.activate(&t, cx);
            }
            let dir = at(&self.nodes, &t).is_some_and(|n| n.dir);
            let open = self.open.contains(&rel(&self.nodes, &t));
            if dir && ((!open && hit(Modifiers::NONE, Key::ArrowRight)) || (open && hit(Modifiers::NONE, Key::ArrowLeft))) {
                self.flip(&t);
            }
            if hit(Modifiers::NONE, Key::F2) {
                self.begin_rename(t);
            }
        }
    }

    fn begin_rename(&mut self, t: Trail) {
        if let Some(n) = at(&self.nodes, &t) {
            self.dialog = Dialog::Rename { text: n.name().to_owned(), trail: t };
        }
    }

    fn leave_out(&mut self, t: &[usize]) {
        let Some(n) = at(&self.nodes, t) else { return };
        let mask = format!("{}{}", n.name(), if n.dir { "/" } else { "" });
        if !self.rules.exclude.trim().is_empty() {
            self.rules.exclude.push(';');
        }
        self.rules.exclude.push_str(&mask);
        self.rescan();
    }

    fn body(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let pal = cx.pal;
        let full_r = ui.available_rect_before_wrap();
        let map = Rect::from_min_max(full_r.min, pos2(full_r.left() + 18.0, full_r.bottom()));
        let head = Rect::from_min_max(pos2(map.right(), full_r.top()), pos2(full_r.right(), full_r.top() + 24.0));
        let area = Rect::from_min_max(pos2(map.right(), head.bottom()), full_r.max);
        let n = self.rows.len().max(1) as f32;
        let marks: Vec<_> = self
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                let x = at(&self.nodes, &r.trail)?;
                self.stands_out(i).then(|| (i as f32 / n, (i + 1) as f32 / n, state_colour(x.state, pal)))
            })
            .collect();
        let total = n * ROW_H;
        let span = total.max(self.view_h);
        if let Some(t) = overview(ui, pal, map, &marks, (self.top / span, (self.top + self.view_h) / span)) {
            self.scroll_to = Some((t * total - self.view_h / 2.0).max(0.0));
        }

        const MID: f32 = 34.0;
        const BAR: f32 = 14.0;
        let width = area.width() - BAR;
        let half = ((width - MID) / 2.0).floor();
        let (time_w, size_w) = if half > 420.0 {
            (142.0, 92.0)
        } else if half > 280.0 {
            (0.0, 84.0)
        } else {
            (0.0, 0.0)
        };
        let p = ui.painter_at(head);
        p.rect_filled(head, 0.0, pal.panel);
        p.hline(head.x_range(), head.bottom() - 0.5, Stroke::new(1.0, pal.line));
        for x0 in [head.left(), head.left() + half + MID] {
            let f = FontId::proportional(12.0);
            let y = head.center().y;
            p.text(pos2(x0 + 24.0, y), Align2::LEFT_CENTER, "Name", f.clone(), pal.dim);
            if size_w > 0.0 {
                p.text(pos2(x0 + half - time_w - 10.0, y), Align2::RIGHT_CENTER, "Size", f.clone(), pal.dim);
            }
            if time_w > 0.0 {
                p.text(pos2(x0 + half - time_w + 4.0, y), Align2::LEFT_CENTER, "Changed on", f, pal.dim);
            }
        }

        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
        child.painter().rect_filled(area, 0.0, pal.paper);
        let mut sc = egui::ScrollArea::vertical().auto_shrink(false).id_salt("tree");
        if let Some(y) = self.scroll_to.take() {
            sc = sc.vertical_scroll_offset(y);
        }
        let mut todo: Option<Todo> = None;
        let out = sc.show_viewport(&mut child, |ui, view| {
            ui.set_height(self.rows.len() as f32 * ROW_H);
            let o = ui.max_rect().min;
            let first = (view.top() / ROW_H).max(0.0) as usize;
            let last = ((view.bottom() / ROW_H).ceil() as usize).min(self.rows.len());
            for i in first..last {
                let row = &self.rows[i];
                let Some(n) = at(&self.nodes, &row.trail) else { continue };
                let y = o.y + i as f32 * ROW_H;
                let whole = Rect::from_min_size(pos2(o.x, y), vec2(width, ROW_H));
                let chosen = self.sel.contains(&row.trail);
                let resp = ui.interact(whole, ui.scope_id().with(("item", i)), Sense::click());
                let p = ui.painter_at(whole);
                if i % 2 == 1 {
                    p.rect_filled(whole, 0.0, pal.gap.gamma_multiply(0.6));
                }
                let col = state_colour(n.state, pal);
                let indent = 6.0 + row.depth as f32 * 16.0;
                for left in [true, false] {
                    let x0 = o.x + if left { 0.0 } else { half + MID };
                    let cell = Rect::from_min_size(pos2(x0, y), vec2(half, ROW_H));
                    if chosen {
                        p.rect_filled(cell, 0.0, pal.select.gamma_multiply(if self.side_left == left { 1.0 } else { 0.45 }));
                    } else if resp.hovered() {
                        p.rect_filled(cell, 0.0, pal.accent_soft.gamma_multiply(0.5));
                    }
                    let Some(meta) = (if left { n.left } else { n.right }) else { continue };
                    let x = x0 + indent;
                    let cy = cell.center().y;
                    if n.dir {
                        let c = pos2(x + 5.0, cy);
                        let tri = if self.open.contains(&rel(&self.nodes, &row.trail)) {
                            vec![c + vec2(-4.0, -2.0), c + vec2(4.0, -2.0), c + vec2(0.0, 3.5)]
                        } else {
                            vec![c + vec2(-2.0, -4.0), c + vec2(3.5, 0.0), c + vec2(-2.0, 4.0)]
                        };
                        p.add(egui::Shape::convex_polygon(tri, pal.dim, Stroke::NONE));
                    }
                    let icon = if n.dir { Icon::Folder } else { Icon::Text };
                    draw_icon(&p, Rect::from_center_size(pos2(x + 20.0, cy), vec2(14.0, 14.0)), icon, col, pal);
                    let name = (if left { &n.lname } else { &n.rname }).as_deref().unwrap_or("");
                    let names = Rect::from_min_max(pos2(x + 31.0, y), pos2(x0 + half - time_w - size_w, y + ROW_H));
                    ui.painter_at(names.intersect(ui.clip_rect())).text(
                        pos2(names.left(), cy),
                        Align2::LEFT_CENTER,
                        name,
                        FontId::proportional(13.5),
                        col,
                    );
                    let small = FontId::proportional(12.0);
                    let soft = if n.dir { pal.dim } else { col };
                    if size_w > 0.0 {
                        let s = if n.dir { dir_size(n, left) } else { meta.size };
                        p.text(pos2(x0 + half - time_w - 10.0, cy), Align2::RIGHT_CENTER, size_text(s), small.clone(), soft);
                    }
                    if time_w > 0.0 {
                        p.text(pos2(x0 + half - time_w + 4.0, cy), Align2::LEFT_CENTER, when(meta.time), small, soft);
                    }
                }
                let mid = pos2(o.x + half + MID / 2.0, whole.center().y);
                state_mark(&p, mid, n.state, n.checked, pal);
                let on_mark = ui.input(|k| k.pointer.hover_pos()).is_some_and(|q| (q.x - mid.x).abs() < MID / 2.0);
                let resp = if on_mark { resp.on_hover_text(state_words(n.state)) } else { resp };

                if resp.clicked() || resp.secondary_clicked() {
                    let q = resp.interact_pointer_pos().unwrap_or(mid);
                    let left = q.x < mid.x;
                    let t = row.trail.clone();
                    let x0 = indent + if left { o.x } else { o.x + half + MID };
                    let on_arrow = n.dir && q.x >= x0 - 3.0 && q.x < x0 + 13.0 && resp.clicked();
                    let m = ui.input(|i| i.modifiers);
                    let keep = resp.secondary_clicked() && chosen;
                    todo = Some(Box::new(move |v, _| {
                        v.side_left = left;
                        if on_arrow {
                            v.flip(&t);
                        } else if !keep {
                            v.pick(i, m);
                        }
                    }));
                }
                if resp.double_clicked() {
                    let t = row.trail.clone();
                    todo = Some(Box::new(move |v, cx| v.activate(&t, cx)));
                }
                let (trail, one, dir) = (row.trail.clone(), self.sel.len() <= 1, n.dir);
                let has = [n.left.is_some(), n.right.is_some()];
                resp.context_menu(|ui| {
                    ui.set_min_width(210.0);
                    let mut go = |ui: &mut Ui, on: bool, name: &str, f: Todo| {
                        if ui.add_enabled(on, egui::Button::new(name)).clicked() {
                            todo = Some(f);
                            ui.close();
                        }
                    };
                    let t = trail.clone();
                    go(ui, one, if dir { "Open or close" } else { "Compare" }, Box::new(move |v, cx| v.activate(&t, cx)));
                    if !dir {
                        for (k, name) in [(Kind::Text, "Compare as text"), (Kind::Hex, "Compare as bytes"), (Kind::Table, "Compare as a table")] {
                            let t = trail.clone();
                            let f: Todo = Box::new(move |v, cx| {
                                let side = |i: usize| if has[i] { full(&v.nodes, &v.roots[i], &t, i == 0) } else { PathBuf::new() };
                                cx.open.push((k, vec![side(0), side(1)]));
                            });
                            go(ui, one, name, f);
                        }
                    }
                    ui.separator();
                    go(ui, true, "Copy to right...", Box::new(|v, cx| v.ask_copy(true, cx)));
                    go(ui, true, "Copy to left...", Box::new(|v, cx| v.ask_copy(false, cx)));
                    go(ui, true, "Delete on the left...", Box::new(|v, _| v.ask_delete([true, false])));
                    go(ui, true, "Delete on the right...", Box::new(|v, _| v.ask_delete([false, true])));
                    go(ui, true, "Delete on both sides...", Box::new(|v, _| v.ask_delete([true, true])));
                    let t = trail.clone();
                    go(ui, one, "Rename...", Box::new(move |v, _| v.begin_rename(t)));
                    ui.separator();
                    go(ui, true, "Give the right the left's date", Box::new(|v, _| v.match_dates(true)));
                    go(ui, true, "Give the left the right's date", Box::new(|v, _| v.match_dates(false)));
                    go(ui, true, "Check contents", Box::new(|v, _| v.check_contents(v.rules.method)));
                    ui.separator();
                    let fresh = |left| -> Todo { Box::new(move |v, _| v.dialog = Dialog::NewFolder { text: String::new(), left }) };
                    go(ui, true, "New folder on the left...", fresh(true));
                    go(ui, true, "New folder on the right...", fresh(false));
                    let t = trail.clone();
                    go(ui, one, "Leave this name out", Box::new(move |v, _| v.leave_out(&t)));
                });
            }
        });
        self.top = out.state.clamped_offset().y;
        self.view_h = out.inner_rect.height();
        for x in [area.left() + half, area.left() + half + MID] {
            ui.painter().vline(x, full_r.y_range(), Stroke::new(1.0, pal.line));
        }
        if self.rows.is_empty() && self.job.is_none() {
            let msg = if self.nodes.is_empty() { "Both folders are empty" } else { "Nothing to show with this view" };
            ui.painter().text(area.center(), Align2::CENTER_CENTER, msg, FontId::proportional(16.0), pal.dim);
        }
        ui.allocate_rect(full_r, Sense::hover());
        if let Some(f) = todo.filter(|_| self.job.is_none()) {
            f(self, cx);
        }
    }

    fn rules_window(&mut self, ui: &mut Ui) {
        if !self.rules_open {
            return;
        }
        let mut open = true;
        let mut apply = false;
        egui::Window::new("Folder rules").open(&mut open).collapsible(false).resizable(false).default_width(400.0).show(ui.ctx(), |ui| {
            let r = &mut self.draft;
            ui.strong("Quick checks");
            ui.checkbox(&mut r.size, "Size");
            ui.checkbox(&mut r.time, "Date and time");
            ui.indent("time", |ui| {
                ui.add_enabled_ui(r.time, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Allow");
                        ui.add(egui::DragValue::new(&mut r.tolerance).range(0..=32767));
                        ui.label("seconds of difference");
                    });
                    ui.checkbox(&mut r.ignore_dst, "Ignore a one hour daylight-saving shift");
                    ui.checkbox(&mut r.ignore_zone, "Ignore time zone shifts of whole hours");
                });
            });
            ui.checkbox(&mut r.name_case, "Upper and lower case in names");
            ui.separator();
            ui.checkbox(&mut r.content, "Read the files and compare contents");
            ui.horizontal(|ui| {
                ui.radio_value(&mut r.method, Content::Binary, "Every byte");
                ui.radio_value(&mut r.method, Content::Crc, "Checksum");
                ui.radio_value(&mut r.method, Content::Rules, "Using text rules");
            });
            ui.add_enabled_ui(r.content, |ui| {
                ui.checkbox(&mut r.skip_if_quick_same, "Skip files the quick checks say match");
                ui.checkbox(&mut r.overrides_quick, "Contents decide over the quick checks");
            });
            if r.method == Content::Rules {
                ui.indent("text", |ui| {
                    ui.checkbox(&mut self.text.ignore_case, "Case doesn't matter");
                    ui.checkbox(&mut self.text.ignore_inner, "Amount of space doesn't matter");
                    ui.checkbox(&mut self.text.ignore_leading, "Spaces at the start of a line don't matter");
                });
            }
            ui.separator();
            ui.checkbox(&mut r.skip_protected, "Leave out protected system files");
            ui.add_space(6.0);
            apply = ui.button("Apply and compare again").clicked();
        });
        self.rules_open = open && !apply;
        if apply {
            let (include, exclude) = (self.rules.include.clone(), self.rules.exclude.clone());
            self.rules = Rules { include, exclude, ..self.draft.clone() };
            self.rescan();
        }
    }

    fn dialogs(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let pal = cx.pal;
        let mut dialog = std::mem::replace(&mut self.dialog, Dialog::None);
        let mut keep = true;
        let mut start: Option<Vec<Step>> = None;
        match &mut dialog {
            Dialog::None => return,
            Dialog::Confirm { title, steps } => {
                egui::Modal::new(egui::Id::unique("confirm")).show(ui.ctx(), |ui| {
                    ui.set_width(560.0);
                    ui.heading(title.as_str());
                    let over = steps.iter().filter(|s| matches!(&s.op, Op::Copy { to, .. } if to.exists())).count();
                    if over > 0 {
                        ui.colored_label(pal.conflict, format!("{} already there will be replaced.", plural(over, "file", "files")));
                    }
                    step_list(ui, pal, steps, false);
                    keep = buttons(ui, "Go ahead", &mut start, steps);
                });
            }
            Dialog::Sync { preset, steps } => {
                egui::Modal::new(egui::Id::unique("sync")).show(ui.ctx(), |ui| {
                    ui.set_width(680.0);
                    ui.heading("Sync folders");
                    let before = *preset;
                    ui.horizontal_wrapped(|ui| {
                        for p in Preset::ALL {
                            ui.selectable_value(preset, p, p.label());
                        }
                    });
                    ui.colored_label(pal.dim, preset.about());
                    if *preset != before {
                        *steps = folder::plan(&self.nodes, &self.roots[0], &self.roots[1], *preset);
                    }
                    if steps.is_empty() {
                        ui.add_space(20.0);
                        ui.label("Nothing to do: the folders are already in line.");
                        ui.add_space(20.0);
                    } else {
                        let on = |f: fn(&Op) -> bool| steps.iter().filter(|s| s.on && f(&s.op)).count();
                        let (c, d) = (on(|o| matches!(o, Op::Copy { .. })), on(|o| matches!(o, Op::Delete { .. })));
                        ui.label(format!("{} to copy, {d} to remove. Untick anything you want left alone.", plural(c, "file", "files")));
                        step_list(ui, pal, steps, true);
                    }
                    keep = buttons(ui, "Sync now", &mut start, steps);
                });
            }
            Dialog::Rename { trail, text } => {
                egui::Modal::new(egui::Id::unique("rename")).show(ui.ctx(), |ui| {
                    ui.set_width(380.0);
                    ui.heading("Rename");
                    ui.colored_label(pal.dim, "Changes the name on every side that has it.");
                    if let Some(name) = name_entry(ui, text, "Rename", &mut keep) {
                        let mut v = Vec::new();
                        for i in 0..2 {
                            let has = at(&self.nodes, trail).is_some_and(|n| if i == 0 { n.left.is_some() } else { n.right.is_some() });
                            let from = full(&self.nodes, &self.roots[i], trail, i == 0);
                            let to = from.with_file_name(&name);
                            if has && from != to {
                                v.push(Step { op: Op::Move { from, to }, rel: String::new(), to_right: i == 1, on: true });
                            }
                        }
                        start = Some(v);
                    }
                });
            }
            Dialog::NewFolder { text, left } => {
                egui::Modal::new(egui::Id::unique("newfolder")).show(ui.ctx(), |ui| {
                    ui.set_width(380.0);
                    ui.heading(if *left { "New folder on the left" } else { "New folder on the right" });
                    if let Some(name) = name_entry(ui, text, "Create", &mut keep) {
                        // Beside the current item, or inside it when it's a folder.
                        let t = self.cursor.clone().unwrap_or_default();
                        let dir = at(&self.nodes, &t).is_some_and(|n| n.dir);
                        let up = if dir { &t[..] } else { &t[..t.len().saturating_sub(1)] };
                        let path = full(&self.nodes, &self.roots[!*left as usize], up, *left).join(name);
                        start = Some(vec![Step { op: Op::MakeDir { path }, rel: String::new(), to_right: !*left, on: true }]);
                    }
                });
            }
            Dialog::Errors(list) => {
                egui::Modal::new(egui::Id::unique("errors")).show(ui.ctx(), |ui| {
                    ui.set_width(560.0);
                    ui.heading(format!("{} couldn't be done", plural(list.len(), "step", "steps")));
                    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                        for e in list.iter().take(200) {
                            ui.colored_label(pal.conflict, e);
                        }
                    });
                    keep = !ui.button("Close").clicked();
                });
            }
        }
        if let Some(s) = start {
            if !s.is_empty() {
                self.run(s);
            }
        } else if keep {
            self.dialog = dialog;
        }
    }
}

fn bad_name(t: &str) -> bool {
    let t = t.trim();
    t.is_empty() || t == "." || t == ".." || t.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
}

/// A name box with its two buttons. Gives the name once it's accepted.
fn name_entry(ui: &mut Ui, text: &mut String, go: &str, keep: &mut bool) -> Option<String> {
    ui.add(egui::TextEdit::singleline(text).hint_text("Name").desired_width(f32::INFINITY)).request_focus();
    let ok = !bad_name(text);
    let mut name = None;
    ui.horizontal(|ui| {
        let clicked = ui.add_enabled(ok, egui::Button::new(go)).clicked();
        if clicked || (ok && ui.input(|i| i.key_pressed(Key::Enter))) {
            name = Some(text.trim().to_owned());
        }
        if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
            *keep = false;
        }
    });
    name
}

fn each(nodes: &[Node], trail: &mut Trail, f: &mut impl FnMut(&Trail, &Node)) {
    for (i, n) in nodes.iter().enumerate() {
        trail.push(i);
        f(trail, n);
        each(&n.kids, trail, f);
        trail.pop();
    }
}

fn step_list(ui: &mut Ui, pal: &Pal, steps: &mut [Step], tick: bool) {
    egui::Frame::NONE.fill(pal.paper).stroke(Stroke::new(1.0, pal.line)).inner_margin(6.0).show(ui, |ui| {
        egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show_rows(ui, 20.0, steps.len(), |ui, range| {
            for s in &mut steps[range] {
                ui.horizontal(|ui| {
                    if tick {
                        ui.checkbox(&mut s.on, "");
                    }
                    let side = if s.to_right { "right" } else { "left" };
                    let way = if s.to_right { (Icon::ToRight, pal.left) } else { (Icon::ToLeft, pal.right) };
                    let (icon, what, col) = match &s.op {
                        Op::Copy { .. } => (way.0, format!("Copy to {side}"), way.1),
                        Op::Delete { .. } => (Icon::Trash, format!("Remove on {side}"), pal.conflict),
                        Op::DropDir { .. } => (Icon::Trash, format!("Clear empty folder on {side}"), pal.conflict),
                        Op::MakeDir { .. } => (Icon::Folder, format!("Make folder on {side}"), pal.dim),
                        Op::Move { .. } => (Icon::Text, "Rename".into(), pal.text),
                        Op::Touch { .. } => (Icon::Text, "Change date".into(), pal.text),
                    };
                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                    draw_icon(ui.painter(), r, icon, col, pal);
                    ui.colored_label(col, what);
                    ui.add(egui::Label::new(&s.rel).truncate());
                });
            }
        });
    });
}

/// The bottom row of a dialog. False when it should close.
fn buttons(ui: &mut Ui, go: &str, start: &mut Option<Vec<Step>>, steps: &[Step]) -> bool {
    ui.add_space(6.0);
    let mut keep = true;
    ui.horizontal(|ui| {
        if ui.add_enabled(steps.iter().any(|s| s.on), egui::Button::new(go)).clicked() {
            *start = Some(steps.to_vec());
            keep = false;
        }
        if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
            keep = false;
        }
    });
    keep
}

impl Drop for FolderView {
    fn drop(&mut self) {
        if let Some(j) = &self.job {
            j.progress.stop.store(true, Ordering::Relaxed);
        }
    }
}

impl View for FolderView {
    fn kind(&self) -> Kind {
        Kind::Folder
    }
    fn paths(&self) -> Vec<PathBuf> {
        self.roots.to_vec()
    }
    fn dropped(&mut self, paths: Vec<PathBuf>) {
        let start = if paths.len() == 1 && !self.boxes[0].is_empty() { 1 } else { 0 };
        for (k, p) in paths.into_iter().filter(|p| p.is_dir()).take(2).enumerate() {
            self.boxes[(start + k) % 2] = p.display().to_string();
            self.roots[(start + k) % 2] = p;
        }
        self.expand_first = true;
        self.rescan();
    }

    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let pal = cx.pal;
        self.poll(cx);
        self.toolbar(ui, cx);
        let w = (ui.available_width() - 18.0 - 6.0) / 2.0;
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            for i in 0..2 {
                let col = if i == 0 { pal.left } else { pal.right };
                if path_box(ui, pal, &mut self.boxes[i], if i == 0 { "Left folder" } else { "Right folder" }, true, w, col) {
                    self.roots[i] = PathBuf::from(self.boxes[i].trim().trim_matches('"'));
                    self.expand_first = true;
                    self.sel.clear();
                    self.rescan();
                }
            }
        });
        if let Some(e) = &self.error {
            ui.colored_label(pal.conflict, e);
        }
        self.keys(ui, cx);
        if self.roots.iter().any(|r| r.as_os_str().is_empty()) {
            empty(ui, pal, Icon::Folder, "Choose two folders to compare", "Type a path, browse, or drop folders onto this window.");
            return;
        }
        egui::Panel::bottom("folder-status").show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some(j) = &self.job {
                    ui.spinner();
                    let n = j.progress.seen.load(Ordering::Relaxed);
                    let of = if j.total > 0 { format!(" of {}", group(j.total as u64)) } else { String::new() };
                    ui.label(format!("{}: {}{of}", j.name, group(n as u64)));
                    if ui.button("Stop").clicked() {
                        j.progress.stop.store(true, Ordering::Relaxed);
                    }
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
                    return;
                }
                let mut count = std::collections::HashMap::new();
                each(&self.nodes, &mut Vec::new(), &mut |_, n| {
                    if !n.dir {
                        *count.entry(state_words(n.state)).or_insert(0usize) += 1;
                    }
                });
                for s in [
                    State::Same,
                    State::Minor,
                    State::LeftNewer,
                    State::RightNewer,
                    State::Different,
                    State::LeftOnly,
                    State::RightOnly,
                    State::Unreadable,
                ] {
                    if let Some(n) = count.get(state_words(s)) {
                        let col = if s == State::Same { pal.dim } else { state_colour(s, pal) };
                        ui.colored_label(col, format!("{}: {n}", state_words(s)));
                        ui.add_space(8.0);
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !self.sel.is_empty() {
                        ui.colored_label(pal.dim, format!("{} selected", self.sel.len()));
                    }
                });
            });
        });
        egui::CentralPanel::no_frame().show(ui, |ui| self.body(ui, cx));
        self.rules_window(ui);
        self.dialogs(ui, cx);
    }
}
