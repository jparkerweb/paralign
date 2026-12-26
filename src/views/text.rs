//! Two text files side by side.

use super::{Cx, View, empty, overview, pad, path_box, plural};
use crate::align::{Method, SKEW_MAX, align, char_diff, char_pairs, same_place};
use crate::doc::{Doc, Line};
use crate::store::Kind;
use crate::text_rules::TextRules;
use crate::theme::{Icon, Pal, act, draw_icon, sep, toggle};
use egui::text::{LayoutJob, TextFormat};
use egui::{Align2, Color32, FontId, Key, Modifiers, Rect, Sense, Stroke, Ui, pos2, vec2};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RowKind {
    Same,
    Minor,
    Diff,
    LeftOnly,
    RightOnly,
}

#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub l: Option<usize>,
    pub r: Option<usize>,
    pub kind: RowKind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Show {
    All,
    Diffs,
    Same,
    Context,
}

const CONTEXT_LINES: usize = 3;
const ROW_H: f32 = 21.0;
const FONT: f32 = 14.0;
/// The margin of each side: the arrow for a whole block, the line number, then the arrow for one line.
const BLOCK_W: f32 = 26.0;
const DIGITS_W: f32 = 40.0;
const LINE_W: f32 = 22.0;
const NUM_W: f32 = BLOCK_W + DIGITS_W + LINE_W;
/// The space between the two sides.
const MID: f32 = 8.0;
/// One line of the panel underneath, and the margin beside it.
const DETAIL_H: f32 = 23.0;
const DETAIL_W: f32 = 36.0;
const HINT_H: f32 = 17.0;
const UNDO_MAX: usize = 100;

struct Edit {
    left: bool,
    row: usize,
    text: String,
    fresh: bool,
}

pub struct TextView {
    boxes: [String; 2],
    docs: [Doc; 2],
    errors: [Option<String>; 2],
    pub rules: TextRules,
    ignore_minor: bool,
    show: Show,
    rows: Vec<Row>,
    /// Row ranges of consecutive differences.
    sections: Vec<(usize, usize)>,
    visible: Vec<usize>,
    sel: (usize, usize),
    side_left: bool,
    hoff: f32,
    scroll_to: Option<f32>,
    view_h: f32,
    top: f32,
    edit: Option<Edit>,
    undo: Vec<[Doc; 2]>,
    redo: Vec<[Doc; 2]>,
    /// What's selected in each line of the panel underneath, as where the drag began and ended. Equal ends are a
    /// marker between two characters.
    bits: [Option<(usize, usize)>; 2],
    bits_row: usize,
    /// The line of that panel the keyboard acts on.
    bits_on: Option<usize>,
    rules_open: bool,
    pattern_ok: bool,
    find: String,
}

pub fn build_rows(docs: &[Doc; 2], rules: &TextRules) -> Vec<Row> {
    let keys = |d: &Doc| d.lines.iter().map(|l| rules.key(l)).collect::<Vec<_>>();
    let lens = |d: &Doc| d.lines.iter().map(|l| l.text.len()).collect::<Vec<_>>();
    let (lk, rk) = (keys(&docs[0]), keys(&docs[1]));
    let (ll, rl) = (lens(&docs[0]), lens(&docs[1]));
    let one_sided = |k: &str, kind| if !rules.one_sided_matter && k.trim().is_empty() { RowKind::Minor } else { kind };
    align(&lk, &rk, Some((&ll, &rl)), &rules.align)
        .into_iter()
        .map(|(l, r)| Row {
            l,
            r,
            kind: match (l, r) {
                (Some(a), Some(b)) if docs[0].lines[a].text == docs[1].lines[b].text && lk[a] == rk[b] => RowKind::Same,
                (Some(a), Some(b)) if lk[a] == rk[b] => RowKind::Minor,
                (Some(_), Some(_)) => RowKind::Diff,
                (Some(a), None) => one_sided(&lk[a], RowKind::LeftOnly),
                (None, Some(b)) => one_sided(&rk[b], RowKind::RightOnly),
                (None, None) => RowKind::Same,
            },
        })
        .collect()
}

/// Puts one side's lines into the other for the chosen rows.
pub fn carry(rows: &[Row], from: &[Line], to: &[Line], from_left: bool, pick: impl Fn(usize) -> bool) -> Vec<Line> {
    let mut out = Vec::with_capacity(to.len());
    for (i, r) in rows.iter().enumerate() {
        let (src, dst) = if from_left { (r.l, r.r) } else { (r.r, r.l) };
        let line = if pick(i) { src.map(|k| &from[k]) } else { dst.map(|k| &to[k]) };
        out.extend(line.cloned());
    }
    out
}

fn show_tabs(s: &str) -> String {
    s.chars().map(|c| if c.is_control() && c != '\t' { '\u{b7}' } else { c }).collect::<String>().replace('\t', "    ")
}

/// A place in a line, counted the way it's drawn, where a tab takes four spaces.
fn to_drawn(text: &str, i: usize) -> usize {
    text.chars().take(i).map(|c| if c == '\t' { 4 } else { 1 }).sum()
}

fn from_drawn(text: &str, drawn: usize) -> usize {
    let mut x = 0;
    for (i, c) in text.chars().enumerate() {
        let w: usize = if c == '\t' { 4 } else { 1 };
        if drawn < x + w.div_ceil(2) {
            return i;
        }
        x += w;
    }
    text.chars().count()
}

fn span((a, b): (usize, usize)) -> (usize, usize) {
    (a.min(b), a.max(b))
}

/// Text short enough to quote in a hint.
fn quoted(text: &str) -> String {
    let n = text.chars().count();
    if n > 40 { format!("\"{}...\"", slice(text, (0, 37))) } else { format!("\"{text}\"") }
}

fn slice(text: &str, (a, b): (usize, usize)) -> String {
    text.chars().skip(a).take(b - a).collect()
}

/// What a double-click picks: the whole marked difference, or else the word.
fn piece_at(text: &str, marks: Option<&[bool]>, i: usize) -> (usize, usize) {
    let t: Vec<char> = text.chars().collect();
    if t.is_empty() {
        return (0, 0);
    }
    let i = i.min(t.len() - 1);
    let marked = |k: usize| marks.is_some_and(|m| m.get(k).copied().unwrap_or(false));
    let part = |k: usize| t[k].is_alphanumeric() || t[k] == '_';
    let same = |k: usize| if marked(i) { marked(k) } else { !marked(k) && part(i) && part(k) };
    let a = (0..i).rev().take_while(|&k| same(k)).last().unwrap_or(i);
    let b = (i + 1..t.len()).take_while(|&k| same(k)).last().unwrap_or(i);
    (a, b + 1)
}

/// Lays out a line with its changed characters picked out.
pub fn styled(text: &str, marks: Option<&[bool]>, col: Color32, hot: Color32, hot_bg: Color32, size: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    let fmt = |on: bool| TextFormat {
        font_id: FontId::monospace(size),
        color: if on { hot } else { col },
        background: if on { hot_bg } else { Color32::TRANSPARENT },
        ..Default::default()
    };
    // Very long lines are cut on screen only; the file keeps all of it.
    let cap = 5000;
    let mut run = String::new();
    let mut on = false;
    for (i, ch) in text.chars().take(cap).enumerate() {
        let m = marks.is_some_and(|m| m.get(i).copied().unwrap_or(false));
        if m != on && !run.is_empty() {
            job.append(&show_tabs(&run), 0.0, fmt(on));
            run.clear();
        }
        on = m;
        run.push(ch);
    }
    job.append(&show_tabs(&run), 0.0, fmt(on));
    job
}

