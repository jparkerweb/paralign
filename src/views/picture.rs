//! Two pictures and a map of the pixels that changed.

use super::{Cx, View, empty, group, pad, path_box};
use crate::store::Kind;
use crate::theme::{Icon, Pal, act, sep, toggle};
use egui::{Color32, ColorImage, Rect, Sense, Stroke, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2};
use std::path::PathBuf;

const TOLERANCE_DEFAULT: u8 = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Map,
    Blend,
    Slide,
}

#[derive(Default)]
struct Pic {
    path: PathBuf,
    size: [usize; 2],
    px: Vec<[u8; 4]>,
    tex: Option<TextureHandle>,
}

#[derive(Default, Debug, PartialEq)]
pub struct Tally {
    pub same: usize,
    pub close: usize,
    pub differ: usize,
    pub one_sided: usize,
}

pub struct PictureView {
    boxes: [String; 2],
    pics: [Pic; 2],
    errors: Vec<String>,
    tolerance: u8,
    mode: Mode,
    mix: f32,
    shift: [i32; 2],
    map: Option<TextureHandle>,
    map_size: [usize; 2],
    tally: Tally,
    stale: bool,
    zoom: Option<f32>,
    pan: Vec2,
}

/// The biggest gap between two pixels in any colour channel or transparency.
fn gap(a: [u8; 4], b: [u8; 4]) -> u8 {
    (0..4).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0)
}

/// `at` maps a spot in the shared canvas to a pixel, or None outside that picture.
fn compare(size: [usize; 2], tol: u8, at: impl Fn(usize, usize, usize) -> Option<[u8; 4]>, mut put: impl FnMut(u8, [u8; 4])) -> Tally {
    let mut t = Tally::default();
    for y in 0..size[1] {
        for x in 0..size[0] {
            let kind = match (at(0, x, y), at(1, x, y)) {
                (Some(a), Some(b)) if a == b || (a[3] == 0 && b[3] == 0) => {
                    t.same += 1;
                    0
                }
                (Some(a), Some(b)) if gap(a, b) <= tol => {
                    t.close += 1;
                    1
                }
                (Some(_), Some(_)) => {
                    t.differ += 1;
                    2
                }
                (Some(_), None) => {
                    t.one_sided += 1;
                    3
                }
                (None, Some(_)) => {
                    t.one_sided += 1;
                    4
                }
                _ => 5,
            };
            put(kind, at(0, x, y).or(at(1, x, y)).unwrap_or([0; 4]));
        }
    }
    t
}

impl PictureView {
    pub fn new(paths: Vec<PathBuf>) -> Self {
        let p = pad(paths, 2);
        let mut v = Self {
            boxes: [p[0].display().to_string(), p[1].display().to_string()],
            pics: Default::default(),
            errors: Vec::new(),
            tolerance: TOLERANCE_DEFAULT,
            mode: Mode::Map,
            mix: 0.5,
            shift: [0, 0],
            map: None,
            map_size: [0, 0],
            tally: Tally::default(),
            stale: true,
            zoom: None,
            pan: Vec2::ZERO,
        };
        v.load();
        v
    }

    fn load(&mut self) {
        self.errors.clear();
        for i in 0..2 {
            let p = PathBuf::from(self.boxes[i].trim().trim_matches('"'));
            self.pics[i] = Pic { path: p.clone(), ..Default::default() };
            if p.as_os_str().is_empty() {
                continue;
            }
            let read = image::ImageReader::open(&p).and_then(|r| r.with_guessed_format());
            match read.map_err(|e| e.to_string()).and_then(|r| r.decode().map_err(|e| e.to_string())) {
                Ok(img) => {
                    let img = img.to_rgba8();
                    self.pics[i].size = [img.width() as usize, img.height() as usize];
                    self.pics[i].px = img.pixels().map(|p| p.0).collect();
                }
                Err(e) => self.errors.push(format!("Couldn't open {}: {e}", p.display())),
            }
        }
        self.stale = true;
        self.zoom = None;
        self.pan = Vec2::ZERO;
    }

