//! Paralign's colours, fonts and hand-drawn icons.

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Pal {
    pub dark: bool,
    pub bg: Color32,
    pub panel: Color32,
    pub bar: Color32,
    pub bar_text: Color32,
    pub paper: Color32,
    pub line: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    /// Only on the left, and "left is newer".
    pub left: Color32,
    pub left_bg: Color32,
    /// Only on the right, and "right is newer".
    pub right: Color32,
    pub right_bg: Color32,
    /// Changed on both sides.
    pub diff: Color32,
    pub diff_bg: Color32,
    pub diff_strong: Color32,
    /// Differences that don't matter.
    pub minor: Color32,
    pub minor_bg: Color32,
    pub gap: Color32,
    pub select: Color32,
    pub ok: Color32,
    pub conflict: Color32,
    pub conflict_bg: Color32,
}

const fn c(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

impl Pal {
    pub fn get(dark: bool) -> Self {
        if dark {
            Self {
                dark,
                bg: c(27, 30, 36),
                panel: c(35, 39, 47),
                bar: c(20, 23, 29),
                bar_text: c(222, 226, 232),
                paper: c(24, 27, 32),
                line: c(56, 62, 73),
                text: c(221, 225, 231),
                dim: c(143, 152, 165),
                accent: c(94, 196, 170),
                accent_soft: c(38, 66, 62),
                left: c(92, 200, 190),
                left_bg: c(25, 58, 57),
                right: c(240, 178, 88),
                right_bg: c(66, 50, 25),
                diff: c(214, 150, 232),
                diff_bg: c(56, 40, 64),
                diff_strong: c(112, 66, 130),
                minor: c(132, 158, 196),
                minor_bg: c(36, 45, 59),
                gap: c(33, 36, 43),
                select: c(58, 84, 110),
                ok: c(112, 196, 128),
                conflict: c(244, 126, 116),
                conflict_bg: c(74, 36, 35),
            }
        } else {
            Self {
                dark,
                bg: c(240, 241, 238),
                panel: c(249, 249, 247),
                bar: c(36, 52, 64),
                bar_text: c(238, 242, 243),
                paper: c(255, 255, 255),
                line: c(214, 217, 212),
                text: c(36, 42, 47),
                dim: c(112, 121, 127),
                accent: c(20, 122, 107),
                accent_soft: c(217, 238, 232),
                left: c(0, 118, 118),
                left_bg: c(214, 240, 238),
                right: c(168, 96, 8),
                right_bg: c(253, 236, 207),
                diff: c(132, 52, 156),
                diff_bg: c(246, 233, 250),
                diff_strong: c(225, 188, 237),
                minor: c(74, 104, 148),
                minor_bg: c(231, 238, 248),
                gap: c(243, 244, 241),
                select: c(194, 218, 238),
                ok: c(42, 132, 66),
                conflict: c(188, 44, 36),
                conflict_bg: c(253, 226, 222),
            }
        }
    }

    pub fn apply(&self, ctx: &egui::Context) {
        let mut v = if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.panel_fill = self.bg;
        v.window_fill = self.panel;
        v.extreme_bg_color = self.paper;
        v.faint_bg_color = self.gap;
        v.override_text_color = Some(self.text);
        v.selection.bg_fill = self.select;
        v.selection.stroke = Stroke::new(1.0, self.text);
        v.hyperlink_color = self.accent;
        v.window_stroke = Stroke::new(1.0, self.line);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, self.line);
        v.widgets.inactive.weak_bg_fill = self.panel;
        v.widgets.inactive.bg_fill = self.panel;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, self.line);
        v.widgets.hovered.weak_bg_fill = self.accent_soft;
        v.widgets.hovered.bg_fill = self.accent_soft;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, self.accent);
        v.widgets.active.weak_bg_fill = self.accent_soft;
        v.widgets.active.bg_stroke = Stroke::new(1.0, self.accent);
        v.widgets.open.weak_bg_fill = self.accent_soft;
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = CornerRadius::same(4);
            w.expansion = 0.0;
        }
        ctx.set_theme(if self.dark { egui::Theme::Dark } else { egui::Theme::Light });
        ctx.all_styles_mut(|s| {
            s.visuals = v.clone();
            s.spacing.item_spacing = vec2(6.0, 5.0);
            s.spacing.button_padding = vec2(8.0, 3.0);
            s.spacing.interact_size.y = 24.0;
            s.spacing.scroll = egui::style::ScrollStyle::solid();
            s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(13.5));
            s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(13.5));
            s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(11.5));
            s.text_styles.insert(egui::TextStyle::Heading, FontId::proportional(20.0));
            s.text_styles.insert(egui::TextStyle::Monospace, FontId::monospace(13.0));
        });
    }
}