/// A small button in the margin that copies towards the way it points.
fn arrow(ui: &Ui, pal: &Pal, r: Rect, id: egui::Id, to_right: bool, solid: bool, tip: &str) -> bool {
    arrow_button(ui, pal, r, id, if to_right { Icon::ToRight } else { Icon::ToLeft }, to_right, solid, tip)
}

#[allow(clippy::too_many_arguments)]
fn arrow_button(ui: &Ui, pal: &Pal, r: Rect, id: egui::Id, icon: Icon, from_left: bool, solid: bool, tip: &str) -> bool {
    // It takes drags too, so a shaky click doesn't start a new selection underneath.
    let resp = ui.interact(r, id, Sense::click_and_drag());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    let col = if from_left { pal.left } else { pal.right };
    let (fill, ink) = if resp.hovered() || solid { (col, pal.paper) } else { (pal.paper, col) };
    let grown = if solid && resp.hovered() { r.expand(1.5) } else { r };
    ui.painter().rect(grown, 4.0, fill, Stroke::new(1.0, col), egui::StrokeKind::Inside);
    draw_icon(ui.painter(), Rect::from_center_size(r.center(), vec2(12.0, 12.0)), icon, ink, pal);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip).clicked()
}

/// Slanted lines where a side has nothing, so a gap can't be mistaken for a blank line.
fn hatch(p: &egui::Painter, r: Rect, col: Color32) {
    const STEP: f32 = 8.0;
    let mut k = ((r.left() + r.top()) / STEP).floor() * STEP;
    while k < r.right() + r.bottom() {
        p.line_segment([pos2(k - r.top(), r.top()), pos2(k - r.bottom(), r.bottom())], Stroke::new(1.0, col));
        k += STEP;
    }
}

impl TextView {
    pub fn new(paths: Vec<PathBuf>) -> Self {
        let p = pad(paths, 2);
        let mut v = Self {
            boxes: [p[0].display().to_string(), p[1].display().to_string()],
            docs: Default::default(),
            errors: [None, None],
            rules: TextRules::default(),
            ignore_minor: false,
            show: Show::All,
            rows: Vec::new(),
            sections: Vec::new(),
            visible: Vec::new(),
            sel: (0, 0),
            side_left: true,
            hoff: 0.0,
            scroll_to: None,
            view_h: 400.0,
            top: 0.0,
            edit: None,
            undo: Vec::new(),
            redo: Vec::new(),
            bits: [None; 2],
            bits_row: 0,
            bits_on: None,
            rules_open: false,
            pattern_ok: true,
            find: String::new(),
        };
        v.load(0);
        v.load(1);
        v.rebuild();
        if let Some(s) = v.sections.first().copied() {
            v.sel = (s.0, s.0);
        }
        v
    }

    fn load(&mut self, i: usize) {
        self.errors[i] = None;
        let p = PathBuf::from(self.boxes[i].trim().trim_matches('"'));
        self.docs[i] = Doc { path: p.clone(), ..Default::default() };
        if p.as_os_str().is_empty() {
            return;
        }
        match Doc::load(&p) {
            Ok(d) => self.docs[i] = d,
            Err(e) => self.errors[i] = Some(format!("Couldn't open {}: {e}", p.display())),
        }
        self.undo.clear();
        self.redo.clear();
    }

    fn matters(&self, r: &Row) -> bool {
        match r.kind {
            RowKind::Same => false,
            RowKind::Minor => !self.ignore_minor,
            _ => true,
        }
    }

    fn rebuild(&mut self) {
        self.rows = build_rows(&self.docs, &self.rules);
        self.clear_bits();
        self.refilter();
    }

    fn refilter(&mut self) {
        self.sections.clear();
        let mut start = None;
        for i in 0..=self.rows.len() {
            let on = i < self.rows.len() && self.matters(&self.rows[i]);
            match (on, start) {
                (true, None) => start = Some(i),
                (false, Some(s)) => {
                    self.sections.push((s, i - 1));
                    start = None;
                }
                _ => {}
            }
        }
        let n = self.rows.len();
        self.visible = match self.show {
            Show::All => (0..n).collect(),
            Show::Diffs => (0..n).filter(|&i| self.matters(&self.rows[i])).collect(),
            Show::Same => (0..n).filter(|&i| !self.matters(&self.rows[i])).collect(),
            Show::Context => {
                let mut keep = vec![false; n];
                for &(a, b) in &self.sections {
                    keep[a.saturating_sub(CONTEXT_LINES)..=(b + CONTEXT_LINES).min(n - 1)].fill(true);
                }
                (0..n).filter(|&i| keep[i]).collect()
            }
        };
        let last = n.saturating_sub(1);
        self.sel = (self.sel.0.min(last), self.sel.1.min(last));
    }