    fn refresh(&mut self, ctx: &egui::Context, pal: &Pal) {
        // A picture larger than the graphics card allows is shown smaller, but compared in full.
        let side = ctx.input(|i| i.max_texture_side).max(1024);
        let shrink = |size: [usize; 2], px: Vec<Color32>| -> ColorImage {
            let step = size[0].max(size[1]).div_ceil(side).max(1);
            if step == 1 {
                return ColorImage::new(size, px);
            }
            let to = [size[0].div_ceil(step), size[1].div_ceil(step)];
            let small = (0..to[0] * to[1]).map(|k| px[(k / to[0] * step) * size[0] + (k % to[0]) * step]).collect();
            ColorImage::new(to, small)
        };
        let opt = TextureOptions { magnification: egui::TextureFilter::Nearest, ..TextureOptions::LINEAR };
        for (i, p) in self.pics.iter_mut().enumerate() {
            if p.tex.is_none() && !p.px.is_empty() {
                let px = p.px.iter().map(|c| Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])).collect();
                p.tex = Some(ctx.load_texture(format!("pic{i}"), shrink(p.size, px), opt));
            }
        }
        if !self.stale {
            return;
        }
        self.stale = false;
        self.map = None;
        self.tally = Tally::default();
        if self.pics.iter().any(|p| p.px.is_empty()) {
            return;
        }
        let [a, b] = &self.pics;
        let [dx, dy] = self.shift;
        let size = [a.size[0].max(b.size[0].saturating_add_signed(dx as isize)), a.size[1].max(b.size[1].saturating_add_signed(dy as isize))];
        let at = |side: usize, x: usize, y: usize| {
            let p = &self.pics[side];
            let (x, y) = if side == 0 { (x, y) } else { (x.checked_add_signed(-dx as isize)?, y.checked_add_signed(-dy as isize)?) };
            (x < p.size[0] && y < p.size[1]).then(|| p.px[y * p.size[0] + x])
        };
        let mut px = Vec::with_capacity(size[0] * size[1]);
        let tally = compare(size, self.tolerance, at, |kind, c| {
            // Matching pixels fade to a pale ghost so the marked ones stand out.
            let grey = (c[0] as u32 * 3 + c[1] as u32 * 6 + c[2] as u32) / 10 * c[3] as u32 / 255;
            let ghost = if pal.dark { (24 + grey / 5) as u8 } else { (190 + grey / 4) as u8 };
            px.push(match kind {
                0 => Color32::from_gray(ghost),
                1 => pal.minor,
                2 => pal.diff,
                3 => pal.left,
                4 => pal.right,
                _ => Color32::TRANSPARENT,
            });
        });
        self.tally = tally;
        self.map_size = size;
        self.map = Some(ctx.load_texture("map", shrink(size, px), opt));
    }

    fn canvas(&mut self, ui: &mut Ui, pal: &Pal) {
        let full = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(full, Sense::click_and_drag());
        let gap = 8.0;
        let w = (full.width() - gap * 2.0) / 3.0;
        let pane = |i: usize| Rect::from_min_size(pos2(full.left() + i as f32 * (w + gap), full.top() + 22.0), vec2(w, full.height() - 22.0));
        let biggest = [0, 1].map(|k| self.pics.iter().map(|p| p.size[k]).max().unwrap_or(1).max(1) as f32);
        let fit = ((w - 8.0) / biggest[0]).min((full.height() - 30.0) / biggest[1]).clamp(0.001, 8.0);
        let mut z = self.zoom.unwrap_or(fit);
        if resp.dragged() && self.mode != Mode::Slide {
            self.pan += resp.drag_delta();
        }
        if resp.hovered() {
            let s = ui.input(|i| i.smooth_scroll_delta().y);
            if s != 0.0 {
                let hover = ui.input(|i| i.pointer.hover_pos()).unwrap_or(full.center());
                let c = (0..3).map(pane).find(|r| r.contains(hover)).unwrap_or(pane(0)).center();
                let new = (z * (s * 0.004).exp()).clamp(0.01, 64.0);
                self.pan = (hover - c) - ((hover - c) - self.pan) * (new / z);
                z = new;
                self.zoom = Some(z);
            }
        }
        if resp.double_clicked() {
            self.zoom = None;
            self.pan = Vec2::ZERO;
        }
        let place = |r: Rect, size: [usize; 2], off: [i32; 2]| {
            let origin = r.center() + self.pan - vec2(biggest[0], biggest[1]) * z / 2.0;
            Rect::from_min_size(origin + vec2(off[0] as f32, off[1] as f32) * z, vec2(size[0] as f32, size[1] as f32) * z)
        };
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let label = |i: usize, t: &str, col| {
            ui.painter().text(pos2(pane(i).left() + 2.0, full.top() + 10.0), egui::Align2::LEFT_CENTER, t, egui::FontId::proportional(13.0), col);
        };
        let third = match self.mode {
            Mode::Map => "What changed",
            Mode::Blend => "Both together",
            Mode::Slide => "Drag across to switch",
        };
        for (i, (name, col)) in [("Left", pal.left), (third, pal.text), ("Right", pal.right)].into_iter().enumerate() {
            label(i, name, col);
            let r = pane(i);
            let p = ui.painter_at(r);
            p.rect_filled(r, 2.0, pal.paper);
            checks(&p, r, pal);
            let draw = |k: usize, tint: Color32, clip: Rect| {
                if let Some(t) = &self.pics[k].tex {
                    let off = if k == 1 { self.shift } else { [0, 0] };
                    ui.painter_at(clip).image(t.id(), place(r, self.pics[k].size, off), uv, tint);
                }
            };
            match (i, self.mode) {
                (0, _) => draw(0, Color32::WHITE, r),
                (2, _) => draw(1, Color32::WHITE, r),
                (_, Mode::Map) => {
                    if let Some(t) = &self.map {
                        p.image(t.id(), place(r, self.map_size, [0, 0]), uv, Color32::WHITE);
                    }
                }
                (_, Mode::Blend) => {
                    draw(0, Color32::WHITE, r);
                    draw(1, Color32::WHITE.gamma_multiply(self.mix), r);
                }
                (_, Mode::Slide) => {
                    if resp.dragged() {
                        if let Some(q) = resp.interact_pointer_pos() {
                            self.mix = ((q.x - r.left()) / r.width()).clamp(0.0, 1.0);
                        }
                    }
                    let x = r.left() + r.width() * self.mix;
                    let draw = |k: usize, clip: Rect| {
                        if let Some(t) = &self.pics[k].tex {
                            let off = if k == 1 { self.shift } else { [0, 0] };
                            ui.painter_at(clip).image(t.id(), place(r, self.pics[k].size, off), uv, Color32::WHITE);
                        }
                    };
                    draw(0, Rect::from_min_max(r.min, pos2(x, r.bottom())));
                    draw(1, Rect::from_min_max(pos2(x, r.top()), r.max));
                    p.vline(x, r.y_range(), Stroke::new(2.0, pal.accent));
                }
            }
            p.rect_stroke(r, 2.0, Stroke::new(1.0, pal.line), egui::StrokeKind::Inside);
        }
    }
}

