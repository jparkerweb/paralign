//! The window behind the new-version button: update now, or steps for doing it by hand.

use crate::theme::Pal;
use crate::update::{Job, Kind, Step};
use crate::updates::CURRENT;
use egui::{Color32, RichText, Ui};
use std::path::Path;

pub struct UpdateWindow {
    /// The new version.
    pub version: String,
    pub kind: Kind,
    pub job: Option<Job>,
}

impl UpdateWindow {
    pub fn new(version: String) -> Self {
        Self { version, kind: crate::update::kind(), job: None }
    }

    /// The checked installer, once there is one.
    pub fn ready(&self) -> Option<&Path> {
        match &self.job.as_ref()?.now {
            Step::Ready(p) => Some(p),
            _ => None,
        }
    }
}

/// What was chosen in the window.
#[derive(Debug, PartialEq)]
pub enum UpdateAct {
    OpenPage,
    Close,
    Start,
    Cancel,
    Install,
}

fn megabytes(n: u64) -> String {
    format!("{:.1}", n as f64 / 1e6)
}

fn primary(ui: &mut Ui, pal: &Pal, text: &str) -> bool {
    let ink = if pal.dark { Color32::from_gray(16) } else { Color32::WHITE };
    ui.add(egui::Button::new(RichText::new(text).color(ink)).fill(pal.accent)).clicked()
}

pub fn update(ui: &mut Ui, pal: &Pal, w: &mut UpdateWindow) -> Option<UpdateAct> {
    let mut act = None;
    ui.set_width(360.0);
    ui.label(RichText::new(format!("Paralign {} is out", w.version)).size(18.0));
    ui.colored_label(pal.dim, format!("You have {CURRENT}."));
    ui.add_space(6.0);
    if w.kind != Kind::Installed {
        by_hand(ui, pal, &mut act);
        return act;
    }
    match w.job.as_ref().map(|j| &j.now) {
        None | Some(Step::Stopped) => {
            ui.label("Paralign will close, update and open again.");
            ui.colored_label(pal.dim, "Your settings and sessions are kept.");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if primary(ui, pal, "Update now") {
                    act = Some(UpdateAct::Start);
                }
                if ui.button("Not now").clicked() {
                    act = Some(UpdateAct::Close);
                }
            });
        }
        Some(Step::Downloading { got, total }) => {
            let (words, part) = match total {
                Some(t) if *t > 0 => (format!("{} of {} MB", megabytes(*got), megabytes(*t)), Some((*got as f32 / *t as f32).min(1.0))),
                _ => (format!("{} MB", megabytes(*got)), None),
            };
            let bar = egui::ProgressBar::new(part.unwrap_or(0.0)).fill(pal.accent).desired_height(8.0);
            ui.add(if part.is_none() { bar.animate(true) } else { bar });
            ui.colored_label(pal.dim, words);
            ui.add_space(8.0);
            if ui.button("Cancel").clicked() {
                act = Some(UpdateAct::Cancel);
            }
        }
        Some(Step::Checking) => {
            ui.label("Checking the download");
        }
        Some(Step::Ready(_)) => {
            ui.label("Ready to install. Paralign will close, update and open again.");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if primary(ui, pal, "Install and reopen") {
                    act = Some(UpdateAct::Install);
                }
                if ui.button("Not now").clicked() {
                    act = Some(UpdateAct::Close);
                }
            });
        }
        Some(Step::Failed(why)) => {
            ui.label(why.as_str());
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if primary(ui, pal, "Try again") {
                    act = Some(UpdateAct::Start);
                }
                if ui.button("Open the release page").clicked() {
                    act = Some(UpdateAct::OpenPage);
                }
            });
        }
    }
    act
}

/// How to update a copy the installer didn't put there.
fn by_hand(ui: &mut Ui, pal: &Pal, act: &mut Option<UpdateAct>) {
    for (i, step) in [
        "Open the release page.",
        "Download the new installer or archive for your computer.",
        "Run the installer, or unpack the archive over the old copy.",
    ]
    .iter()
    .enumerate()
    {
        ui.horizontal_top(|ui| {
            ui.colored_label(pal.accent, format!("{}.", i + 1));
            ui.label(*step);
        });
    }
    ui.colored_label(pal.dim, "Your settings and sessions are kept.");
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.button("Open the release page").clicked() {
            *act = Some(UpdateAct::OpenPage);
        }
        if ui.button("Not now").clicked() {
            *act = Some(UpdateAct::Close);
        }
    });
}
