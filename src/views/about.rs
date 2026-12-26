//! The About page: which version this is, where to find more, and the switch for looking for new versions.

use crate::theme::{Icon, Pal, draw_icon};
use crate::updates::CURRENT;
use egui::{Sense, Ui, vec2};

/// What was chosen on the page.
#[derive(Debug, PartialEq)]
pub enum AboutAct {
    Link(&'static str),
    /// The switch was turned on or off.
    Checking(bool),
}

pub fn about(ui: &mut Ui, pal: &Pal, checking: bool) -> Option<AboutAct> {
    let mut act = None;
    ui.set_width(340.0);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
        draw_icon(ui.painter(), r, Icon::Logo, pal.text, pal);
        ui.vertical(|ui| {
            ui.label(egui::RichText::new("Paralign").size(20.0));
            ui.colored_label(pal.dim, format!("Version {CURRENT}"));
        });
    });
    ui.add_space(6.0);
    ui.label("Compares files and folders side by side, copies changes across, and merges edited copies.");
    ui.add_space(6.0);
    for (text, url) in [
        ("Website", "https://paralign.equilllabs.com"),
        ("Source on GitHub", "https://github.com/jparkerweb/paralign"),
        ("Report a problem", "https://github.com/jparkerweb/paralign/issues"),
    ] {
        if ui.link(text).on_hover_text(url).clicked() {
            act = Some(AboutAct::Link(url));
        }
    }
    ui.separator();
    act.or(switch(ui, pal, checking))
}

/// The "Look for new versions" checkbox and what it means. Also on the home screen.
pub fn switch(ui: &mut Ui, pal: &Pal, checking: bool) -> Option<AboutAct> {
    let mut on = checking;
    let changed = ui.checkbox(&mut on, "Look for new versions").changed();
    ui.colored_label(pal.dim, "Once a day, Paralign reads a small file from its GitHub releases. Nothing about you is sent.");
    changed.then_some(AboutAct::Checking(on))
}