/// A faint chequered backing, so see-through pictures read as see-through.
fn checks(p: &egui::Painter, r: Rect, pal: &Pal) {
    let s = 14.0;
    let (nx, ny) = ((r.width() / s) as i32 + 1, (r.height() / s) as i32 + 1);
    for y in 0..ny {
        for x in (y % 2..nx).step_by(2) {
            p.rect_filled(Rect::from_min_size(r.min + vec2(x as f32, y as f32) * s, Vec2::splat(s)), 0.0, pal.gap);
        }
    }
}

impl View for PictureView {
    fn kind(&self) -> Kind {
        Kind::Picture
    }
    fn paths(&self) -> Vec<PathBuf> {
        self.pics.iter().map(|p| p.path.clone()).collect()
    }
    fn dropped(&mut self, paths: Vec<PathBuf>) {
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
            for (m, icon, name, tip) in [
                (Mode::Map, Icon::NotEqual, "Changes", "Mark the pixels that changed"),
                (Mode::Blend, Icon::Merge, "Blend", "Lay one picture over the other"),
                (Mode::Slide, Icon::Swap, "Slide", "Drag a divider between the two"),
            ] {
                if toggle(ui, pal, icon, name, tip, self.mode == m) {
                    self.mode = m;
                }
            }
            sep(ui, pal);
            if act(ui, pal, Icon::Zoom, "Fit", "Fit the pictures to the window (double-click)", true) {
                self.zoom = None;
                self.pan = Vec2::ZERO;
            }
            if act(ui, pal, Icon::Context, "Full size", "One picture pixel per screen pixel", true) {
                self.zoom = Some(1.0 / ui.ctx().pixels_per_point());
                self.pan = Vec2::ZERO;
            }
            if act(ui, pal, Icon::Refresh, "Reload", "Read both pictures again", true) {
                self.load();
            }
            if act(ui, pal, Icon::Swap, "Swap", "Swap the two sides", true) {
                self.boxes.swap(0, 1);
                self.pics.swap(0, 1);
                self.stale = true;
            }
            sep(ui, pal);
            if self.mode == Mode::Map {
                ui.label("Ignore gaps up to");
                self.stale |= ui.add(egui::Slider::new(&mut self.tolerance, 0..=255)).changed();
            } else {
                ui.label("Left");
                ui.add(egui::Slider::new(&mut self.mix, 0.0..=1.0).show_value(false));
                ui.label("Right");
            }
            sep(ui, pal);
            ui.label("Shift right picture");
            for (k, name) in [(0, "across "), (1, "down ")] {
                self.stale |= ui.add(egui::DragValue::new(&mut self.shift[k]).range(-4000..=4000).prefix(name)).changed();
            }
        });
        let w = (ui.available_width() - 6.0) / 2.0;
        let mut reload = false;
        ui.horizontal(|ui| {
            for (i, hint, col) in [(0, "Left picture", pal.left), (1, "Right picture", pal.right)] {
                reload |= path_box(ui, pal, &mut self.boxes[i], hint, false, w, col);
            }
        });
        if reload {
            self.load();
        }
        for e in &self.errors {
            ui.colored_label(pal.conflict, e);
        }
        if self.pics.iter().all(|p| p.path.as_os_str().is_empty()) {
            empty(ui, pal, Icon::Picture, "Choose two pictures to compare", "PNG, JPEG, GIF, BMP, WebP, ICO and TIFF all work.");
            return;
        }
        self.refresh(ui.ctx(), pal);
        egui::Panel::bottom("pic-status").show(ui, |ui| {
            ui.horizontal(|ui| {
                let t = &self.tally;
                if self.map.is_some() {
                    let all = (t.same + t.close + t.differ + t.one_sided).max(1);
                    if t.differ + t.one_sided + t.close == 0 {
                        ui.colored_label(pal.ok, "Every pixel matches");
                    } else {
                        ui.colored_label(pal.diff, format!("{} pixels differ ({:.2}%)", group(t.differ as u64), t.differ as f64 * 100.0 / all as f64));
                        ui.colored_label(pal.minor, format!("{} are close enough", group(t.close as u64)));
                        ui.colored_label(pal.right, format!("{} only in one picture", group(t.one_sided as u64)));
                    }
                }
                let [a, b] = &self.pics;
                ui.colored_label(pal.dim, format!("Left {} x {}, right {} x {}", a.size[0], a.size[1], b.size[0], b.size[1]));
            });
        });
        egui::CentralPanel::no_frame().show(ui, |ui| self.canvas(ui, pal));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_are_sorted_by_how_much_they_changed() {
        let a = [[0, 0, 0, 255], [100, 100, 100, 255], [200, 0, 0, 255]];
        let b = [[0, 0, 0, 255], [110, 100, 100, 255]];
        let b2 = [b[0], b[1], [0, 0, 0, 255]];
        let at = |s: usize, x: usize, _: usize| if s == 0 { a.get(x).copied() } else { b2.get(x).copied() };
        assert_eq!(compare([3, 1], 16, at, |_, _| {}), Tally { same: 1, close: 1, differ: 1, one_sided: 0 });
        let at = |s: usize, x: usize, _: usize| if s == 0 { a.get(x).copied() } else { b.get(x).copied() };
        assert_eq!(compare([3, 1], 5, at, |_, _| {}), Tally { same: 1, close: 0, differ: 1, one_sided: 1 });
    }
}
