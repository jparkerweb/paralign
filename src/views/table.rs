//! Two tables (CSV or tab separated) with rows matched by key columns.

use super::{Cx, View, empty, overview, pad, path_box, plural};
use crate::align::{AlignOpts, align};
use crate::doc::{Doc, split_lines};
use crate::store::Kind;
use crate::theme::{Icon, Pal, act, sep, toggle};
use egui::{Align2, FontId, Key, Modifiers, Rect, Sense, Stroke, Ui, pos2, vec2};
use std::collections::BTreeSet;
use std::path::PathBuf;

const ROW_H: f32 = 21.0;

pub fn parse(s: &str, sep: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' if quoted && it.peek() == Some(&'"') => {
                it.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if cell.is_empty() => quoted = true,
            _ if quoted => cell.push(c),
            _ if c == sep => row.push(std::mem::take(&mut cell)),
            '\r' if it.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            _ => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

pub fn write(rows: &[Vec<String>], sep: char) -> String {
    let mut out = String::new();
    for r in rows {
        for (i, c) in r.iter().enumerate() {
            if i > 0 {
                out.push(sep);
            }
            if c.contains([sep, '"', '\n', '\r']) {
                out.push('"');
                out.push_str(&c.replace('"', "\"\""));
                out.push('"');
            } else {
                out.push_str(c);
            }
        }
        out.push_str("\r\n");
    }
    out
}

fn guess(s: &str) -> char {
    let head = s.lines().next().unwrap_or("");
    [',', '\t', ';', '|'].into_iter().max_by_key(|c| (head.matches(*c).count(), *c == ',')).unwrap_or(',')
}

#[derive(Default)]
struct Sheet {
    path: PathBuf,
    sep: char,
    head: Vec<String>,
    rows: Vec<Vec<String>>,
    doc: Doc,
    dirty: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Show {
    All,
    Diffs,
    Same,
}

#[derive(Clone)]
struct Opts {
    header: bool,
    keys: BTreeSet<usize>,
    minor: BTreeSet<usize>,
    sorted: bool,
    ignore_case: bool,
    tolerance: f64,
}

pub struct TableView {
    boxes: [String; 2],
    s: [Sheet; 2],
    errors: Vec<String>,
    o: Opts,
    pairs: Vec<(Option<usize>, Option<usize>)>,
    diff: Vec<bool>,
    visible: Vec<usize>,
    show: Show,
    cur: usize,
    widths: Vec<f32>,
    xoff: f32,
    scroll_to: Option<f32>,
    top: f32,
    view_h: f32,
    rules_open: bool,
}

fn number(s: &str) -> Option<f64> {
    s.trim().replace(',', "").parse().ok()
}

fn cell_same(a: &str, b: &str, o: &Opts) -> bool {
    if a == b || (o.ignore_case && a.to_lowercase() == b.to_lowercase()) {
        return true;
    }
    o.tolerance > 0.0 && matches!((number(a), number(b)), (Some(x), Some(y)) if (x - y).abs() <= o.tolerance * (1.0 + 1e-12))
}

fn key_of(r: &[String], o: &Opts) -> Vec<String> {
    o.keys.iter().map(|&k| r.get(k).map_or(String::new(), |s| if o.ignore_case { s.trim().to_lowercase() } else { s.trim().to_owned() })).collect()
}

/// Numbers sort as numbers, everything else as text.
fn by_key(a: &[String], b: &[String]) -> std::cmp::Ordering {
    for (x, y) in a.iter().zip(b) {
        let c = match (number(x), number(y)) {
            (Some(p), Some(q)) => p.total_cmp(&q).then_with(|| x.cmp(y)),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            _ => x.cmp(y),
        };
        if c.is_ne() {
            return c;
        }
    }
    std::cmp::Ordering::Equal
}

fn pair_rows(l: &[Vec<String>], r: &[Vec<String>], o: &Opts) -> Vec<(Option<usize>, Option<usize>)> {
    if o.keys.is_empty() || !o.sorted {
        let join = |rows: &[Vec<String>]| -> Vec<String> {
            rows.iter().map(|x| if o.keys.is_empty() { x.join("\u{1}") } else { key_of(x, o).join("\u{1}") }).collect()
        };
        let opts = AlignOpts { never_align_diffs: !o.keys.is_empty(), ..Default::default() };
        return align(&join(l), &join(r), None, &opts);
    }
    let index = |rows: &[Vec<String>]| {
        let mut v: Vec<(Vec<String>, usize)> = rows.iter().enumerate().map(|(i, x)| (key_of(x, o), i)).collect();
        v.sort_by(|a, b| by_key(&a.0, &b.0).then(a.1.cmp(&b.1)));
        v
    };
    let (a, b) = (index(l), index(r));
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    while i < a.len() || j < b.len() {
        let c = match (a.get(i), b.get(j)) {
            (Some(x), Some(y)) => by_key(&x.0, &y.0),
            (Some(_), None) => std::cmp::Ordering::Less,
            _ => std::cmp::Ordering::Greater,
        };
        out.push((c.is_le().then(|| a[i].1), c.is_ge().then(|| b[j].1)));
        i += c.is_le() as usize;
        j += c.is_ge() as usize;
    }
    out
}

impl TableView {
    pub fn new(paths: Vec<PathBuf>) -> Self {
        let p = pad(paths, 2);
        let mut v = Self {
            boxes: [p[0].display().to_string(), p[1].display().to_string()],
            s: Default::default(),
            errors: Vec::new(),
            o: Opts { header: true, keys: [0].into(), minor: BTreeSet::new(), sorted: true, ignore_case: false, tolerance: 0.0 },
            pairs: Vec::new(),
            diff: Vec::new(),
            visible: Vec::new(),
            show: Show::All,
            cur: 0,
            widths: Vec::new(),
            xoff: 0.0,
            scroll_to: None,
            top: 0.0,
            view_h: 400.0,
            rules_open: false,
        };
        v.load();
        v
    }

    fn load(&mut self) {
        self.errors.clear();
        for i in 0..2 {
            let p = PathBuf::from(self.boxes[i].trim().trim_matches('"'));
            self.s[i] = Sheet { path: p.clone(), sep: ',', ..Default::default() };
            if p.as_os_str().is_empty() {
                continue;
            }
            match Doc::load(&p) {
                Ok(d) => {
                    let text: String = d.lines.iter().map(|l| format!("{}\n", l.text)).collect();
                    let sep = guess(&text);
                    let mut rows = parse(&text, sep);
                    let head = if self.o.header && !rows.is_empty() { rows.remove(0) } else { Vec::new() };
                    self.s[i] = Sheet { path: p, sep, head, rows, doc: d, dirty: false };
                }
                Err(e) => self.errors.push(format!("Couldn't open {}: {e}", p.display())),
            }
        }
        self.rebuild();
        if let Some(i) = self.diff.iter().position(|d| *d) {
            self.cur = i;
        }
    }

    fn cols(&self) -> usize {
        self.s.iter().flat_map(|s| s.rows.iter().map(Vec::len).chain([s.head.len()])).max().unwrap_or(0)
    }

    fn name(&self, c: usize) -> String {
        self.s.iter().find_map(|s| s.head.get(c).filter(|h| !h.is_empty()).cloned()).unwrap_or(format!("Column {}", c + 1))
    }

    fn rebuild(&mut self) {
        let n = self.cols();
        self.pairs = pair_rows(&self.s[0].rows, &self.s[1].rows, &self.o);
        self.diff = self
            .pairs
            .iter()
            .map(|p| match p {
                (Some(a), Some(b)) => (0..n).any(|c| !self.o.minor.contains(&c) && !self.same(*a, *b, c)),
                _ => true,
            })
            .collect();
        self.widths = (0..n)
            .map(|c| {
                let longest = self.s.iter().flat_map(|s| s.rows.iter().take(500)).filter_map(|r| r.get(c)).map(|x| x.chars().count()).max().unwrap_or(0);
                (longest.max(self.name(c).chars().count() + 3) as f32 * 7.2 + 18.0).clamp(56.0, 260.0)
            })
            .collect();
        self.filter();
    }

    fn same(&self, a: usize, b: usize, c: usize) -> bool {
        let get = |i: usize, r: usize| self.s[i].rows[r].get(c).map_or("", String::as_str);
        cell_same(get(0, a), get(1, b), &self.o)
    }

    fn filter(&mut self) {
        self.visible = (0..self.pairs.len())
            .filter(|&i| match self.show {
                Show::All => true,
                Show::Diffs => self.diff[i],
                Show::Same => !self.diff[i],
            })
            .collect();
        self.cur = self.cur.min(self.pairs.len().saturating_sub(1));
    }

    fn go(&mut self, i: usize) {
        self.cur = i;
        let y = self.visible.partition_point(|&v| v < i) as f32 * ROW_H;
        self.scroll_to = Some((y - self.view_h * 0.35).max(0.0));
    }

    fn jump(&mut self, next: bool, cx: &mut Cx) {
        let hit = if next { (self.cur + 1..self.diff.len()).find(|&i| self.diff[i]) } else { (0..self.cur).rev().find(|&i| self.diff[i]) };
        match hit {
            Some(i) => self.go(i),
            None => cx.say(if next { "No more differences below." } else { "No more differences above." }),
        }
    }

    fn copy(&mut self, to_right: bool) {
        let Some(&(l, r)) = self.pairs.get(self.cur) else { return };
        let (from, to, f, t) = if to_right { (0, 1, l, r) } else { (1, 0, r, l) };
        let row = f.map(|f| self.s[from].rows[f].clone());
        let rows = &mut self.s[to].rows;
        match (row, t) {
            (Some(x), Some(t)) => rows[t] = x,
            (Some(x), None) => rows.push(x),
            (None, Some(t)) => {
                rows.remove(t);
            }
            _ => return,
        }
        self.s[to].dirty = true;
        self.rebuild();
        if let Some(i) = (self.cur..self.diff.len()).find(|&i| self.diff[i]) {
            self.go(i);
        }
    }

    fn rules_window(&mut self, ui: &mut Ui) {
        if !self.rules_open {
            return;
        }
        let mut open = true;
        let (mut changed, mut reload) = (false, false);
        let names: Vec<String> = (0..self.cols()).map(|c| self.name(c)).collect();
        let locked = self.dirty();
        egui::Window::new("Table rules").open(&mut open).collapsible(false).resizable(false).show(ui.ctx(), |ui| {
            ui.add_enabled_ui(!locked, |ui| reload = ui.checkbox(&mut self.o.header, "The first row holds column names").changed());
            changed |= ui.checkbox(&mut self.o.sorted, "Sort both sides by the key columns").changed();
            changed |= ui.checkbox(&mut self.o.ignore_case, "Case doesn't matter").changed();
            ui.horizontal(|ui| {
                ui.label("Numbers may differ by");
                changed |= ui.add(egui::DragValue::new(&mut self.o.tolerance).range(0.0..=1e9).speed(0.01)).changed();
            });
            ui.separator();
            ui.label("Rows are matched by their key columns.");
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                egui::Grid::new("cols").striped(true).show(ui, |ui| {
                    ui.strong("Column");
                    ui.strong("Key");
                    ui.strong("Unimportant");
                    ui.end_row();
                    for (c, name) in names.iter().enumerate() {
                        ui.label(name);
                        for set in [&mut self.o.keys, &mut self.o.minor] {
                            let mut on = set.contains(&c);
                            if ui.checkbox(&mut on, "").changed() {
                                if on { set.insert(c) } else { set.remove(&c) };
                                changed = true;
                            }
                        }
                        ui.end_row();
                    }
                });
            });
        });
        self.rules_open = open;
        if reload {
            self.load();
        } else if changed {
            self.rebuild();
        }
    }

    fn body(&mut self, ui: &mut Ui, pal: &Pal) {
        let full = ui.available_rect_before_wrap();
        let map = Rect::from_min_max(full.min, pos2(full.left() + 18.0, full.bottom()));
        let head = Rect::from_min_max(pos2(map.right(), full.top()), pos2(full.right(), full.top() + 26.0));
        let area = Rect::from_min_max(pos2(map.right(), head.bottom()), full.max);
        let n = self.visible.len().max(1) as f32;
        let marks: Vec<_> = self
            .visible
            .iter()
            .enumerate()
            .filter(|(_, i)| self.diff[**i])
            .map(|(v, &i)| {
                let c = match self.pairs[i] {
                    (Some(_), None) => pal.left,
                    (None, _) => pal.right,
                    _ => pal.diff,
                };
                (v as f32 / n, (v + 1) as f32 / n, c)
            })
            .collect();
        let total = n * ROW_H;
        let span = total.max(self.view_h);
        if let Some(t) = overview(ui, pal, map, &marks, (self.top / span, (self.top + self.view_h) / span)) {
            self.scroll_to = Some((t * total - self.view_h / 2.0).max(0.0));
        }
        let half = ((area.width() - 14.0) / 2.0).floor();
        const NUM: f32 = 44.0;
        let wide: f32 = self.widths.iter().sum();
        let hover = ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| area.contains(p) || head.contains(p));
        if hover {
            self.xoff -= ui.input(|i| i.smooth_scroll_delta().x);
        }
        self.xoff = self.xoff.clamp(0.0, (wide - (half - NUM)).max(0.0));
        ui.painter().rect_filled(head, 0.0, pal.panel);
        for side in 0..2 {
            let mut x = head.left() + side as f32 * half + NUM - self.xoff;
            let clip = Rect::from_min_max(pos2(head.left() + side as f32 * half + NUM, head.top()), pos2(head.left() + (side + 1) as f32 * half, head.bottom()));
            let p = ui.painter_at(clip);
            for (c, w) in self.widths.iter().enumerate() {
                let mark = if self.o.keys.contains(&c) { " (key)" } else { "" };
                let col = if self.o.minor.contains(&c) { pal.dim } else { pal.text };
                let cell = ui.painter_at(clip.intersect(Rect::from_min_size(pos2(x, head.top()), vec2(*w - 4.0, 26.0))));
                cell.text(pos2(x + 6.0, head.center().y), Align2::LEFT_CENTER, format!("{}{mark}", self.name(c)), FontId::proportional(12.5), col);
                x += w;
                p.vline(x, head.y_range(), Stroke::new(1.0, pal.line));
            }
        }
        ui.painter().hline(head.x_range(), head.bottom() - 0.5, Stroke::new(1.0, pal.line));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
        child.painter().rect_filled(area, 0.0, pal.paper);
        child.spacing_mut().item_spacing.y = 0.0;
        let mut sc = egui::ScrollArea::vertical().auto_shrink(false).id_salt("cells");
        if let Some(y) = self.scroll_to.take() {
            sc = sc.vertical_scroll_offset(y);
        }
        let out = sc.show_rows(&mut child, ROW_H, self.visible.len(), |ui, range| {
            for v in range {
                let i = self.visible[v];
                let (l, r) = self.pairs[i];
                let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                if resp.clicked() {
                    self.cur = i;
                }
                for (side, at) in [l, r].into_iter().enumerate() {
                    let x0 = row.left() + side as f32 * half;
                    let cells = Rect::from_min_max(pos2(x0, row.top()), pos2(x0 + half, row.bottom()));
                    let p = ui.painter_at(cells);
                    let one = if side == 0 { (pal.left, pal.left_bg) } else { (pal.right, pal.right_bg) };
                    let lone = l.is_none() || r.is_none();
                    let Some(at) = at else {
                        p.rect_filled(cells, 0.0, pal.gap);
                        continue;
                    };
                    if lone {
                        p.rect_filled(cells, 0.0, one.1);
                    }
                    if i == self.cur {
                        p.rect_filled(cells, 0.0, pal.select.gamma_multiply(0.6));
                    }
                    p.text(pos2(x0 + NUM - 8.0, row.center().y), Align2::RIGHT_CENTER, at + 1 + self.o.header as usize, FontId::monospace(11.0), pal.dim);
                    let inner = Rect::from_min_max(pos2(x0 + NUM, row.top()), cells.max);
                    let mut x = x0 + NUM - self.xoff;
                    for (c, w) in self.widths.iter().enumerate() {
                        let r1 = Rect::from_min_size(pos2(x, row.top()), vec2(*w, ROW_H));
                        x += w;
                        if !r1.intersects(inner) {
                            continue;
                        }
                        let cp = ui.painter_at(r1.intersect(inner).intersect(ui.clip_rect()));
                        let (mut col, minor) = (if lone { one.0 } else { pal.text }, self.o.minor.contains(&c));
                        if let (Some(a), Some(b)) = (l, r) {
                            if !self.same(a, b, c) {
                                col = if minor { pal.minor } else { pal.diff };
                                cp.rect_filled(r1, 0.0, if minor { pal.minor_bg } else { pal.diff_strong.gamma_multiply(0.7) });
                            }
                        }
                        let t = self.s[side].rows[at].get(c).map_or("", String::as_str);
                        if number(t).is_some() {
                            cp.text(pos2(r1.right() - 6.0, r1.center().y), Align2::RIGHT_CENTER, t, FontId::proportional(13.0), col);
                        } else {
                            cp.text(pos2(r1.left() + 6.0, r1.center().y), Align2::LEFT_CENTER, t, FontId::proportional(13.0), col);
                        }
                        cp.vline(r1.right() - 0.5, r1.y_range(), Stroke::new(1.0, pal.line.gamma_multiply(0.6)));
                    }
                }
                ui.painter().hline(row.x_range(), row.bottom() - 0.5, Stroke::new(1.0, pal.line.gamma_multiply(0.5)));
            }
        });
        ui.painter().vline(area.left() + half, full.y_range(), Stroke::new(1.5, pal.line));
        self.top = out.state.clamped_offset().y;
        self.view_h = out.inner_rect.height();
        ui.allocate_rect(full, Sense::hover());
    }
}