    fn remember(&mut self) {
        self.undo.push(self.docs.clone());
        if self.undo.len() > UNDO_MAX {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn step_back(&mut self, back: bool) {
        let from = if back { &mut self.undo } else { &mut self.redo };
        let Some(d) = from.pop() else { return };
        let now = std::mem::replace(&mut self.docs, d);
        for (i, n) in now.iter().enumerate() {
            // The disk may no longer match this older state, so count it as unsaved.
            self.docs[i].dirty |= self.docs[i].lines != n.lines;
        }
        if back { self.redo.push(now) } else { self.undo.push(now) }
        self.edit = None;
        self.rebuild();
    }

    fn selected(&self) -> (usize, usize) {
        (self.sel.0.min(self.sel.1), self.sel.0.max(self.sel.1))
    }

    /// The selected rows, or the whole difference the cursor is in.
    fn target(&self) -> Option<(usize, usize)> {
        let (a, b) = self.selected();
        if a != b {
            return Some((a, b));
        }
        self.section_at(a)
    }

    fn section_at(&self, row: usize) -> Option<(usize, usize)> {
        let k = self.sections.partition_point(|s| s.1 < row);
        self.sections.get(k).filter(|s| s.0 <= row).copied()
    }

    /// The rows of a range that the current view shows.
    fn shown(&self, a: usize, b: usize) -> &[usize] {
        &self.visible[self.visible.partition_point(|&v| v < a)..self.visible.partition_point(|&v| v <= b)]
    }

    /// What copying these rows would do, in words.
    fn outcome(&self, (a, b): (usize, usize), to_right: bool) -> String {
        let l = self.shown(a, b).iter().filter(|&&i| self.rows[i].l.is_some()).count();
        let r = self.shown(a, b).iter().filter(|&&i| self.rows[i].r.is_some()).count();
        let (from, to, side) = if to_right { (l, r, "right") } else { (r, l, "left") };
        match (from, to) {
            (0, n) => format!("Remove {} from the {side}", plural(n, "line", "lines")),
            (n, 0) => format!("Add {} to the {side}", plural(n, "line", "lines")),
            _ if a == b => format!("Copy this line to the {side}"),
            _ if self.section_at(a) == Some((a, b)) => format!("Copy this block to the {side}"),
            _ => format!("Copy the selected lines to the {side}"),
        }
    }

    fn copy(&mut self, from_left: bool, range: Option<(usize, usize)>, cx: &mut Cx) {
        let Some((a, b)) = range else {
            cx.say("Click a difference first, then copy it across.");
            return;
        };
        self.copy_rows(from_left, (a, b), cx);
        // Move on to the next difference, ready for another copy.
        if let Some(s) = self.sections.iter().find(|s| s.0 >= a).or(self.sections.last()).copied() {
            self.go_row(s.0);
        }
    }

    fn copy_rows(&mut self, from_left: bool, (a, b): (usize, usize), cx: &mut Cx) {
        let (f, t) = if from_left { (0, 1) } else { (1, 0) };
        if self.docs[t].path.as_os_str().is_empty() {
            cx.say("Choose a file on both sides first.");
            return;
        }
        // Lines a filter is hiding are left alone: nobody can see they'd change.
        let picked = self.shown(a, b).to_vec();
        if picked.iter().all(|&i| self.rows[i].kind == RowKind::Same) {
            cx.say("Those lines are already the same on both sides.");
            return;
        }
        self.remember();
        let lines = carry(&self.rows, &self.docs[f].lines, &self.docs[t].lines, from_left, |i| picked.binary_search(&i).is_ok());
        self.docs[t].lines = lines;
        self.docs[t].fix_endings();
        self.docs[t].dirty = true;
        self.edit = None;
        self.rebuild();
    }

    fn go_row(&mut self, row: usize) {
        self.sel = (row, row);
        let at = self.visible.partition_point(|&v| v < row) as f32 * ROW_H;
        if at < self.top + ROW_H || at > self.top + self.view_h - 3.0 * ROW_H {
            self.scroll_to = Some((at - self.view_h * 0.35).max(0.0));
        }
    }

    fn jump(&mut self, next: bool, cx: &mut Cx) {
        let (a, b) = self.selected();
        let s = if next {
            self.sections.iter().find(|s| s.0 > b)
        } else {
            self.sections.iter().rev().find(|s| s.1 < a)
        };
        match s.copied() {
            Some(s) => self.go_row(s.0),
            None => cx.say(if next { "No more differences below." } else { "No more differences above." }),
        }
    }

    fn find_next(&mut self, cx: &mut Cx) {
        let want = self.find.to_lowercase();
        if want.is_empty() {
            return;
        }
        let n = self.rows.len();
        let has = |d: &Doc, k: Option<usize>| k.is_some_and(|k| d.lines[k].text.to_lowercase().contains(&want));
        let hit = (1..=n).map(|k| (self.sel.1 + k) % n).find(|&i| {
            (has(&self.docs[0], self.rows[i].l) || has(&self.docs[1], self.rows[i].r)) && self.visible.binary_search(&i).is_ok()
        });
        match hit {
            Some(i) => self.go_row(i),
            None => cx.say(format!("\"{}\" wasn't found.", self.find)),
        }
    }

    fn begin_edit(&mut self, left: bool, row: usize) {
        let i = !left as usize;
        if self.docs[i].path.as_os_str().is_empty() || self.errors[i].is_some() || row >= self.rows.len() {
            return;
        }
        let k = if left { self.rows[row].l } else { self.rows[row].r };
        let text = k.map(|k| self.docs[i].lines[k].text.clone()).unwrap_or_default();
        self.edit = Some(Edit { left, row, text, fresh: true });
    }

    fn end_edit(&mut self) {
        let Some(e) = self.edit.take() else { return };
        let i = !e.left as usize;
        let of = |r: &Row| if e.left { r.l } else { r.r };
        let k = of(&self.rows[e.row]);
        if k.is_some_and(|k| self.docs[i].lines[k].text == e.text) || (k.is_none() && e.text.is_empty()) {
            return;
        }
        self.remember();
        match k {
            Some(k) => self.docs[i].lines[k].text = e.text,
            None => {
                let at = self.rows[..e.row].iter().rev().find_map(of).map_or(0, |k| k + 1);
                let eol = self.docs[i].usual_eol();
                self.docs[i].lines.insert(at, Line { text: e.text, eol });
                self.docs[i].fix_endings();
            }
        }
        self.docs[i].dirty = true;
        self.rebuild();
    }

    fn delete_lines(&mut self, left: bool) {
        let (a, b) = self.selected();
        let i = !left as usize;
        let gone: Vec<usize> = self.rows[a..=b].iter().filter_map(|r| if left { r.l } else { r.r }).collect();
        if gone.is_empty() {
            return;
        }
        self.remember();
        self.docs[i].lines.drain(gone[0]..=gone[gone.len() - 1]);
        self.docs[i].dirty = true;
        self.rebuild();
    }

    fn selected_text(&self) -> String {
        if self.rows.is_empty() {
            return String::new();
        }
        let (a, b) = self.selected();
        let i = !self.side_left as usize;
        let lines: Vec<&str> = self.rows[a..=b]
            .iter()
            .filter_map(|r| if self.side_left { r.l } else { r.r })
            .map(|k| self.docs[i].lines[k].text.as_str())
            .collect();
        lines.join("\n")
    }

    fn report(&self) -> String {
        let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let mut h = String::from(
            "<!doctype html><meta charset=utf-8><title>Comparison report</title><style>body{font:14px sans-serif;margin:24px}\
             table{border-collapse:collapse;width:100%;table-layout:fixed}td{font:13px monospace;white-space:pre-wrap;\
             overflow-wrap:anywhere;padding:1px 6px;vertical-align:top}.n{width:48px;color:#777;text-align:right}\
             .d{background:#f6e9fa}.l{background:#d6f0ee}.r{background:#fdeccf}.m{background:#e7eef8}</style>",
        );
        h += &format!(
            "<h2>Comparison report</h2><p>Left: {}<br>Right: {}<br>{}</p><table>",
            esc(&self.boxes[0]),
            esc(&self.boxes[1]),
            plural(self.sections.len(), "difference", "differences")
        );
        for &i in &self.visible {
            let r = &self.rows[i];
            let class = match r.kind {
                RowKind::Same => "",
                RowKind::Minor => "m",
                RowKind::Diff => "d",
                RowKind::LeftOnly => "l",
                RowKind::RightOnly => "r",
            };
            h += &format!("<tr class=\"{class}\">");
            for (d, k) in [(&self.docs[0], r.l), (&self.docs[1], r.r)] {
                match k {
                    Some(k) => h += &format!("<td class=n>{}<td>{}", k + 1, esc(&d.lines[k].text)),
                    None => h += "<td class=n><td>",
                }
            }
            h += "</tr>\n";
        }
        h + "</table>"
    }

    fn toolbar(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let pal = cx.pal;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (s, icon, name, tip) in [
                (Show::All, Icon::All, "All", "Show every line"),
                (Show::Diffs, Icon::NotEqual, "Changed", "Show only lines that differ"),
                (Show::Same, Icon::Equal, "Matching", "Show only lines that match"),
                (Show::Context, Icon::Context, "Nearby", "Show differences with a few lines around them"),
            ] {
                if toggle(ui, pal, icon, name, tip, self.show == s) {
                    self.show = s;
                    self.end_edit();
                    self.refilter();
                    let row = self.sel.0;
                    self.go_row(row);
                }
            }
            if toggle(ui, pal, Icon::Minor, "Skip minor", "Treat unimportant differences as matching", self.ignore_minor) {
                self.ignore_minor = !self.ignore_minor;
                self.refilter();
            }
            sep(ui, pal);
            if act(ui, pal, Icon::Up, "Previous", "Previous difference (Shift+F7)", true) {
                self.jump(false, cx);
            }
            if act(ui, pal, Icon::Down, "Next", "Next difference (F7)", true) {
                self.jump(true, cx);
            }
            sep(ui, pal);
            let t = self.target();
            if act(ui, pal, Icon::ToRight, "To right", "Copy this difference to the right (Ctrl+Right)", t.is_some()) {
                self.copy(true, t, cx);
            }
            if act(ui, pal, Icon::ToLeft, "To left", "Copy this difference to the left (Ctrl+Left)", t.is_some()) {
                self.copy(false, t, cx);
            }
            sep(ui, pal);
            if act(ui, pal, Icon::Undo, "Undo", "Undo (Ctrl+Z)", !self.undo.is_empty()) {
                self.step_back(true);
            }
            if act(ui, pal, Icon::Redo, "Redo", "Redo (Ctrl+Y)", !self.redo.is_empty()) {
                self.step_back(false);
            }
            if act(ui, pal, Icon::Save, "Save", "Save changed files (Ctrl+S)", self.dirty()) {
                match self.save() {
                    Ok(()) => cx.say("Saved."),
                    Err(e) => cx.say(e),
                }
            }
            sep(ui, pal);
            if act(ui, pal, Icon::Refresh, "Reload", "Read both files again", !self.dirty()) {
                self.load(0);
                self.load(1);
                self.rebuild();
            }
            if act(ui, pal, Icon::Swap, "Swap", "Swap the two sides", true) {
                self.end_edit();
                self.docs.swap(0, 1);
                self.boxes.swap(0, 1);
                self.errors.swap(0, 1);
                self.undo.clear();
                self.redo.clear();
                self.rebuild();
            }
            if toggle(ui, pal, Icon::Rules, "Rules", "Choose what counts as a difference", self.rules_open) {
                self.rules_open = !self.rules_open;
            }
            if act(ui, pal, Icon::Report, "Report", "Save this comparison as a web page", !self.rows.is_empty()) {
                if let Some(p) = rfd::FileDialog::new().set_file_name("comparison.html").save_file() {
                    match std::fs::write(&p, self.report()) {
                        Ok(()) => cx.say(format!("Report saved to {}", p.display())),
                        Err(e) => cx.say(format!("Couldn't save the report: {e}")),
                    }
                }
            }
            sep(ui, pal);
            let e = ui.add(egui::TextEdit::singleline(&mut self.find).hint_text("Find").desired_width(120.0));
            if e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                self.find_next(cx);
                e.request_focus();
            }
        });
    }

    fn rules_window(&mut self, ui: &mut Ui, pal: &Pal) {
        if !self.rules_open {
            return;
        }
        let mut open = true;
        let mut changed = false;
        egui::Window::new("Text rules").open(&mut open).collapsible(false).resizable(false).default_width(380.0).show(ui.ctx(), |ui| {
            let r = &mut self.rules;
            ui.strong("Unimportant differences");
            changed |= ui.checkbox(&mut r.ignore_case, "Upper and lower case").changed();
            changed |= ui.checkbox(&mut r.ignore_leading, "Spaces at the start of a line").changed();
            changed |= ui.checkbox(&mut r.ignore_inner, "Amount of space between words").changed();
            changed |= ui.checkbox(&mut r.ignore_trailing, "Spaces at the end of a line").changed();
            let mut blank = !r.one_sided_matter;
            if ui.checkbox(&mut blank, "Extra blank lines").changed() {
                r.one_sided_matter = !blank;
                changed = true;
            }
            ui.horizontal(|ui| {
                ui.label("Text matching");
                if ui.add(egui::TextEdit::singleline(&mut r.pattern).hint_text("pattern, such as //.*").desired_width(220.0)).changed() {
                    self.pattern_ok = r.compile();
                    changed = true;
                }
            });
            if !self.pattern_ok {
                ui.colored_label(pal.conflict, "That pattern isn't complete yet.");
            }
            changed |= ui.checkbox(&mut r.compare_endings, "Line endings count as a difference").changed();
            ui.separator();
            ui.strong("Lining up");
            egui::ComboBox::from_id_salt("method").selected_text(r.align.method.label()).width(220.0).show_ui(ui, |ui| {
                for m in Method::ALL {
                    changed |= ui.selectable_value(&mut r.align.method, m, m.label()).changed();
                }
            });
            changed |= ui.checkbox(&mut r.align.closeness, "Pair up lines that look alike").changed();
            changed |= ui.checkbox(&mut r.align.never_align_diffs, "Never put different lines side by side").changed();
            ui.horizontal(|ui| {
                ui.label("Look up to");
                changed |= ui.add(egui::DragValue::new(&mut r.align.skew).range(1..=SKEW_MAX).speed(20)).changed();
                ui.label("lines away for a match");
            });
        });
        self.rules_open = open;
        if changed {
            self.edit = None;
            self.rebuild();
        }
    }

    fn keys(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let hit = |m: Modifiers, k: Key| ui.input_mut(|i| i.consume_key(m, k));
        let ctrl = Modifiers::COMMAND;
        if hit(Modifiers::SHIFT, Key::F7) {
            self.jump(false, cx);
        }
        if hit(Modifiers::NONE, Key::F7) {
            self.jump(true, cx);
        }
        if hit(ctrl, Key::ArrowRight) {
            let t = self.target();
            self.copy(true, t, cx);
        }
        if hit(ctrl, Key::ArrowLeft) {
            let t = self.target();
            self.copy(false, t, cx);
        }
        if hit(ctrl, Key::Z) {
            self.step_back(true);
        }
        if hit(ctrl, Key::Y) {
            self.step_back(false);
        }
        if hit(ctrl, Key::A) && !self.rows.is_empty() {
            self.sel = (0, self.rows.len() - 1);
        }
        if ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy))) {
            let t = self.bit_text().unwrap_or_else(|| self.selected_text());
            ui.ctx().copy_text(t);
        }
        if self.panel_keys(ui) {
            return;
        }
        let (up, down) = (ui.input(|i| i.key_pressed(Key::ArrowUp)), ui.input(|i| i.key_pressed(Key::ArrowDown)));
        if (up || down) && !self.visible.is_empty() {
            let at = self.visible.partition_point(|&v| v < self.sel.1);
            let to = if up { at.saturating_sub(1) } else { (at + 1).min(self.visible.len() - 1) };
            let (row, from) = (self.visible[to], self.sel.0);
            self.go_row(row);
            if ui.input(|i| i.modifiers.shift) {
                self.sel.0 = from;
            }
        }
        if hit(Modifiers::NONE, Key::F2) || hit(Modifiers::NONE, Key::Enter) {
            self.begin_edit(self.side_left, self.sel.1);
        }
        if hit(Modifiers::NONE, Key::Delete) && !self.rows.is_empty() {
            self.delete_lines(self.side_left);
        }
    }

    fn colours(&self, r: &Row, pal: &Pal) -> (Color32, Color32) {
        match r.kind {
            RowKind::Same => (pal.text, pal.paper),
            RowKind::Minor if self.ignore_minor => (pal.text, pal.paper),
            RowKind::Minor => (pal.minor, pal.minor_bg),
            RowKind::Diff => (pal.diff, pal.diff_bg),
            RowKind::LeftOnly => (pal.left, pal.left_bg),
            RowKind::RightOnly => (pal.right, pal.right_bg),
        }
    }

    fn body(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let pal = cx.pal;
        let full = ui.available_rect_before_wrap();
        let map = Rect::from_min_max(full.min, pos2(full.left() + 18.0, full.bottom()));
        let area = Rect::from_min_max(pos2(map.right(), full.top()), full.max);
        let n = self.visible.len().max(1) as f32;
        let mut marks: Vec<(f32, f32, Color32)> = Vec::new();
        for (v, &i) in self.visible.iter().enumerate() {
            let r = &self.rows[i];
            if self.matters(r) {
                let c = self.colours(r, pal).0;
                match marks.last_mut() {
                    Some(m) if m.2 == c && (m.1 * n - v as f32).abs() < 0.5 => m.1 = (v + 1) as f32 / n,
                    _ => marks.push((v as f32 / n, (v + 1) as f32 / n, c)),
                }
            }
        }
        let total = n * ROW_H;
        let window = (self.top / total.max(self.view_h), (self.top + self.view_h) / total.max(self.view_h));
        if let Some(t) = overview(ui, pal, map, &marks, window) {
            self.scroll_to = Some((t * total - self.view_h / 2.0).max(0.0));
        }

        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
        let mut sc = egui::ScrollArea::vertical().auto_shrink(false).id_salt("lines");
        if let Some(y) = self.scroll_to.take() {
            sc = sc.vertical_scroll_offset(y);
        }
        let side_scroll = ui.input(|i| {
            if area.contains(i.pointer.hover_pos().unwrap_or_default()) { i.smooth_scroll_delta().x } else { 0.0 }
        });
        self.hoff = (self.hoff - side_scroll).max(0.0);
        let mut carry_out: Option<(bool, (usize, usize))> = None;
        let out = sc.show_viewport(&mut child, |ui, view| {
            ui.set_height(total);
            let left0 = ui.max_rect().left();
            let top0 = ui.max_rect().top();
            let half = ((ui.max_rect().width() - MID) / 2.0).floor();
            let pane = |left: bool| left0 + if left { 0.0 } else { half + MID };
            let clip = ui.clip_rect();
            let pointed = ui.input(|i| i.pointer.hover_pos()).filter(|_| ui.rect_contains_pointer(clip)).map(|q| ((q.y - top0) / ROW_H).max(0.0) as usize);
            let both = self.docs.iter().all(|d| !d.path.as_os_str().is_empty());
            let first = (view.top() / ROW_H).floor().max(0.0) as usize;
            let last = ((view.bottom() / ROW_H).ceil() as usize).min(self.visible.len());
            let (sa, sb) = self.selected();
            let mut widest = 0.0f32;
            let mut done_edit = None;
            for v in first..last {
                let i = self.visible[v];
                let row = self.rows[i];
                let y = top0 + v as f32 * ROW_H;
                let (col, bg) = self.colours(&row, pal);
                let line = |d: &Doc, k: Option<usize>| k.map(|k| d.lines[k].text.clone());
                let texts = [line(&self.docs[0], row.l), line(&self.docs[1], row.r)];
                let marks = match (&texts[0], &texts[1], row.kind) {
                    (Some(a), Some(b), RowKind::Diff | RowKind::Minor) => Some(char_diff(a, b, self.rules.ignore_case)),
                    _ => None,
                };
                for left in [true, false] {
                    let s = !left as usize;
                    let x = pane(left);
                    let rect = Rect::from_min_size(pos2(x, y), vec2(half, ROW_H));
                    let nums = Rect::from_min_size(rect.min, vec2(NUM_W, ROW_H));
                    let words = Rect::from_min_max(pos2(nums.right(), y), rect.max);
                    let p = ui.painter_at(rect);
                    let chosen = sa <= i && i <= sb;
                    p.rect_filled(rect, 0.0, if texts[s].is_some() { bg } else { pal.gap });
                    if texts[s].is_none() {
                        hatch(&ui.painter_at(words), words, pal.line);
                    } else if bg == pal.paper {
                        p.rect_filled(nums, 0.0, pal.panel);
                    }
                    if chosen {
                        // Light enough that the colour of the difference still shows.
                        let a = if sa != sb { 0.6 } else { 0.4 } * if self.side_left == left { 1.0 } else { 0.5 };
                        p.rect_filled(rect, 0.0, pal.select.gamma_multiply(a));
                    }
                    let editing = self.edit.as_ref().is_some_and(|e| e.left == left && e.row == i);
                    let resp = ui.interact(rect, ui.scope_id().with(("row", v, left)), Sense::click_and_drag());
                    if let Some(k) = if left { row.l } else { row.r } {
                        let tint = if bg == pal.paper { pal.dim } else { col };
                        p.text(pos2(nums.right() - LINE_W - 4.0, y + ROW_H / 2.0), Align2::RIGHT_CENTER, k + 1, FontId::monospace(11.5), tint);
                    }
                    if editing {
                        let e = self.edit.as_mut().unwrap();
                        let te = ui.put(words, egui::TextEdit::singleline(&mut e.text).font(FontId::monospace(FONT)).margin(egui::Margin::symmetric(2, 0)));
                        if e.fresh {
                            te.request_focus();
                            e.fresh = false;
                        } else if te.lost_focus() {
                            done_edit = Some(!ui.input(|i| i.key_pressed(Key::Escape)));
                        }
                    } else if let Some(t) = &texts[s] {
                        let m = marks.as_ref().map(|m| if left { &m.0[..] } else { &m.1[..] });
                        let (hot, hot_bg) = if row.kind == RowKind::Minor { (pal.text, pal.minor.gamma_multiply(0.25)) } else { (pal.text, pal.diff_strong) };
                        // Plain dark text throughout: the background says what kind of line it is.
                        let base = pal.text;
                        let g = ui.painter().layout_job(styled(t, m, base, hot, hot_bg, FONT));
                        widest = widest.max(g.size().x + 20.0);
                        let at = pos2(words.left() + 2.0 - self.hoff, y + (ROW_H - g.size().y) / 2.0);
                        ui.painter_at(words).galley(at, g, base);
                    }
                    if resp.clicked() || resp.secondary_clicked() || resp.drag_started() {
                        self.bits_on = None;
                        ui.ctx().memory_mut(|m| if let Some(f) = m.focused() { m.surrender_focus(f) });
                        self.side_left = left;
                        let inside = sa <= i && i <= sb && sa != sb;
                        if ui.input(|i| i.modifiers.shift) {
                            self.sel.1 = i;
                        } else if !(resp.secondary_clicked() && inside) {
                            self.sel = (i, i);
                        }
                    }
                    if resp.dragged() {
                        if let Some(q) = ui.input(|i| i.pointer.interact_pos()) {
                            let v = (((q.y - top0) / ROW_H).max(0.0) as usize).min(self.visible.len() - 1);
                            self.sel.1 = self.visible[v];
                        }
                    }
                    if resp.double_clicked() {
                        self.begin_edit(left, i);
                    }
                    resp.context_menu(|ui| {
                        let t = self.target();
                        let what = if sa == sb { "block" } else { "selected lines" };
                        for (right, side) in [(true, "right"), (false, "left")] {
                            if ui.add_enabled(t.is_some(), egui::Button::new(format!("Copy {what} to {side}"))).clicked() {
                                self.copy(right, t, cx);
                                ui.close();
                            }
                        }
                        if sa == sb {
                            for (right, side) in [(true, "right"), (false, "left")] {
                                if ui.add_enabled(t.is_some(), egui::Button::new(format!("Copy line to {side}"))).clicked() {
                                    carry_out = Some((right, (i, i)));
                                    ui.close();
                                }
                            }
                        }
                        ui.separator();
                        if ui.button("Edit this line").clicked() {
                            self.begin_edit(left, i);
                            ui.close();
                        }
                        if ui.button("Delete lines").clicked() {
                            self.delete_lines(left);
                            ui.close();
                        }
                        if ui.button("Copy text").clicked() {
                            ui.ctx().copy_text(self.selected_text());
                            ui.close();
                        }
                    });
                    // A copy or delete above can shorten the list, so stop drawing this old one.
                    if i >= self.rows.len() || self.visible.get(v) != Some(&i) {
                        ui.ctx().request_repaint();
                        return widest;
                    }
                }
            }
            // Mark out each block, with an arrow on both sides that copies all of it.
            let from = self.visible.get(first).copied().unwrap_or(0);
            let to = last.checked_sub(1).and_then(|v| self.visible.get(v)).copied().unwrap_or(0);
            let k = self.sections.partition_point(|s| s.1 < from);
            for &(a, b) in self.sections[k..].iter().take_while(|s| s.0 <= to) {
                let (va, vb) = (self.visible.partition_point(|&v| v < a), self.visible.partition_point(|&v| v <= b));
                if va == vb {
                    continue;
                }
                let (y0, y1) = (top0 + va as f32 * ROW_H, top0 + vb as f32 * ROW_H);
                let here = a <= sa && sa <= b && sa == sb;
                let edge = if here { Stroke::new(1.5, pal.diff) } else { Stroke::new(1.0, pal.dim.gamma_multiply(0.5)) };
                for left in [true, false] {
                    let x = pane(left);
                    ui.painter().hline(x..=x + half, y0 + 0.5, edge);
                    ui.painter().hline(x..=x + half, y1 - 0.5, edge);
                    let tint = if left { pal.left } else { pal.right };
                    ui.painter().rect_filled(Rect::from_min_max(pos2(x, y0), pos2(x + 3.0, y1)), 0.0, tint);
                    if !both {
                        continue;
                    }
                    // Keep the arrow in sight while any of a long block is.
                    let y = y0.max(clip.top()).min(y1 - ROW_H);
                    let r = Rect::from_min_size(pos2(x + 5.0, y + 2.0), vec2(BLOCK_W - 6.0, ROW_H - 4.0));
                    if arrow(ui, pal, r, ui.scope_id().with(("block", a, left)), left, false, &self.outcome((a, b), left)) {
                        carry_out = Some((left, (a, b)));
                    }
                    // A block of several lines also offers the pointed line and the clicked line by themselves.
                    let clicked = self.visible.binary_search(&sa).ok().filter(|_| sa == sb);
                    for v in [pointed, clicked.filter(|_| clicked != pointed)].into_iter().flatten() {
                        if a == b || v < va || v >= vb {
                            continue;
                        }
                        let i = self.visible[v];
                        if sa != sb && sa <= i && i <= sb {
                            continue;
                        }
                        let r = Rect::from_min_size(pos2(x + NUM_W - LINE_W, top0 + v as f32 * ROW_H + 3.0), vec2(LINE_W - 4.0, ROW_H - 6.0));
                        if arrow(ui, pal, r, ui.scope_id().with(("one", i, left)), left, false, &self.outcome((i, i), left)) {
                            carry_out = Some((left, (i, i)));
                        }
                    }
                }
            }
            // Several selected lines get an outline and an arrow of their own.
            let picked = self.shown(sa, sb);
            if sa != sb && !picked.is_empty() {
                let va = self.visible.partition_point(|&v| v < sa);
                let (y0, y1) = (top0 + va as f32 * ROW_H, top0 + (va + picked.len()) as f32 * ROW_H);
                let differs = picked.iter().any(|&i| self.rows[i].kind != RowKind::Same);
                for left in [true, false] {
                    let x = pane(left);
                    let frame = Rect::from_min_max(pos2(x + BLOCK_W, y0), pos2(x + half, y1));
                    ui.painter().rect_stroke(frame, 3.0, Stroke::new(2.0, pal.accent), egui::StrokeKind::Inside);
                    if !both || !differs {
                        continue;
                    }
                    let y = y0.max(clip.top()).min(y1 - ROW_H);
                    let r = Rect::from_min_size(pos2(x + NUM_W - LINE_W, y + 3.0), vec2(LINE_W - 4.0, ROW_H - 6.0));
                    if arrow(ui, pal, r, ui.scope_id().with(("picked", left)), left, true, &self.outcome((sa, sb), left)) {
                        carry_out = Some((left, (sa, sb)));
                    }
                }
            }
            if let Some(keep) = done_edit {
                if keep { self.end_edit() } else { self.edit = None }
            }
            ui.painter().rect_filled(Rect::from_x_y_ranges(left0 + half..=left0 + half + MID, clip.y_range()), 0.0, pal.bg);
            widest
        });
        if let Some((from_left, range)) = carry_out {
            // Stay where the click was: the list shouldn't move under the pointer.
            self.copy_rows(from_left, range, cx);
            let row = range.0.min(self.rows.len().saturating_sub(1));
            self.sel = (row, row);
        }
        self.view_h = out.inner_rect.height();
        self.top = out.state.clamped_offset().y;
        let room = (area.width() / 2.0 - NUM_W).max(50.0);
        self.hoff = self.hoff.min((out.inner - room).max(0.0));
        ui.allocate_rect(full, Sense::hover());
    }

    /// The text of the current row on each side.
    fn row_texts(&self) -> [Option<String>; 2] {
        let row = self.rows.get(self.sel.1);
        let get = |i: usize, k: Option<usize>| k.map(|k| self.docs[i].lines[k].text.clone());
        [get(0, row.and_then(|r| r.l)), get(1, row.and_then(|r| r.r))]
    }

    fn clear_bits(&mut self) {
        self.bits = [None; 2];
        self.bits_on = None;
    }

    /// The characters selected in the panel underneath, if there are any.
    fn bit_text(&self) -> Option<String> {
        if self.bits_row != self.sel.1 {
            return None;
        }
        let texts = self.row_texts();
        let get = |s: usize| self.bits[s].filter(|b| b.0 != b.1).and_then(|b| texts[s].as_ref().map(|t| slice(t, span(b))));
        self.bits_on.and_then(get).or_else(|| get(0)).or_else(|| get(1))
    }

    /// Pasting and deleting at the marker or selection in the panel underneath. True when a key was used up.
    fn panel_keys(&mut self, ui: &Ui) -> bool {
        let Some(s) = self.bits_on.filter(|_| self.bits_row == self.sel.1) else { return false };
        let (Some(b), Some(text)) = (self.bits[s], self.row_texts()[s].take()) else { return false };
        let (lo, hi) = span(b);
        let hit = |k: Key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        if hit(Key::Escape) {
            self.clear_bits();
            return true;
        }
        let pasted = ui.input(|i| i.events.iter().find_map(|e| if let egui::Event::Paste(t) = e { Some(t.clone()) } else { None }));
        let (range, new) = if let Some(t) = pasted {
            // One line can't hold several, so their breaks become spaces.
            ((lo, hi), t.lines().collect::<Vec<_>>().join(" "))
        } else if hit(Key::Delete) {
            ((lo, if lo == hi { (hi + 1).min(text.chars().count()) } else { hi }), String::new())
        } else if hit(Key::Backspace) {
            ((if lo == hi { lo.saturating_sub(1) } else { lo }, hi), String::new())
        } else {
            return false;
        };
        if new.is_empty() && range.0 == range.1 {
            return true;
        }
        self.put_bit(s == 0, range, &new);
        // Leave the marker after the change, ready for the next key.
        let at = range.0 + new.chars().count();
        self.bits[s] = Some((at, at));
        self.bits_row = self.sel.1;
        self.bits_on = Some(s);
        true
    }

    /// Puts text over part of the current line on the side it's going to.
    fn put_bit(&mut self, to_left: bool, (lo, hi): (usize, usize), text: &str) {
        let i = !to_left as usize;
        let Some(k) = self.rows.get(self.sel.1).and_then(|r| if to_left { r.l } else { r.r }) else { return };
        self.remember();
        let old = &self.docs[i].lines[k].text;
        let new: String = old.chars().take(lo).chain(text.chars()).chain(old.chars().skip(hi)).collect();
        self.docs[i].lines[k].text = new;
        self.docs[i].dirty = true;
        self.edit = None;
        self.rebuild();
        // Lining up again can move the row, so follow the line.
        if let Some(row) = self.rows.iter().position(|r| (if to_left { r.l } else { r.r }) == Some(k)) {
            self.sel = (row, row);
        }
    }

    /// The current row's two lines, one above the other. Text selected in one goes to the marker in the other, or
    /// takes the place of what's selected there.
    fn details(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let pal = cx.pal;
        if self.bits_row != self.sel.1 {
            self.clear_bits();
            self.bits_row = self.sel.1;
        }
        let texts = self.row_texts();
        let marks = match &texts {
            [Some(a), Some(b)] => Some(char_diff(a, b, self.rules.ignore_case)),
            _ => None,
        };
        let marks_of = |s: usize| marks.as_ref().map(|m| if s == 0 { &m.0[..] } else { &m.1[..] });
        let picked = |b: Option<(usize, usize)>| b.filter(|b| b.0 != b.1).map(span);
        // For each line with text selected: where it would go in the other one, and the text itself.
        let plans = [0, 1].map(|s| {
            let range = picked(self.bits[s])?;
            let (from, to) = (texts[s].as_ref()?, texts[1 - s].as_ref()?);
            let place = self.bits[1 - s].map(span).unwrap_or_else(|| {
                let at = same_place(&char_pairs(from, to, self.rules.ignore_case), range.0, to.chars().count());
                (at, at)
            });
            let new = slice(from, range);
            (new != slice(to, place)).then_some((place, new))
        });

        let full = ui.available_rect_before_wrap();
        let area = Rect::from_min_max(pos2(full.left() + DETAIL_W, full.top()), pos2(full.right(), full.bottom() - HINT_H));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
        egui::ScrollArea::horizontal().id_salt("detail").auto_shrink(false).show(&mut child, |ui| {
            let drawn = [0, 1].map(|s| {
                texts[s].as_ref().map(|t| ui.painter().layout_job(styled(t, marks_of(s), pal.text, pal.text, pal.diff_strong, FONT)))
            });
            let widest = drawn.iter().flatten().map(|g| g.size().x + 24.0).fold(ui.available_width(), f32::max);
            let (r, _) = ui.allocate_exact_size(vec2(widest, DETAIL_H * 2.0), Sense::hover());
            for s in 0..2 {
                let line = Rect::from_min_size(r.min + vec2(0.0, s as f32 * DETAIL_H), vec2(widest, DETAIL_H));
                let (Some(text), Some(g)) = (&texts[s], &drawn[s]) else {
                    ui.painter().text(line.left_center() + vec2(2.0, 0.0), Align2::LEFT_CENTER, "(nothing on this side)", FontId::proportional(13.0), pal.dim);
                    continue;
                };
                let at = pos2(line.left() + 2.0, line.center().y - g.size().y / 2.0);
                let resp = ui.interact(line, ui.scope_id().with(("bit", s)), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::Text);
                let index = |q: egui::Pos2| from_drawn(text, g.cursor_from_pos(vec2(q.x - at.x, g.size().y / 2.0)).index.0);
                let x_of = |i: usize| at.x + g.pos_from_cursor(egui::text::CCursor::new(to_drawn(text, i))).center().x;
                if resp.clicked() || resp.drag_started() {
                    // Leaving a line that's being edited above finishes that edit.
                    ui.ctx().memory_mut(|m| if let Some(f) = m.focused() { m.surrender_focus(f) });
                    self.bits_on = Some(s);
                }
                if let Some(q) = resp.interact_pointer_pos() {
                    let i = index(q);
                    if resp.double_clicked() {
                        // Which character was hit, rather than the nearest gap between two.
                        let i = if i > 0 && q.x < x_of(i) { i - 1 } else { i };
                        self.bits[s] = Some(piece_at(text, marks_of(s), i));
                    } else if resp.clicked() {
                        self.bits[s] = Some((i, i));
                    } else if resp.dragged() {
                        let from = match self.bits[s] {
                            Some(b) if !resp.drag_started() => b.0,
                            _ => index(ui.input(|i| i.pointer.press_origin()).unwrap_or(q)),
                        };
                        self.bits[s] = Some((from, i));
                        ui.scroll_to_rect(Rect::from_center_size(pos2(x_of(i), line.center().y), vec2(24.0, 2.0)), None);
                    }
                }
                ui.painter().galley(at, g.clone(), pal.text);
                if let Some((a, z)) = picked(self.bits[s]) {
                    let r = Rect::from_min_max(pos2(x_of(a), line.top() + 1.0), pos2(x_of(z), line.bottom() - 1.0));
                    ui.painter().rect(r, 2.0, pal.accent.gamma_multiply(0.3), Stroke::new(1.0, pal.accent), egui::StrokeKind::Inside);
                } else if let Some((i, _)) = self.bits[s].or(plans[1 - s].as_ref().map(|p| p.0)) {
                    // The marker: a bar with a small head, in the colour of the side the text comes from.
                    let col = if plans[1 - s].is_none() { pal.accent } else if s == 0 { pal.right } else { pal.left };
                    let x = x_of(i);
                    let p = ui.painter();
                    p.vline(x, line.shrink2(vec2(0.0, 1.0)).y_range(), Stroke::new(2.0, col));
                    let (tip, base) = if s == 0 { (line.bottom() - 6.0, line.bottom()) } else { (line.top() + 6.0, line.top()) };
                    p.add(egui::Shape::convex_polygon(vec![pos2(x - 4.5, base), pos2(x + 4.5, base), pos2(x, tip)], col, Stroke::NONE));
                }
            }
        });
        let mut put = None;
        for s in 0..2 {
            let col = if s == 0 { pal.left } else { pal.right };
            let y = full.top() + s as f32 * DETAIL_H;
            ui.painter().rect_filled(Rect::from_min_size(pos2(full.left() + 4.0, y + 2.0), vec2(4.0, DETAIL_H - 4.0)), 2.0, col);
            let (Some((place, new)), Some(to)) = (&plans[s], &texts[1 - s]) else { continue };
            let r = Rect::from_min_size(pos2(full.left() + 12.0, y + 2.0), vec2(20.0, DETAIL_H - 5.0));
            let (icon, other) = if s == 0 { (Icon::Down, "below") } else { (Icon::Up, "above") };
            let tip = if place.0 == place.1 {
                format!("Insert {} at the marker {other}", quoted(new))
            } else {
                format!("Replace {} {other} with {}", quoted(&slice(to, *place)), quoted(new))
            };
            if arrow_button(ui, pal, r, ui.scope_id().with(("carry-bit", s)), icon, s == 0, true, &tip) {
                put = Some((s == 1, *place, new.clone()));
            }
        }
        if texts.iter().all(|t| t.is_some()) {
            let hint = match (picked(self.bits[0]).is_some(), picked(self.bits[1]).is_some()) {
                (true, true) => "Each arrow replaces the text selected in the other line with its own. Click in a line to have a marker there instead.",
                (false, false) if self.bits_on.is_some() => "Ctrl+V pastes at the marker. Text you select in the other line can go there too.",
                (false, false) => "Drag over part of either line to copy it into the other.",
                _ => "The arrow inserts it at the marker. Click the other line to move the marker, or select text there to replace it.",
            };
            ui.painter_at(full).text(pos2(area.left() + 2.0, full.bottom() - HINT_H / 2.0), Align2::LEFT_CENTER, hint, FontId::proportional(12.0), pal.dim);
        }
        if let Some((to_left, place, new)) = put {
            self.put_bit(to_left, place, &new);
        }
        ui.allocate_rect(full, Sense::hover());
    }
}

