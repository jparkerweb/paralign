//! Two files compared byte by byte.

use super::{Cx, View, empty, group, overview, pad, path_box, plural};
use crate::align::myers;
use crate::store::Kind;
use crate::theme::{Icon, Pal, act, sep, toggle};
use egui::{Align2, Color32, FontId, Key, Modifiers, Rect, Sense, Stroke, Ui, pos2, vec2};
use std::path::PathBuf;

const PER_ROW: usize = 16;
const ROW_H: f32 = 19.0;
const MAX_BYTES: u64 = 64 << 20;
const NONE: u32 = u32::MAX;

#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    Off,
    Fast,
    Complete,
}

/// Pairs up bytes. `NONE` marks a gap on one side.
fn line_up(a: &[u8], b: &[u8], limit: usize) -> Vec<(u32, u32)> {
    let mut out = Vec::with_capacity(a.len().max(b.len()));
    const BLOCK: usize = 32 * 1024;
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            out.push((i as u32, j as u32));
            i += 1;
            j += 1;
            continue;
        }
        let (ea, eb) = ((i + BLOCK).min(a.len()), (j + BLOCK).min(b.len()));
        let found = myers(&a[i..ea], &b[j..eb], limit);
        // Only settled matches are used, so the next block can start on a good footing.
        let whole = ea == a.len() && eb == b.len();
        let take = if whole { found.len() } else { found.len() / 2 };
        if take == 0 {
            let n = if whole { BLOCK } else { 256 };
            for _ in 0..n {
                if i < a.len() && j < b.len() {
                    out.push((i as u32, j as u32));
                    i += 1;
                    j += 1;
                }
            }
            continue;
        }
        let (si, sj) = (i, j);
        for &(x, y) in &found[..take] {
            let (x, y) = (si + x, sj + y);
            // Changed bytes sit across from each other, then the rest are gaps.
            while i < x && j < y {
                out.push((i as u32, j as u32));
                i += 1;
                j += 1;
            }
            out.extend((i..x).map(|k| (k as u32, NONE)));
            out.extend((j..y).map(|k| (NONE, k as u32)));
            out.push((x as u32, y as u32));
            (i, j) = (x + 1, y + 1);
        }
    }
    out.extend((i..a.len()).map(|k| (k as u32, NONE)));
    out.extend((j..b.len()).map(|k| (NONE, k as u32)));
    out
}

pub struct HexView {
    boxes: [String; 2],
    paths: [PathBuf; 2],
    data: [Vec<u8>; 2],
    errors: Vec<String>,
    how: How,
    cells: Vec<(u32, u32)>,
    rows: Vec<usize>,
    diff_rows: Vec<bool>,
    only_diffs: bool,
    differing: usize,
    cur: usize,
    scroll_to: Option<f32>,
    top: f32,
    view_h: f32,
    goto: String,
}

impl HexView {
    pub fn new(paths: Vec<PathBuf>) -> Self {
        let p = pad(paths, 2);
        let mut v = Self {
            boxes: [p[0].display().to_string(), p[1].display().to_string()],
            paths: Default::default(),
            data: Default::default(),
            errors: Vec::new(),
            how: How::Off,
            cells: Vec::new(),
            rows: Vec::new(),
            diff_rows: Vec::new(),
            only_diffs: false,
            differing: 0,
            cur: 0,
            scroll_to: None,
            top: 0.0,
            view_h: 400.0,
            goto: String::new(),
        };
        v.load();
        v
    }

    fn load(&mut self) {
        self.errors.clear();
        for i in 0..2 {
            let p = PathBuf::from(self.boxes[i].trim().trim_matches('"'));
            self.paths[i] = p.clone();
            self.data[i].clear();
            if p.as_os_str().is_empty() {
                continue;
            }
            match std::fs::metadata(&p) {
                Ok(m) if m.len() > MAX_BYTES => self.errors.push(format!("{} is over 64 MB, which is too big for this view.", p.display())),
                _ => match std::fs::read(&p) {
                    Ok(d) => self.data[i] = d,
                    Err(e) => self.errors.push(format!("Couldn't open {}: {e}", p.display())),
                },
            }
        }
        self.rebuild();
    }