impl View for TableView {
    fn kind(&self) -> Kind {
        Kind::Table
    }
    fn paths(&self) -> Vec<PathBuf> {
        self.s.iter().map(|s| s.path.clone()).collect()
    }
    fn dirty(&self) -> bool {
        self.s.iter().any(|s| s.dirty)
    }
    fn save(&mut self) -> Result<(), String> {
        for s in self.s.iter_mut().filter(|s| s.dirty) {
            let mut all = Vec::new();
            if !s.head.is_empty() {
                all.push(s.head.clone());
            }
            all.extend(s.rows.iter().cloned());
            let eol = s.doc.usual_eol();
            s.doc.path = s.path.clone();
            s.doc.lines = split_lines(&write(&all, s.sep));
            s.doc.lines.iter_mut().for_each(|l| l.eol = eol);
            s.doc.save().map_err(|e| format!("Couldn't save {}: {e}", s.path.display()))?;
            s.dirty = false;
        }
        Ok(())
    }
    fn dropped(&mut self, paths: Vec<PathBuf>) {
        if self.dirty() {
            return;
        }
        let start = if paths.len() == 1 && !self.boxes[0].is_empty() { 1 } else { 0 };
        for (k, p) in paths.into_iter().take(2).enumerate() {
            self.boxes[(start + k) % 2] = p.display().to_string();
        }
        self.load();
    }

    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let pal = cx.pal;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (s, icon, name, tip) in [
                (Show::All, Icon::All, "All", "Show every row"),
                (Show::Diffs, Icon::NotEqual, "Changed", "Show only rows that differ"),
                (Show::Same, Icon::Equal, "Matching", "Show only rows that match"),
            ] {
                if toggle(ui, pal, icon, name, tip, self.show == s) {
                    self.show = s;
                    self.filter();
                }
            }
            sep(ui, pal);
            if act(ui, pal, Icon::Up, "Previous", "Previous difference (Shift+F7)", true) {
                self.jump(false, cx);
            }
            if act(ui, pal, Icon::Down, "Next", "Next difference (F7)", true) {
                self.jump(true, cx);
            }
            sep(ui, pal);
            let on = self.diff.get(self.cur).copied().unwrap_or(false) && self.paths().iter().all(|p| !p.as_os_str().is_empty());
            if act(ui, pal, Icon::ToRight, "To right", "Copy this row to the right", on) {
                self.copy(true);
            }
            if act(ui, pal, Icon::ToLeft, "To left", "Copy this row to the left", on) {
                self.copy(false);
            }
            if act(ui, pal, Icon::Save, "Save", "Save changed files (Ctrl+S)", self.dirty()) {
                match self.save() {
                    Ok(()) => cx.say("Saved."),
                    Err(e) => cx.say(e),
                }
            }
            sep(ui, pal);
            if act(ui, pal, Icon::Refresh, "Reload", "Read both files again", !self.dirty()) {
                self.load();
            }
            if act(ui, pal, Icon::Swap, "Swap", "Swap the two sides", true) {
                self.boxes.swap(0, 1);
                self.s.swap(0, 1);
                self.rebuild();
            }
            if toggle(ui, pal, Icon::Rules, "Rules", "Choose key columns and what counts", self.rules_open) {
                self.rules_open = !self.rules_open;
            }
        });
        let w = (ui.available_width() - 24.0) / 2.0;
        let mut reload = false;
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            for (i, hint, col) in [(0, "Left table", pal.left), (1, "Right table", pal.right)] {
                reload |= path_box(ui, pal, &mut self.boxes[i], hint, false, w, col);
            }
        });
        if reload {
            if self.dirty() {
                cx.say("Save your changes before opening another file.");
                self.boxes = [0, 1].map(|i| self.s[i].path.display().to_string());
            } else {
                self.load();
            }
        }
        for e in &self.errors {
            ui.colored_label(pal.conflict, e);
        }
        if !ui.ctx().egui_wants_keyboard_input() {
            if ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::F7)) {
                self.jump(false, cx);
            }
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F7)) {
                self.jump(true, cx);
            }
        }
        if self.s.iter().all(|s| s.path.as_os_str().is_empty()) {
            empty(ui, pal, Icon::Table, "Choose two tables to compare", "Works with comma and tab separated files.");
            return;
        }
        egui::Panel::bottom("table-status").show(ui, |ui| {
            ui.horizontal(|ui| {
                let d = self.diff.iter().filter(|d| **d).count();
                if d == 0 {
                    ui.colored_label(pal.ok, "The tables match");
                } else {
                    ui.colored_label(pal.diff, format!("{} differ", plural(d, "row", "rows")));
                }
                let one = |l: bool| self.pairs.iter().filter(|p| if l { p.1.is_none() } else { p.0.is_none() }).count();
                ui.colored_label(pal.left, format!("Only on the left: {}", one(true)));
                ui.colored_label(pal.right, format!("Only on the right: {}", one(false)));
                if self.dirty() {
                    ui.colored_label(pal.dim, "(not saved)");
                }
            });
        });
        egui::CentralPanel::no_frame().show(ui, |ui| self.body(ui, pal));
        self.rules_window(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_cells_round_trip() {
        let t = "a,\"b, c\",\"say \"\"hi\"\"\"\r\n1,,\"two\nlines\"\r\n";
        let r = parse(t, ',');
        assert_eq!(r[0], ["a", "b, c", "say \"hi\""]);
        assert_eq!(r[1], ["1", "", "two\nlines"]);
        assert_eq!(write(&r, ','), t);
    }

    #[test]
    fn rows_meet_by_key_in_any_order() {
        let o = Opts { header: false, keys: [0].into(), minor: BTreeSet::new(), sorted: true, ignore_case: false, tolerance: 0.0 };
        let p = pair_rows(&parse("10,x\n2,y\n3,z\n", ','), &parse("2,y\n10,X\n4,w\n", ','), &o);
        assert_eq!(p, [(Some(1), Some(0)), (Some(2), None), (None, Some(2)), (Some(0), Some(1))]);
    }

    #[test]
    fn number_tolerance() {
        let mut o = Opts { header: false, keys: BTreeSet::new(), minor: BTreeSet::new(), sorted: true, ignore_case: false, tolerance: 0.0 };
        assert!(!cell_same("1.00", "1.01", &o));
        o.tolerance = 0.01;
        assert!(cell_same("1.00", "1.01", &o));
        assert!(!cell_same("abc", "abd", &o));
    }
}