impl View for TextView {
    fn kind(&self) -> Kind {
        Kind::Text
    }
    fn paths(&self) -> Vec<PathBuf> {
        self.docs.iter().map(|d| d.path.clone()).collect()
    }
    fn dirty(&self) -> bool {
        self.docs.iter().any(|d| d.dirty)
    }
    fn save(&mut self) -> Result<(), String> {
        self.end_edit();
        for d in self.docs.iter_mut().filter(|d| d.dirty) {
            d.save().map_err(|e| format!("Couldn't save {}: {e}", d.path.display()))?;
        }
        Ok(())
    }
    fn select_rows(&mut self, from: usize, to: usize, chars: Option<(usize, usize)>) {
        let last = self.rows.len().saturating_sub(1);
        self.sel = (from.min(last), to.min(last));
        self.bits = [None, chars];
        self.bits_row = self.sel.1;
    }
    fn dropped(&mut self, paths: Vec<PathBuf>) {
        let start = if paths.len() == 1 && !self.boxes[0].is_empty() { 1 } else { 0 };
        for (k, p) in paths.into_iter().take(2).enumerate() {
            let i = (start + k) % 2;
            if !self.docs[i].dirty {
                self.boxes[i] = p.display().to_string();
                self.load(i);
            }
        }
        self.rebuild();
    }

    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let pal = cx.pal;
        self.toolbar(ui, cx);
        let w = (ui.available_width() - 18.0 - 6.0) / 2.0;
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            for i in 0..2 {
                let col = if i == 0 { pal.left } else { pal.right };
                let hint = if i == 0 { "Left file" } else { "Right file" };
                if path_box(ui, pal, &mut self.boxes[i], hint, false, w, col) {
                    if self.docs[i].dirty {
                        self.boxes[i] = self.docs[i].path.display().to_string();
                        cx.say("Save this side before opening another file in it.");
                    } else {
                        self.load(i);
                        self.rebuild();
                    }
                }
            }
        });
        for e in self.errors.iter().flatten() {
            ui.colored_label(pal.conflict, e);
        }
        self.keys(ui, cx);
        if self.docs.iter().all(|d| d.path.as_os_str().is_empty()) {
            empty(ui, pal, Icon::Text, "Choose two files to compare", "Type a path, browse, or drop files onto this window.");
            return;
        }
        egui::Panel::bottom("text-status").show(ui, |ui| {
            ui.horizontal(|ui| {
                let real = self.rows.iter().filter(|r| !matches!(r.kind, RowKind::Same | RowKind::Minor)).count();
                let minor = self.rows.iter().filter(|r| r.kind == RowKind::Minor).count();
                if real + minor == 0 {
                    ui.colored_label(pal.ok, "The files match");
                } else {
                    ui.colored_label(pal.diff, plural(self.sections.len(), "difference", "differences"));
                    ui.colored_label(pal.dim, format!("{} changed, {} minor", plural(real, "line", "lines"), minor));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for i in [1, 0] {
                        let star = if self.docs[i].dirty { "  (not saved)" } else { "" };
                        ui.colored_label(pal.dim, format!("{}{star}", self.docs[i].about()));
                        if i == 1 {
                            ui.separator();
                        }
                    }
                });
            });
        });
        egui::Panel::bottom("text-detail").exact_size(80.0).show(ui, |ui| self.details(ui, cx));
        egui::CentralPanel::no_frame().show(ui, |ui| self.body(ui, cx));
        self.rules_window(ui, pal);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::split_lines;

    fn docs(a: &str, b: &str) -> [Doc; 2] {
        [a, b].map(|s| Doc { lines: split_lines(s), ..Default::default() })
    }

    #[test]
    fn copying_everything_makes_the_sides_equal() {
        let d = docs("a\nb\nc\nd\n", "a\nx y z\nc\nextra\nd\n");
        let rows = build_rows(&d, &TextRules::default());
        assert_eq!(carry(&rows, &d[0].lines, &d[1].lines, true, |_| true), d[0].lines);
        assert_eq!(carry(&rows, &d[1].lines, &d[0].lines, false, |_| true), d[1].lines);
        assert_eq!(carry(&rows, &d[0].lines, &d[1].lines, true, |_| false), d[1].lines);
    }

    #[test]
    fn row_kinds() {
        let d = docs("same\nend  \nold words here\n", "same\nend\nnew words here\nadded line 42\n");
        let k: Vec<RowKind> = build_rows(&d, &TextRules::default()).iter().map(|r| r.kind).collect();
        assert_eq!(k, [RowKind::Same, RowKind::Minor, RowKind::Diff, RowKind::RightOnly]);
    }
}