/// Uses the system's own fonts when they're there, so other scripts show too.
pub fn install_fonts(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    let mut add = |name: &str, path: &str, fam: FontFamily, first: bool| {
        if let Ok(bytes) = std::fs::read(path) {
            f.font_data.insert(name.into(), Arc::new(FontData::from_owned(bytes)));
            let list = f.families.entry(fam).or_default();
            if first { list.insert(0, name.into()) } else { list.push(name.into()) }
        }
    };
    add("ui", "C:/Windows/Fonts/segoeui.ttf", FontFamily::Proportional, true);
    add("mono", "C:/Windows/Fonts/consola.ttf", FontFamily::Monospace, true);
    ctx.set_fonts(f);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Logo,
    Folder,
    Text,
    Merge,
    Table,
    Hex,
    Picture,
    Home,
    ToRight,
    ToLeft,
    Up,
    Down,
    Refresh,
    Swap,
    Save,
    Undo,
    Redo,
    Rules,
    Filter,
    Sync,
    Open,
    Expand,
    Collapse,
    Close,
    All,
    NotEqual,
    Equal,
    Context,
    Minor,
    Trash,
    Report,
    Zoom,
}

pub fn draw_icon(p: &egui::Painter, r: Rect, icon: Icon, col: Color32, pal: &Pal) {
    let s = r.width().min(r.height()) / 16.0;
    let o = r.center() - vec2(8.0, 8.0) * s;
    let at = |x: f32, y: f32| -> Pos2 { pos2(o.x + x * s, o.y + y * s) };
    let st = Stroke::new((1.4 * s).max(1.2), col);
    let line = |pts: &[(f32, f32)]| {
        p.line(pts.iter().map(|&(x, y)| at(x, y)).collect(), st);
    };
    let boxed = |x0: f32, y0: f32, x1: f32, y1: f32, fill: Color32| {
        p.rect(Rect::from_min_max(at(x0, y0), at(x1, y1)), CornerRadius::same(1), fill, st, StrokeKind::Middle);
    };
    let none = Color32::TRANSPARENT;
    match icon {
        Icon::Logo => {
            // Two offset sheets joined by a bar: Paralign's own mark.
            p.rect_filled(Rect::from_min_max(at(1.0, 1.0), at(6.6, 12.0)), 2.0 * s, pal.left);
            p.rect_filled(Rect::from_min_max(at(9.4, 4.0), at(15.0, 15.0)), 2.0 * s, pal.right);
            p.rect_filled(Rect::from_min_max(at(4.0, 7.0), at(12.0, 9.0)), 1.0 * s, col);
        }
        Icon::Folder => {
            line(&[(1.5, 13.0), (1.5, 3.5), (6.0, 3.5), (7.5, 5.5), (14.5, 5.5), (14.5, 13.0), (1.5, 13.0)]);
        }
        Icon::Text => {
            boxed(2.5, 1.5, 13.5, 14.5, none);
            for (y, x) in [(5.0, 11.0), (8.0, 9.0), (11.0, 11.0)] {
                line(&[(5.0, y), (x, y)]);
            }
        }
        Icon::Merge => {
            line(&[(3.0, 2.0), (3.0, 5.0), (8.0, 9.0), (8.0, 14.0)]);
            line(&[(13.0, 2.0), (13.0, 5.0), (8.0, 9.0)]);
            line(&[(5.5, 11.5), (8.0, 14.0), (10.5, 11.5)]);
        }
        Icon::Table => {
            boxed(1.5, 2.5, 14.5, 13.5, none);
            line(&[(1.5, 6.0), (14.5, 6.0)]);
            line(&[(1.5, 9.8), (14.5, 9.8)]);
            line(&[(6.0, 2.5), (6.0, 13.5)]);
        }
        Icon::Hex => {
            line(&[(8.0, 1.5), (13.6, 4.8), (13.6, 11.2), (8.0, 14.5), (2.4, 11.2), (2.4, 4.8), (8.0, 1.5)]);
            p.circle_filled(at(8.0, 8.0), 1.8 * s, col);
        }
        Icon::Picture => {
            boxed(1.5, 2.5, 14.5, 13.5, none);
            line(&[(2.0, 12.0), (6.0, 7.5), (9.0, 10.5), (11.0, 8.5), (14.0, 11.5)]);
            p.circle_filled(at(11.0, 5.5), 1.2 * s, col);
        }
        Icon::Home => {
            line(&[(1.5, 8.0), (8.0, 2.0), (14.5, 8.0)]);
            line(&[(3.5, 7.0), (3.5, 13.5), (12.5, 13.5), (12.5, 7.0)]);
        }
        Icon::ToRight => {
            line(&[(2.0, 8.0), (13.5, 8.0)]);
            line(&[(9.0, 3.5), (13.5, 8.0), (9.0, 12.5)]);
        }
        Icon::ToLeft => {
            line(&[(14.0, 8.0), (2.5, 8.0)]);
            line(&[(7.0, 3.5), (2.5, 8.0), (7.0, 12.5)]);
        }
        Icon::Up => {
            line(&[(3.5, 7.5), (8.0, 3.0), (12.5, 7.5)]);
            line(&[(8.0, 3.0), (8.0, 13.5)]);
        }
        Icon::Down => {
            line(&[(3.5, 8.5), (8.0, 13.0), (12.5, 8.5)]);
            line(&[(8.0, 13.0), (8.0, 2.5)]);
        }
        Icon::Refresh => {
            let pts: Vec<_> = (0..=20).map(|k| {
                let a = 0.6 + k as f32 / 20.0 * 5.0;
                (8.0 + 5.5 * a.cos(), 8.0 + 5.5 * a.sin())
            }).collect();
            line(&pts);
            line(&[(9.6, 1.0), (12.6, 4.0), (8.8, 5.6)]);
        }
        Icon::Swap => {
            line(&[(2.0, 5.0), (13.5, 5.0), (10.8, 2.3)]);
            line(&[(14.0, 11.0), (2.5, 11.0), (5.2, 13.7)]);
        }
        Icon::Save => {
            boxed(2.0, 2.0, 14.0, 14.0, none);
            line(&[(5.0, 2.0), (5.0, 6.0), (11.0, 6.0), (11.0, 2.0)]);
            line(&[(5.0, 14.0), (5.0, 9.5), (11.0, 9.5), (11.0, 14.0)]);
        }
        Icon::Undo => {
            line(&[(5.5, 3.0), (2.0, 6.5), (5.5, 10.0)]);
            line(&[(2.0, 6.5), (10.0, 6.5), (13.5, 9.0), (13.0, 12.5), (9.0, 13.5)]);
        }
        Icon::Redo => {
            line(&[(10.5, 3.0), (14.0, 6.5), (10.5, 10.0)]);
            line(&[(14.0, 6.5), (6.0, 6.5), (2.5, 9.0), (3.0, 12.5), (7.0, 13.5)]);
        }
        Icon::Rules => {
            for (y, x) in [(4.0, 10.5), (8.0, 5.5), (12.0, 9.0)] {
                line(&[(2.0, y), (14.0, y)]);
                p.circle_filled(at(x, y), 2.0 * s, col);
            }
        }
        Icon::Filter => line(&[(2.0, 3.0), (14.0, 3.0), (9.5, 8.5), (9.5, 13.5), (6.5, 12.0), (6.5, 8.5), (2.0, 3.0)]),
        Icon::Sync => {
            line(&[(8.0, 2.0), (4.5, 5.0), (8.0, 8.0)]);
            line(&[(4.5, 5.0), (12.5, 5.0)]);
            line(&[(8.0, 8.0), (11.5, 11.0), (8.0, 14.0)]);
            line(&[(11.5, 11.0), (3.5, 11.0)]);
        }
        Icon::Open => {
            line(&[(1.5, 13.0), (1.5, 3.5), (6.0, 3.5), (7.5, 5.5), (12.5, 5.5), (12.5, 8.0)]);
            line(&[(1.5, 13.0), (4.0, 8.0), (15.0, 8.0), (12.5, 13.0), (1.5, 13.0)]);
        }
        Icon::Expand | Icon::Collapse => {
            boxed(2.5, 2.5, 13.5, 13.5, none);
            line(&[(5.0, 8.0), (11.0, 8.0)]);
            if icon == Icon::Expand {
                line(&[(8.0, 5.0), (8.0, 11.0)]);
            }
        }
        Icon::Close => {
            line(&[(4.0, 4.0), (12.0, 12.0)]);
            line(&[(12.0, 4.0), (4.0, 12.0)]);
        }
        Icon::All => {
            for y in [4.0, 8.0, 12.0] {
                line(&[(2.0, y), (7.0, y)]);
                line(&[(9.0, y), (14.0, y)]);
            }
        }
        Icon::NotEqual | Icon::Equal => {
            line(&[(3.0, 6.0), (13.0, 6.0)]);
            line(&[(3.0, 10.5), (13.0, 10.5)]);
            if icon == Icon::NotEqual {
                line(&[(10.5, 2.5), (5.5, 14.0)]);
            }
        }
        Icon::Context => {
            line(&[(3.0, 2.5), (13.0, 2.5)]);
            p.rect_filled(Rect::from_min_max(at(2.0, 5.5), at(14.0, 10.5)), 1.0, col);
            line(&[(3.0, 13.5), (13.0, 13.5)]);
        }
        Icon::Minor => {
            let wave = |y: f32| (0..=12).map(|k| (2.0 + k as f32, y + 1.6 * (k as f32 * 1.05).sin())).collect::<Vec<_>>();
            line(&wave(5.5));
            line(&wave(10.5));
        }
        Icon::Trash => {
            line(&[(2.5, 4.0), (13.5, 4.0)]);
            line(&[(6.0, 4.0), (6.0, 2.0), (10.0, 2.0), (10.0, 4.0)]);
            line(&[(4.0, 4.0), (4.8, 14.0), (11.2, 14.0), (12.0, 4.0)]);
        }
        Icon::Report => {
            boxed(2.5, 1.5, 13.5, 14.5, none);
            line(&[(5.0, 11.5), (5.0, 8.5)]);
            line(&[(8.0, 11.5), (8.0, 5.0)]);
            line(&[(11.0, 11.5), (11.0, 7.0)]);
        }
        Icon::Zoom => {
            p.circle_stroke(at(6.8, 6.8), 4.6 * s, st);
            line(&[(10.2, 10.2), (14.2, 14.2)]);
        }
    }
}