    fn differs(&self, c: (u32, u32)) -> bool {
        c.0 == NONE || c.1 == NONE || self.data[0][c.0 as usize] != self.data[1][c.1 as usize]
    }

    fn rebuild(&mut self) {
        let [a, b] = &self.data;
        self.cells = match self.how {
            How::Off => (0..a.len().max(b.len())).map(|k| (if k < a.len() { k as u32 } else { NONE }, if k < b.len() { k as u32 } else { NONE })).collect(),
            How::Fast => line_up(a, b, 256),
            How::Complete => line_up(a, b, 2048),
        };
        self.differing = self.cells.iter().filter(|c| self.differs(**c)).count();
        self.diff_rows = self.cells.chunks(PER_ROW).map(|r| r.iter().any(|c| self.differs(*c))).collect();
        self.filter();
        self.cur = self.diff_rows.iter().position(|d| *d).unwrap_or(0);
    }

    fn filter(&mut self) {
        self.rows = (0..self.diff_rows.len()).filter(|&i| !self.only_diffs || self.diff_rows[i]).collect();
    }

    fn go(&mut self, row: usize) {
        self.cur = row;
        let at = self.rows.partition_point(|&r| r < row) as f32 * ROW_H;
        self.scroll_to = Some((at - self.view_h * 0.35).max(0.0));
    }

    fn jump(&mut self, next: bool, cx: &mut Cx) {
        // Step over the rest of the run of differing rows the cursor is in.
        let d = &self.diff_rows;
        let starts = |i: &usize| d[*i] && (*i == 0 || !d[*i - 1]);
        let hit = if next { (self.cur + 1..d.len()).find(starts) } else { (0..self.cur.min(d.len())).rev().find(starts) };
        match hit {
            Some(r) => self.go(r),
            None => cx.say(if next { "No more differences below." } else { "No more differences above." }),
        }
    }
}

