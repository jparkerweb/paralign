//! Three-way merge: two edited copies, the version they came from, and the joined result.

use super::text::styled;
use super::{Cx, View, empty, pad, path_box, plural};
use crate::align::{AlignOpts, align};
use crate::doc::{Doc, Line};
use crate::store::Kind;
use crate::theme::{Icon, Pal, act, sep, toggle};
use egui::{Align2, Color32, FontId, Key, Modifiers, Rect, Sense, Stroke, Ui, pos2, vec2};
use std::ops::Range;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChunkKind {
    Same,
    Left,
    Right,
    Both,
    Conflict,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Take {
    Left,
    Right,
    Base,
    LeftThenRight,
    RightThenLeft,
    Typed(String),
}

#[derive(Clone, Debug)]
pub struct Chunk {
    pub kind: ChunkKind,
    pub l: Range<usize>,
    pub b: Range<usize>,
    pub r: Range<usize>,
    /// None while a conflict is waiting for a decision.
    pub take: Option<Take>,
}

/// Splits the three versions into parts that agree and parts that were changed.
pub fn chunks(l: &[String], b: &[String], r: &[String]) -> Vec<Chunk> {
    let o = AlignOpts { never_align_diffs: true, ..Default::default() };
    let matches = |side: &[String]| {
        let mut m = vec![None; b.len()];
        for (x, y) in align(b, side, None, &o) {
            if let (Some(x), Some(y)) = (x, y) {
                if b[x] == side[y] {
                    m[x] = Some(y);
                }
            }
        }
        m
    };
    let (ml, mr) = (matches(l), matches(r));
    let mut out: Vec<Chunk> = Vec::new();
    let (mut il, mut ib, mut ir) = (0, 0, 0);
    loop {
        let sync = (ib..b.len()).find_map(|k| Some((ml[k]?, k, mr[k]?)));
        let (el, eb, er) = sync.unwrap_or((l.len(), b.len(), r.len()));
        if el > il || eb > ib || er > ir {
            let (cl, cb, cr) = (&l[il..el], &b[ib..eb], &r[ir..er]);
            let (kind, take) = if cl == cr {
                (ChunkKind::Both, Some(Take::Left))
            } else if cl == cb {
                (ChunkKind::Right, Some(Take::Right))
            } else if cr == cb {
                (ChunkKind::Left, Some(Take::Left))
            } else {
                (ChunkKind::Conflict, None)
            };
            out.push(Chunk { kind, l: il..el, b: ib..eb, r: ir..er, take });
        }
        if sync.is_none() {
            return out;
        }
        let mut n = 1;
        while eb + n < b.len() && ml[eb + n] == Some(el + n) && mr[eb + n] == Some(er + n) {
            n += 1;
        }
        out.push(Chunk { kind: ChunkKind::Same, l: el..el + n, b: eb..eb + n, r: er..er + n, take: Some(Take::Base) });
        (il, ib, ir) = (el + n, eb + n, er + n);
    }
}

pub fn result_lines(c: &Chunk, l: &[Line], b: &[Line], r: &[Line], eol: crate::doc::Eol) -> Vec<Line> {
    let (l, b, r) = (&l[c.l.clone()], &b[c.b.clone()], &r[c.r.clone()]);
    match &c.take {
        Some(Take::Left) => l.to_vec(),
        Some(Take::Right) => r.to_vec(),
        Some(Take::Base) => b.to_vec(),
        Some(Take::LeftThenRight) => [l, r].concat(),
        Some(Take::RightThenLeft) => [r, l].concat(),
        Some(Take::Typed(t)) => t.lines().map(|x| Line { text: x.to_owned(), eol }).collect(),
        None => Vec::new(),
    }
}

/// One row on screen: a line number per pane, inside a chunk.
struct Row {
    chunk: usize,
    at: [Option<usize>; 3],
}

const ROW_H: f32 = 19.0;

pub struct MergeView {
    boxes: [String; 3],
    /// Left, original, right.
    docs: [Doc; 3],
    errors: Vec<String>,
    out_path: PathBuf,
    chunks: Vec<Chunk>,
    rows: Vec<Row>,
    only_changes: bool,
    now: Option<usize>,
    dirty: bool,
    typing: Option<(usize, String)>,
    scroll: Option<f32>,
    scroll_out: Option<f32>,
}

impl MergeView {
    /// Paths arrive as left, right, original, and optionally where to save.
    pub fn new(paths: Vec<PathBuf>) -> Self {
        let p = pad(paths, 4);
        let mut v = Self {
            boxes: [&p[0], &p[2], &p[1]].map(|x| x.display().to_string()),
            docs: Default::default(),
            errors: Vec::new(),
            out_path: p[3].clone(),
            chunks: Vec::new(),
            rows: Vec::new(),
            only_changes: false,
            now: None,
            dirty: false,
            typing: None,
            scroll: None,
            scroll_out: None,
        };
        v.load();
        v
    }

    fn ready(&self) -> bool {
        self.boxes.iter().all(|b| !b.trim().is_empty()) && self.errors.is_empty()
    }

    fn load(&mut self) {
        self.errors.clear();
        self.chunks.clear();
        for i in 0..3 {
            let p = PathBuf::from(self.boxes[i].trim().trim_matches('"'));
            self.docs[i] = Doc { path: p.clone(), ..Default::default() };
            if p.as_os_str().is_empty() {
                continue;
            }
            match Doc::load(&p) {
                Ok(d) => self.docs[i] = d,
                Err(e) => self.errors.push(format!("Couldn't open {}: {e}", p.display())),
            }
        }
        if self.ready() {
            let k: Vec<Vec<String>> = self.docs.iter().map(|d| d.lines.iter().map(|l| l.text.clone()).collect()).collect();
            self.chunks = chunks(&k[0], &k[1], &k[2]);
        }
        self.dirty = false;
        self.now = self.chunks.iter().position(|c| c.kind == ChunkKind::Conflict).or(self.chunks.iter().position(|c| c.kind != ChunkKind::Same));
        self.layout();
        if let Some(n) = self.now {
            self.go(n);
        }
    }

    fn layout(&mut self) {
        self.rows.clear();
        for (i, c) in self.chunks.iter().enumerate() {
            if self.only_changes && c.kind == ChunkKind::Same {
                continue;
            }
            let n = c.l.len().max(c.b.len()).max(c.r.len());
            for k in 0..n {
                let pick = |r: &Range<usize>| (k < r.len()).then_some(r.start + k);
                self.rows.push(Row { chunk: i, at: [pick(&c.l), pick(&c.b), pick(&c.r)] });
            }
        }
    }

    fn conflicts(&self) -> usize {
        self.chunks.iter().filter(|c| c.take.is_none()).count()
    }

    fn output(&self) -> Vec<Line> {
        let eol = self.docs[0].usual_eol();
        self.chunks.iter().flat_map(|c| result_lines(c, &self.docs[0].lines, &self.docs[1].lines, &self.docs[2].lines, eol)).collect()
    }

    fn go(&mut self, chunk: usize) {
        self.now = Some(chunk);
        let at = self.rows.iter().position(|r| r.chunk == chunk).unwrap_or(0);
        self.scroll = Some((at as f32 * ROW_H - 60.0).max(0.0));
        let eol = self.docs[0].usual_eol();
        let before: usize = self.chunks[..chunk]
            .iter()
            .map(|c| result_lines(c, &self.docs[0].lines, &self.docs[1].lines, &self.docs[2].lines, eol).len() + c.take.is_none() as usize)
            .sum();
        self.scroll_out = Some((before as f32 * ROW_H - 60.0).max(0.0));
    }

    fn jump(&mut self, next: bool, only_open: bool, cx: &mut Cx) {
        let want = |c: &Chunk| if only_open { c.take.is_none() } else { c.kind != ChunkKind::Same };
        let now = self.now.unwrap_or(0);
        let hit = if next {
            (now + 1..self.chunks.len()).find(|&i| want(&self.chunks[i])).or_else(|| (0..now).find(|&i| only_open && want(&self.chunks[i])))
        } else {
            (0..now).rev().find(|&i| want(&self.chunks[i]))
        };
        match hit {
            Some(i) => self.go(i),
            None => cx.say("No more changes that way."),
        }
    }

    fn choose(&mut self, t: Take) {
        if let Some(i) = self.now {
            self.chunks[i].take = Some(t);
            self.dirty = true;
        }
    }

    fn save_to(&mut self, p: PathBuf) -> Result<(), String> {
        let mut d = Doc { path: p.clone(), lines: self.output(), enc: self.docs[0].enc, dirty: true };
        d.fix_endings();
        d.save().map_err(|e| format!("Couldn't save {}: {e}", p.display()))?;
        self.out_path = p;
        self.dirty = false;
        Ok(())
    }

    fn tint(&self, c: &Chunk, pane: usize, pal: &Pal) -> (Color32, Color32) {
        match (c.kind, pane) {
            (ChunkKind::Same, _) => (pal.text, pal.paper),
            (ChunkKind::Conflict, 1) => (pal.dim, pal.conflict_bg),
            (ChunkKind::Conflict, _) => (pal.conflict, pal.conflict_bg),
            (ChunkKind::Left, 0) => (pal.left, pal.left_bg),
            (ChunkKind::Right, 2) => (pal.right, pal.right_bg),
            (ChunkKind::Both, 0 | 2) => (pal.diff, pal.diff_bg),
            _ => (pal.dim, pal.gap),
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let pal = cx.pal;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (on, icon, name, tip) in [(false, Icon::All, "All", "Show every line"), (true, Icon::NotEqual, "Changed", "Show only the changed parts")] {
                if toggle(ui, pal, icon, name, tip, self.only_changes == on) {
                    self.only_changes = on;
                    self.layout();
                    if let Some(n) = self.now {
                        self.go(n);
                    }
                }
            }
            sep(ui, pal);
            if act(ui, pal, Icon::Up, "Previous", "Previous change (Shift+F7)", true) {
                self.jump(false, false, cx);
            }
            if act(ui, pal, Icon::Down, "Next", "Next change (F7)", true) {
                self.jump(true, false, cx);
            }
            if act(ui, pal, Icon::NotEqual, "Next conflict", "Next part that needs a decision (F8)", self.conflicts() > 0) {
                self.jump(true, true, cx);
            }
            sep(ui, pal);
            let c = self.now.and_then(|i| self.chunks.get(i)).cloned();
            let on = c.as_ref().is_some_and(|c| c.kind != ChunkKind::Same);
            let now = c.and_then(|c| c.take);
            for (t, icon, name, tip) in [
                (Take::Left, Icon::ToRight, "Use left", "Keep the left version here (Ctrl+1)"),
                (Take::Base, Icon::Undo, "Use original", "Keep the original here (Ctrl+2)"),
                (Take::Right, Icon::ToLeft, "Use right", "Keep the right version here (Ctrl+3)"),
                (Take::LeftThenRight, Icon::Merge, "Left + right", "Keep both, left first"),
                (Take::RightThenLeft, Icon::Merge, "Right + left", "Keep both, right first"),
            ] {
                if toggle(ui, pal, icon, name, tip, on && now.as_ref() == Some(&t)) && on {
                    self.choose(t);
                }
            }
            if act(ui, pal, Icon::Text, "Type it", "Write this part yourself", on) {
                if let Some(i) = self.now {
                    let mut c = self.chunks[i].clone();
                    c.take = c.take.or(Some(Take::LeftThenRight));
                    let lines = result_lines(&c, &self.docs[0].lines, &self.docs[1].lines, &self.docs[2].lines, self.docs[0].usual_eol());
                    self.typing = Some((i, lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n")));
                }
            }
            sep(ui, pal);
            if act(ui, pal, Icon::Save, "Save result", "Save the joined file (Ctrl+S)", self.ready()) {
                match self.save() {
                    Ok(()) => cx.say(format!("Saved to {}", self.out_path.display())),
                    Err(e) => cx.say(e),
                }
            }
            if act(ui, pal, Icon::Refresh, "Reload", "Read the three files again", !self.dirty) {
                self.load();
            }
        });
    }

    fn keys(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if ui.ctx().egui_wants_keyboard_input() || self.typing.is_some() {
            return;
        }
        let hit = |m: Modifiers, k: Key| ui.input_mut(|i| i.consume_key(m, k));
        if hit(Modifiers::SHIFT, Key::F7) {
            self.jump(false, false, cx);
        }
        if hit(Modifiers::NONE, Key::F7) {
            self.jump(true, false, cx);
        }
        if hit(Modifiers::NONE, Key::F8) {
            self.jump(true, true, cx);
        }
        let on = self.now.is_some_and(|i| self.chunks[i].kind != ChunkKind::Same);
        for (k, t) in [(Key::Num1, Take::Left), (Key::Num2, Take::Base), (Key::Num3, Take::Right)] {
            if hit(Modifiers::COMMAND, k) && on {
                self.choose(t);
            }
        }
    }

    fn panes(&mut self, ui: &mut Ui, pal: &Pal) {
        let mut sc = egui::ScrollArea::vertical().auto_shrink(false).id_salt("three");
        if let Some(y) = self.scroll.take() {
            sc = sc.vertical_scroll_offset(y);
        }
        let mut pick = None;
        sc.show_viewport(ui, |ui, view| {
            ui.set_height(self.rows.len() as f32 * ROW_H);
            let o = ui.max_rect().min;
            let w = ((ui.max_rect().width() - 2.0) / 3.0).floor();
            let first = (view.top() / ROW_H).max(0.0) as usize;
            let last = ((view.bottom() / ROW_H).ceil() as usize).min(self.rows.len());
            for i in first..last {
                let row = &self.rows[i];
                let c = &self.chunks[row.chunk];
                let y = o.y + i as f32 * ROW_H;
                let whole = Rect::from_min_size(pos2(o.x, y), vec2(ui.max_rect().width(), ROW_H));
                if ui.interact(whole, ui.scope_id().with(("m", i)), Sense::click()).clicked() {
                    pick = Some(row.chunk);
                }
                for pane in 0..3 {
                    let r = Rect::from_min_size(pos2(o.x + pane as f32 * (w + 1.0), y), vec2(w, ROW_H));
                    let (col, bg) = self.tint(c, pane, pal);
                    let p = ui.painter_at(r);
                    p.rect_filled(r, 0.0, if row.at[pane].is_some() { bg } else { pal.gap });
                    if let Some(k) = row.at[pane] {
                        p.text(pos2(r.left() + 40.0, r.center().y), Align2::RIGHT_CENTER, k + 1, FontId::monospace(11.0), pal.dim);
                        let g = p.layout_job(styled(&self.docs[pane].lines[k].text, None, col, col, bg, 13.0));
                        let t = Rect::from_min_max(pos2(r.left() + 48.0, y), r.max);
                        ui.painter_at(t.intersect(ui.clip_rect())).galley(pos2(t.left(), y + 2.0), g, col);
                    }
                }
                let edge = |up: bool| if up { i == 0 || self.rows[i - 1].chunk != row.chunk } else { self.rows.get(i + 1).is_none_or(|n| n.chunk != row.chunk) };
                if self.now == Some(row.chunk) && c.kind != ChunkKind::Same {
                    let st = Stroke::new(2.0, if c.take.is_none() { pal.conflict } else { pal.accent });
                    if edge(true) {
                        ui.painter().hline(whole.x_range(), y + 1.0, st);
                    }
                    if edge(false) {
                        ui.painter().hline(whole.x_range(), y + ROW_H - 1.0, st);
                    }
                }
            }
            for k in 1..3 {
                ui.painter().vline(o.x + k as f32 * (w + 1.0) - 0.5, ui.clip_rect().y_range(), Stroke::new(1.0, pal.line));
            }
        });
        if let Some(c) = pick {
            self.now = Some(c);
        }
    }

    fn result(&mut self, ui: &mut Ui, pal: &Pal) {
        let eol = self.docs[0].usual_eol();
        // (chunk, line text or None for an open conflict)
        let mut rows: Vec<(usize, Option<String>)> = Vec::new();
        for (i, c) in self.chunks.iter().enumerate() {
            if c.take.is_none() {
                rows.push((i, None));
            } else {
                rows.extend(result_lines(c, &self.docs[0].lines, &self.docs[1].lines, &self.docs[2].lines, eol).into_iter().map(|l| (i, Some(l.text))));
            }
        }
        let mut sc = egui::ScrollArea::vertical().auto_shrink(false).id_salt("result");
        if let Some(y) = self.scroll_out.take() {
            sc = sc.vertical_scroll_offset(y);
        }
        let mut pick = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        sc.show_rows(ui, ROW_H, rows.len(), |ui, range| {
            for i in range {
                let (ch, text) = &rows[i];
                let c = &self.chunks[*ch];
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                if resp.clicked() {
                    pick = Some(*ch);
                }
                let (col, bg) = match (&c.take, c.kind) {
                    (None, _) => (pal.conflict, pal.conflict_bg),
                    (_, ChunkKind::Same) => (pal.text, pal.paper),
                    (Some(Take::Left), ChunkKind::Both) => (pal.diff, pal.diff_bg),
                    (Some(Take::Left), _) => (pal.left, pal.left_bg),
                    (Some(Take::Right), _) => (pal.right, pal.right_bg),
                    (Some(Take::Base), _) => (pal.dim, pal.gap),
                    _ => (pal.diff, pal.diff_bg),
                };
                let p = ui.painter_at(r);
                p.rect_filled(r, 0.0, bg);
                p.text(pos2(r.left() + 40.0, r.center().y), Align2::RIGHT_CENTER, i + 1, FontId::monospace(11.0), pal.dim);
                let at = pos2(r.left() + 48.0, r.top() + 2.0);
                match text {
                    Some(t) => {
                        p.galley(at, p.layout_job(styled(t, None, col, col, bg, 13.0)), col);
                    }
                    None => {
                        p.text(at, Align2::LEFT_TOP, "Both sides changed this. Pick a version above.", FontId::proportional(13.0), col);
                    }
                }
                if self.now == Some(*ch) && c.kind != ChunkKind::Same {
                    p.rect_filled(Rect::from_min_size(r.min, vec2(4.0, ROW_H)), 0.0, if c.take.is_none() { pal.conflict } else { pal.accent });
                }
            }
        });
        if let Some(c) = pick {
            let keep = self.scroll_out.take();
            self.go(c);
            self.scroll_out = keep;
        }
    }
}

impl View for MergeView {
    fn kind(&self) -> Kind {
        Kind::Merge
    }
    fn paths(&self) -> Vec<PathBuf> {
        [0, 2, 1].map(|i| self.docs[i].path.clone()).to_vec()
    }
    fn dirty(&self) -> bool {
        self.dirty
    }
    fn save(&mut self) -> Result<(), String> {
        if self.conflicts() > 0 {
            return Err(format!("{} still to decide before saving.", plural(self.conflicts(), "conflict", "conflicts")));
        }
        // Never saves over one of the three inputs without the person choosing it.
        let p = if self.out_path.as_os_str().is_empty() {
            let base = &self.docs[1].path;
            let stem = base.file_stem().unwrap_or_default().to_string_lossy();
            let ext = base.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
            let mut d = rfd::FileDialog::new().set_file_name(format!("{stem}.merged{ext}"));
            if let Some(dir) = base.parent().filter(|d| d.is_dir()) {
                d = d.set_directory(dir);
            }
            d.save_file().ok_or("Not saved.")?
        } else {
            self.out_path.clone()
        };
        self.save_to(p)
    }
    fn dropped(&mut self, paths: Vec<PathBuf>) {
        if self.dirty {
            return;
        }
        let mut paths = paths.into_iter();
        for i in [0, 2, 1] {
            if self.boxes[i].is_empty() {
                if let Some(p) = paths.next() {
                    self.boxes[i] = p.display().to_string();
                }
            }
        }
        self.load();
    }

    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let pal = cx.pal;
        self.toolbar(ui, cx);
        let w = (ui.available_width() - 12.0) / 3.0;
        let mut reload = false;
        ui.horizontal(|ui| {
            for (i, hint, col) in [(0, "Left copy", pal.left), (1, "Original version", pal.dim), (2, "Right copy", pal.right)] {
                reload |= path_box(ui, pal, &mut self.boxes[i], hint, false, w, col);
            }
        });
        if reload {
            if self.dirty {
                cx.say("Save the result before opening other files.");
                for i in 0..3 {
                    self.boxes[i] = self.docs[i].path.display().to_string();
                }
            } else {
                self.load();
            }
        }
        for e in &self.errors {
            ui.colored_label(pal.conflict, e);
        }
        self.keys(ui, cx);
        if !self.ready() {
            empty(ui, pal, Icon::Merge, "Choose the two edited copies and their original", "The original is the version both copies started from.");
            return;
        }
        egui::Panel::bottom("merge-status").show(ui, |ui| {
            ui.horizontal(|ui| {
                let n = self.conflicts();
                if n > 0 {
                    ui.colored_label(pal.conflict, format!("{} to decide", plural(n, "conflict", "conflicts")));
                } else {
                    ui.colored_label(pal.ok, "Ready to save");
                }
                let count = |k| self.chunks.iter().filter(|c| c.kind == k).count();
                ui.colored_label(pal.left, format!("Changed on the left: {}", count(ChunkKind::Left)));
                ui.colored_label(pal.right, format!("Changed on the right: {}", count(ChunkKind::Right)));
                ui.colored_label(pal.diff, format!("Same change on both: {}", count(ChunkKind::Both)));
            });
        });
        let h = ui.available_height();
        egui::Panel::bottom("merge-result").resizable(true).default_size(h * 0.42).size_range(80.0..=(h - 100.0).max(81.0)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.strong("Result");
                if !self.out_path.as_os_str().is_empty() {
                    ui.colored_label(pal.dim, self.out_path.display().to_string());
                }
            });
            self.result(ui, pal);
        });
        egui::CentralPanel::no_frame().show(ui, |ui| self.panes(ui, pal));

        if let Some((i, mut text)) = self.typing.take() {
            let mut keep = true;
            egui::Modal::new(egui::Id::unique("typing")).show(ui.ctx(), |ui| {
                ui.set_width(640.0);
                ui.heading("Write this part yourself");
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    ui.add(egui::TextEdit::multiline(&mut text).code_editor().desired_rows(12).desired_width(f32::INFINITY));
                });
                ui.horizontal(|ui| {
                    if ui.button("Use this").clicked() {
                        self.chunks[i].take = Some(Take::Typed(text.clone()));
                        self.dirty = true;
                        keep = false;
                    }
                    if ui.button("Cancel").clicked() {
                        keep = false;
                    }
                });
            });
            if keep {
                self.typing = Some((i, text));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    fn kinds(l: &str, b: &str, r: &str) -> Vec<ChunkKind> {
        let (l, b, r) = (v(l), v(b), v(r));
        let c = chunks(&l, &b, &r);
        let (mut il, mut ib, mut ir) = (0, 0, 0);
        for x in &c {
            assert_eq!((x.l.start, x.b.start, x.r.start), (il, ib, ir));
            (il, ib, ir) = (x.l.end, x.b.end, x.r.end);
        }
        assert_eq!((il, ib, ir), (l.len(), b.len(), r.len()));
        c.iter().map(|x| x.kind).collect()
    }

    #[test]
    fn separate_changes_join_without_asking() {
        use ChunkKind::*;
        assert_eq!(kinds("a B c d e", "a b c d e", "a b c D e"), [Same, Left, Same, Right, Same]);
        assert_eq!(kinds("a X c", "a b c", "a X c"), [Same, Both, Same]);
        assert_eq!(kinds("a X c", "a b c", "a Y c"), [Same, Conflict, Same]);
        assert_eq!(kinds("a c", "a b c", "a b c new"), [Same, Left, Same, Right]);
        assert_eq!(kinds("", "", ""), []);
    }
}