pub struct Tool<'a> {
    pub icon: Icon,
    pub label: &'a str,
    pub tip: &'a str,
    pub on: bool,
    pub enabled: bool,
}

/// A toolbar button: a drawn icon with its name underneath.
pub fn tool(ui: &mut Ui, pal: &Pal, t: Tool) -> bool {
    let font = FontId::proportional(11.0);
    let galley = ui.painter().layout_no_wrap(t.label.to_owned(), font, pal.text);
    let size = vec2((galley.size().x + 12.0).max(44.0), 42.0);
    let sense = if t.enabled { Sense::click() } else { Sense::hover() };
    let (r, resp) = ui.allocate_exact_size(size, sense);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, t.enabled, t.label));
    let fill = if t.on {
        pal.accent_soft
    } else if resp.hovered() && t.enabled {
        pal.gap
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(r, 4.0, fill);
    if t.on {
        ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0, pal.accent), StrokeKind::Inside);
    }
    let mut col = if t.on { pal.accent } else { pal.text };
    if !t.enabled {
        col = col.gamma_multiply(0.35);
    }
    draw_icon(ui.painter(), Rect::from_center_size(r.center_top() + vec2(0.0, 14.0), Vec2::splat(17.0)), t.icon, col, pal);
    ui.painter().galley_with_override_text_color(pos2(r.center().x - galley.size().x / 2.0, r.bottom() - 16.0), galley, col);
    let clicked = resp.clicked();
    resp.on_hover_text(t.tip);
    clicked
}

pub fn act(ui: &mut Ui, pal: &Pal, icon: Icon, label: &str, tip: &str, enabled: bool) -> bool {
    tool(ui, pal, Tool { icon, label, tip, on: false, enabled })
}

pub fn toggle(ui: &mut Ui, pal: &Pal, icon: Icon, label: &str, tip: &str, on: bool) -> bool {
    tool(ui, pal, Tool { icon, label, tip, on, enabled: true })
}

pub fn sep(ui: &mut Ui, pal: &Pal) {
    let (r, _) = ui.allocate_exact_size(vec2(9.0, 42.0), Sense::hover());
    ui.painter().vline(r.center().x, r.shrink(5.0).y_range(), Stroke::new(1.0, pal.line));
}

/// A small icon-only button.
pub fn mini(ui: &mut Ui, pal: &Pal, icon: Icon, tip: &str) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(26.0, 24.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    let hot = resp.hovered();
    ui.painter().rect(r, 4.0, if hot { pal.accent_soft } else { pal.panel }, Stroke::new(1.0, if hot { pal.accent } else { pal.line }), StrokeKind::Inside);
    draw_icon(ui.painter(), r.shrink(5.0), icon, pal.text, pal);
    resp.on_hover_text(tip)
}
