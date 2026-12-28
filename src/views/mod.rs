//! What every comparison tab has in common.

pub mod about;
pub mod folders;
pub mod hex;
pub mod merge;
pub mod picture;
#[cfg(test)]
mod screen_tests;
pub mod table;
pub mod text;
pub mod update;

use crate::store::{Kind, Session};
use crate::theme::{Icon, Pal, mini};
use egui::{Color32, Rect, Ui, vec2};
use std::path::{Path, PathBuf};

/// What a tab can ask the main window for.
pub struct Cx<'a> {
    pub pal: &'a Pal,
    pub open: Vec<(Kind, Vec<PathBuf>)>,
    pub note: Option<String>,
}

impl Cx<'_> {
    pub fn say(&mut self, s: impl Into<String>) {
        self.note = Some(s.into());
    }
}

pub trait View {
    fn kind(&self) -> Kind;
    fn paths(&self) -> Vec<PathBuf>;
    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx);
    fn dirty(&self) -> bool {
        false
    }
    fn save(&mut self) -> Result<(), String> {
        Ok(())
    }
    /// Starts with these rows selected, for pictures of the screen.
    fn select_rows(&mut self, _from: usize, _to: usize, _chars: Option<(usize, usize)>) {}
    /// Starts with this line-up, for pictures of the screen.
    fn start_line_up(&mut self, _name: &str) {}
    /// Files dropped on the window.
    fn dropped(&mut self, paths: Vec<PathBuf>);

    fn title(&self) -> String {
        let names: Vec<String> = self.paths().iter().filter(|p| !p.as_os_str().is_empty()).map(|p| file_name(p)).collect();
        match names.as_slice() {
            [] => self.kind().label().to_owned(),
            [a] => a.clone(),
            [a, rest @ ..] if rest.iter().all(|b| b == a) => a.clone(),
            [a, b, ..] => format!("{a} | {b}"),
        }
    }
    fn session(&self) -> Session {
        Session { name: self.title(), kind: self.kind(), paths: self.paths() }
    }
}

pub fn make(kind: Kind, paths: Vec<PathBuf>) -> Box<dyn View> {
    match kind {
        Kind::Folder => Box::new(folders::FolderView::new(paths)),
        Kind::Text => Box::new(text::TextView::new(paths)),
        Kind::Merge => Box::new(merge::MergeView::new(paths)),
        Kind::Table => Box::new(table::TableView::new(paths)),
        Kind::Hex => Box::new(hex::HexView::new(paths)),
        Kind::Picture => Box::new(picture::PictureView::new(paths)),
    }
}

pub fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())
}

pub fn pad(mut p: Vec<PathBuf>, n: usize) -> Vec<PathBuf> {
    p.resize(n, PathBuf::new());
    p
}

/// A path box with a browse button. True when a new path was chosen.
pub fn path_box(ui: &mut Ui, pal: &Pal, text: &mut String, hint: &str, folder: bool, width: f32, col: Color32) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let (r, _) = ui.allocate_exact_size(vec2(4.0, 24.0), egui::Sense::hover());
        ui.painter().rect_filled(r, 2.0, col);
        let w = (width - 4.0 - 26.0 - 8.0).max(60.0);
        let e = ui.add_sized([w, 24.0], egui::TextEdit::singleline(text).hint_text(hint).align(egui::Align2::LEFT_CENTER));
        changed |= e.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if mini(ui, pal, Icon::Open, if folder { "Choose a folder" } else { "Choose a file" }).clicked() {
            let mut d = rfd::FileDialog::new();
            let now = PathBuf::from(text.as_str());
            let start = if now.is_dir() { Some(now.as_path()) } else { now.parent() };
            if let Some(s) = start.filter(|s| s.is_dir()) {
                d = d.set_directory(s);
            }
            let picked = if folder { d.pick_folder() } else { d.pick_file() };
            if let Some(p) = picked {
                *text = p.display().to_string();
                changed = true;
            }
        }
    });
    changed
}

/// A friendly message in the middle of an empty tab.
pub fn empty(ui: &mut Ui, pal: &Pal, icon: Icon, title: &str, body: &str) {
    let r = ui.available_rect_before_wrap();
    let c = r.center() - vec2(0.0, 40.0);
    crate::theme::draw_icon(ui.painter(), Rect::from_center_size(c, vec2(46.0, 46.0)), icon, pal.dim, pal);
    let p = ui.painter();
    p.text(c + vec2(0.0, 46.0), egui::Align2::CENTER_CENTER, title, egui::FontId::proportional(18.0), pal.text);
    p.text(c + vec2(0.0, 72.0), egui::Align2::CENTER_CENTER, body, egui::FontId::proportional(13.0), pal.dim);
    ui.allocate_rect(r, egui::Sense::hover());
}

pub fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", group(n as u64), if n == 1 { one } else { many })
}

pub fn group(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The strip beside a comparison that shows where the differences are. Returns a clicked spot, 0 to 1.
pub fn overview(ui: &mut Ui, pal: &Pal, rect: Rect, marks: &[(f32, f32, Color32)], window: (f32, f32)) -> Option<f32> {
    let resp = ui.interact(rect, ui.scope_id().with("overview"), egui::Sense::click_and_drag());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 0.0, pal.panel);
    let y = |t: f32| rect.top() + t * rect.height();
    for &(a, b, c) in marks {
        let r = Rect::from_min_max(egui::pos2(rect.left() + 3.0, y(a)), egui::pos2(rect.right() - 3.0, y(b).max(y(a) + 2.0)));
        p.rect_filled(r, 0.0, c);
    }
    let w = Rect::from_min_max(egui::pos2(rect.left(), y(window.0)), egui::pos2(rect.right(), y(window.1.min(1.0))));
    p.rect_stroke(w.shrink(0.5), 1.0, egui::Stroke::new(1.0, pal.text), egui::StrokeKind::Inside);
    p.vline(rect.right() - 0.5, rect.y_range(), egui::Stroke::new(1.0, pal.line));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .interact_pointer_pos()
        .map(|q| ((q.y - rect.top()) / rect.height()).clamp(0.0, 1.0))
}