impl View for HexView {
    fn kind(&self) -> Kind {
        Kind::Hex
    }
    fn paths(&self) -> Vec<PathBuf> {
        self.paths.to_vec()
    }
    fn dropped(&mut self, paths: Vec<PathBuf>) {
        let start = if paths.len() == 1 && !self.boxes[0].is_empty() { 1 } else { 0 };
        for (k, p) in paths.into_iter().take(2).enumerate() {
            self.boxes[(start + k) % 2] = p.display().to_string();
        }
        self.load();
    }
    fn start_line_up(&mut self, name: &str) {
        self.how = match name {
            "by-position" => How::Off,
            "quick" => How::Fast,
            "thorough" => How::Complete,
            _ => return,
        };
        self.rebuild();
    }

    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let pal: &Pal = cx.pal;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (on, icon, name, tip) in [(false, Icon::All, "All", "Show every row"), (true, Icon::NotEqual, "Changed", "Show only rows that differ")] {
                if toggle(ui, pal, icon, name, tip, self.only_diffs == on) {
                    self.only_diffs = on;
                    self.filter();
                    let c = self.cur;
                    self.go(c);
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
            ui.label("Line up:");
            let before = self.how;
            for (h, name, tip) in [
                (How::Off, "By position", "Byte 100 is always next to byte 100"),
                (How::Fast, "Quick", "Finds small inserted or removed parts"),
                (How::Complete, "Thorough", "Looks harder, and takes longer"),
            ] {
                ui.selectable_value(&mut self.how, h, name).on_hover_text(tip);
            }
            if self.how != before {
                self.rebuild();
            }
            sep(ui, pal);
            if act(ui, pal, Icon::Refresh, "Reload", "Read both files again", true) {
                self.load();
            }
            if act(ui, pal, Icon::Swap, "Swap", "Swap the two sides", true) {
                self.boxes.swap(0, 1);
                self.load();
            }
            let e = ui.add(egui::TextEdit::singleline(&mut self.goto).hint_text("Go to, like 1F0").desired_width(110.0));
            if e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                match usize::from_str_radix(self.goto.trim().trim_start_matches("0x"), 16) {
                    Ok(n) if n < self.data[0].len().max(self.data[1].len()) => {
                        let at = self.cells.iter().position(|c| c.0 as usize == n || (c.0 == NONE && c.1 as usize == n)).unwrap_or(n);
                        self.go(at / PER_ROW);
                    }
                    _ => cx.say("That position isn't in these files."),
                }
            }
        });
        let w = (ui.available_width() - 24.0) / 2.0;
        let mut reload = false;
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            for (i, hint, col) in [(0, "Left file", pal.left), (1, "Right file", pal.right)] {
                reload |= path_box(ui, pal, &mut self.boxes[i], hint, false, w, col);
            }
        });
        if reload {
            self.load();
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
        if self.paths.iter().all(|p| p.as_os_str().is_empty()) {
            empty(ui, pal, Icon::Hex, "Choose two files to compare", "Any kind of file works here.");
            return;
        }
        egui::Panel::bottom("hex-status").show(ui, |ui| {
            ui.horizontal(|ui| {
                if self.differing == 0 && self.errors.is_empty() {
                    ui.colored_label(pal.ok, "Every byte matches");
                } else {
                    ui.colored_label(pal.diff, format!("{} differ", plural(self.differing, "byte", "bytes")));
                }
                ui.colored_label(pal.dim, format!("Left {} bytes, right {} bytes", group(self.data[0].len() as u64), group(self.data[1].len() as u64)));
            });
        });
        egui::CentralPanel::no_frame().show(ui, |ui| {
            let full = ui.available_rect_before_wrap();
            let map = Rect::from_min_max(full.min, pos2(full.left() + 18.0, full.bottom()));
            let area = Rect::from_min_max(pos2(map.right(), full.top()), full.max);
            let n = self.rows.len().max(1) as f32;
            // One mark per pixel at most, however long the file is.
            let steps = (map.height() as usize).clamp(1, 4000);
            let per = (self.rows.len() / steps).max(1);
            let marks: Vec<_> = self
                .rows
                .chunks(per)
                .enumerate()
                .filter(|(_, c)| c.iter().any(|&r| self.diff_rows[r]))
                .map(|(i, c)| ((i * per) as f32 / n, (i * per + c.len()) as f32 / n, pal.diff))
                .collect();
            let total = n * ROW_H;
            let span = total.max(self.view_h);
            if let Some(t) = overview(ui, pal, map, &marks, (self.top / span, (self.top + self.view_h) / span)) {
                self.scroll_to = Some((t * total - self.view_h / 2.0).max(0.0));
            }
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
            child.painter().rect_filled(area, 0.0, pal.paper);
            child.spacing_mut().item_spacing.y = 0.0;
            let mut sc = egui::ScrollArea::vertical().auto_shrink(false).id_salt("bytes");
            if let Some(y) = self.scroll_to.take() {
                sc = sc.vertical_scroll_offset(y);
            }
            let out = sc.show_rows(&mut child, ROW_H, self.rows.len(), |ui, range| {
                for v in range {
                    let row = self.rows[v];
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                    if resp.clicked() {
                        self.cur = row;
                    }
                    let cells = &self.cells[row * PER_ROW..((row + 1) * PER_ROW).min(self.cells.len())];
                    let half = (r.width() / 2.0).floor();
                    // Fit the address, 16 pairs of digits and 16 letters into each half.
                    let cw = ((half - 24.0) / (9.0 + 3.0 * 16.5 + 17.0)).min(7.4);
                    let f = FontId::monospace(cw / 0.55);
                    if row == self.cur {
                        ui.painter().rect_filled(r, 0.0, pal.select.gamma_multiply(0.6));
                    }
                    for side in 0..2 {
                        let x0 = r.left() + side as f32 * half + 8.0;
                        let p = ui.painter_at(Rect::from_min_size(pos2(r.left() + side as f32 * half, r.top()), vec2(half, ROW_H)));
                        let get = |c: &(u32, u32)| if side == 0 { c.0 } else { c.1 };
                        let y = r.center().y;
                        if let Some(at) = cells.iter().map(get).find(|k| *k != NONE) {
                            p.text(pos2(x0, y), Align2::LEFT_CENTER, format!("{at:08X}"), f.clone(), pal.dim);
                        }
                        for (k, c) in cells.iter().enumerate() {
                            let x = x0 + cw * (10.0 + 3.0 * k as f32 + if k >= 8 { 1.0 } else { 0.0 });
                            let tx = x0 + cw * (10.0 + 3.0 * 16.0 + 2.0 + k as f32);
                            let other = if side == 0 { c.1 } else { c.0 };
                            let one = if side == 0 { (pal.left, pal.left_bg) } else { (pal.right, pal.right_bg) };
                            if get(c) == NONE {
                                p.rect_filled(Rect::from_min_size(pos2(x - 1.0, r.top()), vec2(cw * 3.0, ROW_H)), 0.0, pal.gap);
                                continue;
                            }
                            let (col, bg) = if other == NONE {
                                one
                            } else if self.differs(*c) {
                                (pal.diff, pal.diff_bg)
                            } else {
                                (pal.text, Color32::TRANSPARENT)
                            };
                            let b = self.data[side][get(c) as usize];
                            p.rect_filled(Rect::from_min_size(pos2(x - cw * 0.5, r.top()), vec2(cw * 3.0, ROW_H)), 0.0, bg);
                            p.text(pos2(x, y), Align2::LEFT_CENTER, format!("{b:02X}"), f.clone(), col);
                            let ch = if (0x20..0x7F).contains(&b) { b as char } else { '.' };
                            p.text(pos2(tx, y), Align2::LEFT_CENTER, ch, f.clone(), if ch == '.' && b != b'.' { pal.dim } else { col });
                        }
                    }
                    ui.painter().vline(r.left() + half, r.y_range(), Stroke::new(1.0, pal.line));
                }
            });
            self.top = out.state.clamped_offset().y;
            self.view_h = out.inner_rect.height();
            ui.allocate_rect(full, Sense::hover());
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inserted_bytes_leave_a_gap() {
        let a: Vec<u8> = (0..5000u32).map(|x| (x * 7 % 251) as u8).collect();
        let mut b = a.clone();
        b.splice(100..100, [1, 2, 3]);
        let c = line_up(&a, &b, 256);
        assert_eq!(c.iter().filter(|c| c.0 == NONE).count(), 3);
        assert_eq!(c.iter().filter(|c| c.1 == NONE).count(), 0);
    }

    #[test]
    fn every_byte_is_kept_in_order() {
        let a: Vec<u8> = (0..70_000u32).map(|x| (x.wrapping_mul(2654435761) >> 13) as u8).collect();
        let mut b: Vec<u8> = (0..60_000u32).map(|x| (x.wrapping_mul(40503) >> 7) as u8).collect();
        b.extend(&a[100..9000]);
        let c = line_up(&a, &b, 256);
        assert!(c.iter().filter(|c| c.0 != NONE).map(|c| c.0).eq(0..a.len() as u32));
        assert!(c.iter().filter(|c| c.1 != NONE).map(|c| c.1).eq(0..b.len() as u32));
    }

    #[test]
    fn starts_on_a_given_line_up() {
        let samples = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("samples");
        let mut v = HexView::new(vec![samples.join("before/data.bin"), samples.join("after/data.bin")]);
        assert!(v.errors.is_empty() && v.how == How::Off);
        let by_position = v.differing;
        v.start_line_up("quick");
        assert!(v.how == How::Fast && v.differing < by_position);
        v.start_line_up("sideways");
        assert!(v.how == How::Fast);
        v.start_line_up("thorough");
        assert!(v.how == How::Complete);
        v.start_line_up("by-position");
        assert!(v.how == How::Off && v.differing == by_position);
    }
}
