//! Paralign: compare and merge files and folders side by side.
// Without this, picking a left side in File Explorer would flash a console window.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod align;
mod doc;
#[cfg(windows)]
mod explorer;
mod fetch;
mod folder;
mod icon;
mod store;
mod text_rules;
mod theme;
mod update;
mod updates;
mod views;

use egui::{Align2, FontId, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use store::{Kind, Session, Store};
use theme::{Icon, Pal, draw_icon};
use views::about::AboutAct;
use views::update::{UpdateAct, UpdateWindow};
use views::{Cx, View};

struct Args {
    shot: Option<PathBuf>,
    size: Option<[f32; 2]>,
    dark: bool,
    kind: Option<Kind>,
    rows: Option<(usize, usize)>,
    chars: Option<(usize, usize)>,
    /// How the Bytes screen lines up its files, for pictures of the screen.
    lineup: Option<String>,
    /// Shows this version as out, for pictures of the screen.
    newer: Option<String>,
    paths: Vec<PathBuf>,
}

fn args() -> Args {
    let mut a = Args { shot: None, size: None, dark: false, kind: None, rows: None, chars: None, lineup: None, newer: None, paths: Vec::new() };
    let mut it = std::env::args_os().skip(1);
    while let Some(x) = it.next() {
        match x.to_str() {
            Some("--screenshot") => a.shot = it.next().map(PathBuf::from),
            Some("--dark") => a.dark = true,
            Some("--newer") => {
                a.newer = it.next().and_then(|v| updates::parts(v.to_str()?)).map(|(x, y, z)| format!("{x}.{y}.{z}"))
            }
            Some("--size") => {
                a.size = it.next().and_then(|s| {
                    let s = s.to_string_lossy().into_owned();
                    let (w, h) = s.split_once('x')?;
                    Some([w.parse().ok()?, h.parse().ok()?])
                })
            }
            Some(o @ ("--rows" | "--chars")) => {
                let span = it.next().and_then(|s| {
                    let s = s.to_string_lossy().into_owned();
                    let (from, to) = s.split_once('-')?;
                    Some((from.parse().ok()?, to.parse().ok()?))
                });
                if o == "--rows" { a.rows = span } else { a.chars = span }
            }
            Some("--lineup") => a.lineup = it.next().map(|s| s.to_string_lossy().into_owned()),
            Some("--view") => {
                a.kind = it.next().and_then(|k| match k.to_str()? {
                    "folder" => Some(Kind::Folder),
                    "text" => Some(Kind::Text),
                    "merge" => Some(Kind::Merge),
                    "table" => Some(Kind::Table),
                    "hex" => Some(Kind::Hex),
                    "picture" => Some(Kind::Picture),
                    _ => None,
                })
            }
            #[cfg(windows)]
            Some(explorer::PICK_ARG) => {
                if let Some(p) = it.next() {
                    pick_left(&PathBuf::from(p));
                }
            }
            #[cfg(windows)]
            Some(explorer::COMPARE_ARG) => {
                if let Some(p) = it.next() {
                    a.paths = vec![explorer::Explorer::new().left().unwrap_or_default(), PathBuf::from(p)];
                }
            }
            _ => a.paths.push(PathBuf::from(x)),
        }
    }
    // Pictures show paths as they were typed, so they can be shared without giving away where they were taken.
    if a.shot.is_none() {
        for p in a.paths.iter_mut().filter(|p| !p.as_os_str().is_empty()) {
            *p = std::path::absolute(&p).unwrap_or(p.clone());
        }
    }
    a
}

/// Remembers the left side chosen in File Explorer, then ends without opening a window.
#[cfg(windows)]
fn pick_left(p: &std::path::Path) -> ! {
    let done = std::env::current_exe().and_then(|exe| explorer::Explorer::new().pick_left(p, &exe));
    if let Err(e) = &done {
        let _ = rfd::MessageDialog::new().set_title("Paralign").set_description(format!("The left side couldn't be remembered: {e}")).show();
    }
    std::process::exit(done.is_err() as i32)
}

struct Tab {
    id: u64,
    view: Box<dyn View>,
}

struct App {
    store: Store,
    pal: Pal,
    tabs: Vec<Tab>,
    /// None shows the home screen.
    now: Option<usize>,
    next_id: u64,
    note: Option<(String, f64)>,
    closing: Option<usize>,
    quitting: bool,
    naming: Option<String>,
    about: bool,
    about_page: bool,
    update_window: Option<UpdateWindow>,
    /// Whether File Explorer's right-click menu has Paralign's entries.
    #[cfg(windows)]
    in_explorer: bool,
    shot: Option<PathBuf>,
    frames: u32,
    shot_rx: Option<mpsc::Receiver<std::sync::Arc<egui::ColorImage>>>,
    checker: updates::Checker,
    /// The checked installer to start once the window has gone. Read by `main` after the window closes.
    install: Arc<Mutex<Option<PathBuf>>>,
    /// Install and reopen was chosen, and the close it asked for hasn't been called off.
    installing: bool,
}

/// What to start once the window closes: the ready installer, but only when Install and reopen is still wanted.
fn finish_close(installing: bool, ready: Option<&Path>) -> Option<PathBuf> {
    ready.filter(|_| installing).map(Path::to_owned)
}

impl App {
    fn new(cc: &eframe::CreationContext, a: Args, install: Arc<Mutex<Option<PathBuf>>>) -> Self {
        theme::install_fonts(&cc.egui_ctx);
        let mut store = if a.shot.is_some() { Store::default() } else { Store::load() };
        store.read_only = a.shot.is_some();
        store.dark |= a.dark;
        let pal = Pal::get(store.dark);
        pal.apply(&cc.egui_ctx);
        let mut app = Self {
            store,
            pal,
            tabs: Vec::new(),
            now: None,
            next_id: 0,
            note: None,
            closing: None,
            quitting: false,
            naming: None,
            about: false,
            about_page: false,
            update_window: None,
            #[cfg(windows)]
            in_explorer: explorer::Explorer::new().is_on(),
            shot: a.shot,
            frames: 0,
            shot_rx: None,
            checker: updates::Checker::default(),
            install,
            installing: false,
        };
        if app.shot.is_some() {
            app.checker.newer = a.newer;
        } else {
            std::thread::spawn(update::sweep);
        }
        #[cfg(windows)]
        if app.shot.is_none() && app.in_explorer {
            let _ = std::env::current_exe().and_then(|exe| explorer::Explorer::new().refresh(&exe));
        }
        if a.kind.is_some() || !a.paths.is_empty() {
            let kind = a.kind.unwrap_or_else(|| {
                let there = a.paths.iter().find(|p| !p.as_os_str().is_empty());
                match there {
                    Some(p) if p.is_dir() => Kind::Folder,
                    Some(_) if a.paths.len() > 2 => Kind::Merge,
                    Some(p) => Kind::for_file(p),
                    None => Kind::Folder,
                }
            });
            app.open(kind, a.paths);
            if let (Some((from, to)), Some(t)) = (a.rows, app.tabs.last_mut()) {
                t.view.select_rows(from, to, a.chars);
            }
            if let (true, Some(name), Some(t)) = (app.shot.is_some(), a.lineup, app.tabs.last_mut()) {
                t.view.start_line_up(&name);
            }
        }
        app
    }

    fn open(&mut self, kind: Kind, paths: Vec<PathBuf>) {
        let view = views::make(kind, paths);
        self.store.remember(view.session());
        self.next_id += 1;
        self.tabs.push(Tab { id: self.next_id, view });
        self.now = Some(self.tabs.len() - 1);
    }

    fn close(&mut self, i: usize) {
        // Paths may have been picked after the tab opened, so note them again.
        self.store.remember(self.tabs[i].view.session());
        self.tabs.remove(i);
        self.now = match self.now {
            _ if self.tabs.is_empty() => None,
            Some(n) if n > i || n == self.tabs.len() => Some(n - 1),
            n => n,
        };
    }

    fn ask_close(&mut self, i: usize) {
        if self.tabs[i].view.dirty() { self.closing = Some(i) } else { self.close(i) }
    }

    fn menu(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        egui::Panel::top("bar").frame(egui::Frame::NONE.fill(pal.bar).inner_margin(egui::Margin::symmetric(8, 4))).show(ui, |ui| {
            ui.visuals_mut().override_text_color = Some(pal.bar_text);
            for w in [&mut ui.visuals_mut().widgets.inactive] {
                w.weak_bg_fill = egui::Color32::TRANSPARENT;
                w.bg_stroke = Stroke::NONE;
            }
            let glow = pal.bar_text.gamma_multiply(0.18);
            let v = ui.visuals_mut();
            for w in [&mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
                w.weak_bg_fill = glow;
                w.bg_stroke = Stroke::NONE;
            }
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                draw_icon(ui.painter(), r, Icon::Logo, pal.bar_text, &Pal::get(true));
                ui.label(egui::RichText::new("Paralign").color(pal.bar_text).size(15.0));
                ui.add_space(12.0);
                let drop = |ui: &mut Ui| ui.visuals_mut().override_text_color = Some(pal.text);
                ui.menu_button("Session", |ui| {
                    drop(ui);
                    for k in Kind::ALL {
                        if ui.button(format!("New: {}", k.label())).clicked() {
                            self.open(k, Vec::new());
                            ui.close();
                        }
                    }
                    ui.separator();
                    let on = self.now.is_some();
                    if ui.add_enabled(on, egui::Button::new("Keep this session...")).clicked() {
                        self.naming = self.now.map(|n| self.tabs[n].view.title());
                        ui.close();
                    }
                    if ui.add_enabled(on, egui::Button::new("Close tab").shortcut_text("Ctrl+W")).clicked() {
                        if let Some(n) = self.now {
                            self.ask_close(n);
                        }
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Exit").clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button("View", |ui| {
                    drop(ui);
                    if ui.button("Home").clicked() {
                        self.now = None;
                        ui.close();
                    }
                    if ui.button(if pal.dark { "Light colours" } else { "Dark colours" }).clicked() {
                        let dark = !self.store.dark;
                        self.store.change(|s| s.dark = dark);
                        self.pal = Pal::get(self.store.dark);
                        self.pal.apply(ui.ctx());
                        ui.close();
                    }
                });
                ui.menu_button("Help", |ui| {
                    drop(ui);
                    if ui.button("Keys and colours").clicked() {
                        self.about = true;
                        ui.close();
                    }
                    if ui.button("About Paralign").clicked() {
                        self.about_page = true;
                        ui.close();
                    }
                });
                if let Some(v) = self.checker.newer.clone() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // The bar is dark in both colour schemes, so it takes the dark accent, as the logo does.
                        if ui.button(egui::RichText::new(format!("Version {v} is out")).color(Pal::get(true).accent)).clicked() {
                            self.update_window = Some(UpdateWindow::new(v));
                        }
                    });
                }
            });
        });
    }

    fn tab_strip(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let mut go = None;
        let mut shut = None;
        egui::Panel::top("tabs").frame(egui::Frame::NONE.fill(pal.panel).inner_margin(egui::Margin { left: 8, right: 8, top: 5, bottom: 0 })).show(ui, |ui| {
            egui::ScrollArea::horizontal().scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    let tab = |ui: &mut Ui, id: u64, icon: Icon, name: &str, on: bool, closes: bool| -> (bool, bool) {
                        let short: String = if name.chars().count() > 34 { name.chars().take(32).chain("...".chars()).collect() } else { name.to_owned() };
                        let g = ui.painter().layout_no_wrap(short, FontId::proportional(13.0), pal.text);
                        let size = vec2(g.size().x + 40.0 + if closes { 20.0 } else { 0.0 }, 28.0);
                        let (r, _) = ui.allocate_exact_size(size, Sense::hover());
                        let resp = ui.interact(r, ui.scope_id().with(("tab", id)), Sense::click());
                        let round = egui::CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 };
                        let p = ui.painter();
                        if on {
                            p.rect_filled(r, round, pal.bg);
                            p.rect_stroke(r, round, Stroke::new(1.0, pal.line), StrokeKind::Inside);
                            p.rect_filled(Rect::from_min_size(r.min + vec2(5.0, 0.0), vec2(r.width() - 10.0, 2.5)), 1.0, pal.accent);
                        } else if resp.hovered() {
                            p.rect_filled(r, round, pal.gap);
                        }
                        let col = if on { pal.text } else { pal.dim };
                        draw_icon(p, Rect::from_center_size(pos2(r.left() + 17.0, r.center().y), vec2(15.0, 15.0)), icon, if on { pal.accent } else { pal.dim }, &pal);
                        p.galley_with_override_text_color(pos2(r.left() + 30.0, r.center().y - g.size().y / 2.0), g, col);
                        let mut close = false;
                        if closes {
                            let x = Rect::from_center_size(pos2(r.right() - 13.0, r.center().y), vec2(16.0, 16.0));
                            let c = ui.interact(x, ui.scope_id().with(("close", id)), Sense::click());
                            if c.hovered() {
                                ui.painter().rect_filled(x, 3.0, pal.line);
                            }
                            draw_icon(ui.painter(), x.shrink(1.5), Icon::Close, col, &pal);
                            close = c.clicked() || resp.middle_clicked();
                        }
                        (resp.clicked(), close)
                    };
                    if tab(ui, 0, Icon::Home, "Home", self.now.is_none(), false).0 {
                        go = Some(None);
                    }
                    for (i, t) in self.tabs.iter().enumerate() {
                        let name = format!("{}{}", if t.view.dirty() { "* " } else { "" }, t.view.title());
                        let (g, c) = tab(ui, t.id, kind_icon(t.view.kind()), &name, self.now == Some(i), true);
                        if g {
                            go = Some(Some(i));
                        }
                        if c {
                            shut = Some(i);
                        }
                    }
                });
            });
        });
        if let Some(g) = go {
            self.now = g;
        }
        if let Some(i) = shut {
            self.ask_close(i);
        }
    }

    /// The switch for File Explorer's right-click entries. They change the menu, so only the person turns them on.
    #[cfg(windows)]
    fn explorer_switch(&mut self, ui: &mut Ui) {
        ui.label(egui::RichText::new("File Explorer").strong().size(14.5));
        let mut on = self.in_explorer;
        if ui.checkbox(&mut on, "Add Paralign to the right-click menu").changed() && self.shot.is_none() {
            let x = explorer::Explorer::new();
            let done = if on {
                save_menu_icon();
                std::env::current_exe().and_then(|exe| x.turn_on(&exe))
            } else {
                x.turn_off()
            };
            self.in_explorer = x.is_on();
            let say = match done {
                Ok(()) if on => "Added. Right-click a file or folder in File Explorer to try it.".to_owned(),
                Ok(()) => "Taken off the right-click menu.".to_owned(),
                Err(e) => format!("The right-click menu couldn't be changed: {e}"),
            };
            self.note = Some((say, ui.input(|i| i.time)));
        }
        let how = "Right-click one file or folder and choose \"Select left to compare\", then right-click another and choose \"Compare with\". On Windows 11 they're under \"Show more options\", or hold Shift as you right-click.";
        ui.colored_label(self.pal.dim, how);
    }

    fn home(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let mut open: Option<Session> = None;
        egui::Panel::left("sessions").resizable(true).default_size(290.0).size_range(200.0..=520.0).frame(egui::Frame::NONE.fill(pal.panel).inner_margin(14.0)).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                let mut drop = None;
                for (saved, title, hint) in [(true, "Kept sessions", "Use Session, Keep this session to add one."), (false, "Recent", "Comparisons you open show up here.")] {
                    ui.label(egui::RichText::new(title).strong().size(14.5));
                    let list = if saved { &self.store.saved } else { &self.store.recent };
                    if list.is_empty() {
                        ui.colored_label(pal.dim, hint);
                    }
                    for s in list {
                        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
                        if resp.hovered() {
                            ui.painter().rect_filled(r, 4.0, pal.accent_soft);
                        }
                        draw_icon(ui.painter(), Rect::from_center_size(r.left_center() + vec2(13.0, 0.0), vec2(15.0, 15.0)), kind_icon(s.kind), pal.accent, &pal);
                        ui.painter_at(r).text(r.left_center() + vec2(28.0, 0.0), Align2::LEFT_CENTER, &s.name, FontId::proportional(13.5), pal.text);
                        let tip = s.paths.iter().filter(|p| !p.as_os_str().is_empty()).map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n");
                        if resp.clicked() {
                            open = Some(s.clone());
                        }
                        resp.context_menu(|ui| {
                            if ui.button("Take off this list").clicked() {
                                drop = Some((saved, s.clone()));
                                ui.close();
                            }
                        });
                        resp.on_hover_text(tip);
                    }
                    ui.add_space(18.0);
                }
                if let Some((saved, gone)) = drop {
                    self.store.change(|t| if saved { t.saved.retain(|x| *x != gone) } else { t.recent.retain(|x| *x != gone) });
                }
                #[cfg(windows)]
                {
                    self.explorer_switch(ui);
                    ui.add_space(18.0);
                }
                ui.label(egui::RichText::new("Updates").strong().size(14.5));
                if let Some(AboutAct::Checking(on)) = views::about::switch(ui, &pal, !self.store.no_update_check) {
                    self.store.change(|s| s.no_update_check = !on);
                }
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(pal.bg)).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                let wide = ui.available_width();
                let cols = ((wide - 48.0) / 270.0).floor().clamp(1.0, 3.0) as usize;
                let gap = 16.0;
                let w = ((wide - 64.0 - gap * (cols - 1) as f32) / cols as f32).min(360.0);
                let block = w * cols as f32 + gap * (cols - 1) as f32;
                let left = ((wide - block) / 2.0).max(16.0);
                ui.add_space(34.0);
                ui.horizontal(|ui| {
                    ui.add_space(left);
                    let (r, _) = ui.allocate_exact_size(vec2(48.0, 48.0), Sense::hover());
                    draw_icon(ui.painter(), r, Icon::Logo, pal.text, &pal);
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new("What would you like to compare?").size(23.0));
                        ui.colored_label(pal.dim, "Pick a kind below, or drop two files or folders anywhere in this window.");
                    });
                });
                ui.add_space(22.0);
                for row in Kind::ALL.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        ui.add_space(left - gap);
                        for &k in row {
                            let (r, resp) = ui.allocate_exact_size(vec2(w, 118.0), Sense::click());
                            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, k.label()));
                            let hot = resp.hovered();
                            let p = ui.painter();
                            p.rect(r, 8.0, if hot { pal.accent_soft } else { pal.panel }, Stroke::new(1.0, if hot { pal.accent } else { pal.line }), StrokeKind::Inside);
                            draw_icon(p, Rect::from_min_size(r.min + vec2(16.0, 16.0), vec2(28.0, 28.0)), kind_icon(k), pal.accent, &pal);
                            p.text(r.min + vec2(56.0, 30.0), Align2::LEFT_CENTER, k.label(), FontId::proportional(17.0), pal.text);
                            let g = p.layout(k.blurb().to_owned(), FontId::proportional(13.0), pal.dim, w - 32.0);
                            p.galley(r.min + vec2(16.0, 58.0), g, pal.dim);
                            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                open = Some(Session { name: String::new(), kind: k, paths: Vec::new() });
                            }
                        }
                    });
                    ui.add_space(gap - 5.0);
                }
            });
        });
        if let Some(s) = open {
            self.open(s.kind, s.paths);
        }
    }

    fn windows(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let ctx = ui.ctx().clone();
        if let Some(i) = self.closing {
            let mut done = false;
            egui::Modal::new(egui::Id::unique("closing")).show(&ctx, |ui| {
                ui.set_width(420.0);
                ui.heading("Save your changes first?");
                ui.label(self.tabs[i].view.title());
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Save and close").clicked() {
                        match self.tabs[i].view.save() {
                            Ok(()) => {
                                self.close(i);
                                done = true;
                            }
                            Err(e) => {
                                self.note = Some((e, ctx.input(|i| i.time)));
                                self.closing = None;
                            }
                        }
                    } else if ui.button("Close without saving").clicked() {
                        self.close(i);
                        done = true;
                    } else if ui.button("Cancel").clicked() {
                        self.closing = None;
                    }
                });
            });
            if done {
                self.closing = None;
            }
        }
        if self.quitting {
            let n = self.tabs.iter().filter(|t| t.view.dirty()).count();
            egui::Modal::new(egui::Id::unique("quitting")).show(&ctx, |ui| {
                ui.set_width(420.0);
                ui.heading("Close Paralign?");
                ui.label(format!("{} with changes that aren't saved.", views::plural(n, "tab", "tabs")));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Close without saving").clicked() {
                        self.tabs.clear();
                        self.now = None;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    if ui.button("Keep working").clicked() {
                        self.quitting = false;
                        self.installing = false;
                    }
                });
            });
        }
        if let (Some(mut name), Some(n)) = (self.naming.take(), self.now) {
            let mut keep = true;
            egui::Modal::new(egui::Id::unique("naming")).show(&ctx, |ui| {
                ui.set_width(360.0);
                ui.heading("Keep this session");
                ui.add(egui::TextEdit::singleline(&mut name).hint_text("Name").desired_width(f32::INFINITY)).request_focus();
                ui.horizontal(|ui| {
                    let ok = !name.trim().is_empty();
                    if ui.add_enabled(ok, egui::Button::new("Keep")).clicked() || (ok && ui.input(|i| i.key_pressed(Key::Enter))) {
                        let s = Session { name: name.trim().to_owned(), ..self.tabs[n].view.session() };
                        self.store.change(|t| {
                            t.saved.retain(|x| x.name != s.name);
                            t.saved.push(s);
                        });
                        keep = false;
                    }
                    if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        keep = false;
                    }
                });
            });
            if keep {
                self.naming = Some(name);
            }
        }
        egui::Window::new("Keys and colours").open(&mut self.about).collapsible(false).resizable(false).show(&ctx, |ui| {
            for (col, bg, t) in [
                (pal.left, pal.left_bg, "Only on the left, or newer there"),
                (pal.right, pal.right_bg, "Only on the right, or newer there"),
                (pal.diff, pal.diff_bg, "Different on the two sides"),
                (pal.minor, pal.minor_bg, "Differs only in ways that don't matter"),
                (pal.conflict, pal.conflict_bg, "Needs a decision from you"),
            ] {
                egui::Frame::NONE.fill(bg).inner_margin(egui::Margin::symmetric(8, 3)).show(ui, |ui| {
                    ui.set_width(330.0);
                    ui.colored_label(col, t);
                });
            }
            ui.separator();
            egui::Grid::new("keys").num_columns(2).spacing([24.0, 4.0]).show(ui, |ui| {
                for (k, t) in [
                    ("F7, Shift+F7", "Next or previous difference"),
                    ("Ctrl+Right, Ctrl+Left", "Copy across"),
                    ("F2 or double-click", "Edit a line, or rename a file"),
                    ("Ctrl+Z, Ctrl+Y", "Undo, redo"),
                    ("Ctrl+S", "Save"),
                    ("Ctrl+W", "Close the tab"),
                ] {
                    ui.strong(k);
                    ui.label(t);
                    ui.end_row();
                }
            });
        });
        let mut act = None;
        let checking = !self.store.no_update_check;
        egui::Window::new("About Paralign").open(&mut self.about_page).collapsible(false).resizable(false).show(&ctx, |ui| {
            act = views::about::about(ui, &pal, checking);
        });
        match act {
            Some(AboutAct::Link(url)) => ctx.open_url(egui::OpenUrl::new_tab(url)),
            Some(AboutAct::Checking(on)) => self.store.change(|s| s.no_update_check = !on),
            None => {}
        }
        if let Some(w) = &mut self.update_window {
            if let Some(job) = &mut w.job {
                job.poll();
                if job.running() {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
            let mut open = true;
            let mut act = None;
            egui::Window::new("New version").open(&mut open).collapsible(false).resizable(false).show(&ctx, |ui| {
                act = views::update::update(ui, &pal, w);
            });
            let mut keep = open;
            match act {
                Some(UpdateAct::OpenPage) => {
                    ctx.open_url(egui::OpenUrl::new_tab(updates::page(&w.version)));
                    keep = false;
                }
                Some(UpdateAct::Close) => keep = false,
                Some(UpdateAct::Start) => {
                    w.job = update::Job::start(&w.version);
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                }
                Some(UpdateAct::Cancel) => w.job.iter().for_each(update::Job::cancel),
                Some(UpdateAct::Install) => {
                    self.installing = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                None => {}
            }
            if !keep {
                // A download still going when the window shuts is stopped, and its folder removed.
                w.job.iter().for_each(update::Job::cancel);
                self.update_window = None;
            }
        }
        if let Some((t, since)) = &self.note {
            let age = ctx.input(|i| i.time) - since;
            if age > 5.0 {
                self.note = None;
            } else {
                egui::Area::new(egui::Id::unique("note")).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -46.0)).interactable(false).order(egui::Order::Tooltip).show(&ctx, |ui| {
                    egui::Frame::NONE.fill(pal.bar).corner_radius(6.0).inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| {
                        ui.colored_label(pal.bar_text, t);
                    });
                });
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
        }
    }

    fn drops(&mut self, ctx: &egui::Context) {
        let paths: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect());
        if paths.is_empty() {
            return;
        }
        if let Some(n) = self.now {
            self.tabs[n].view.dropped(paths);
            return;
        }
        let kind = match paths.as_slice() {
            [p, ..] if p.is_dir() => Kind::Folder,
            [_, _, _] => Kind::Merge,
            [p, ..] => Kind::for_file(p),
            [] => return,
        };
        self.open(kind, paths);
    }

    fn screenshot(&mut self, ctx: &egui::Context) {
        let Some(file) = self.shot.clone() else { return };
        self.frames += 1;
        ctx.request_repaint();
        if self.frames == 120 {
            let (tx, rx) = mpsc::channel();
            self.shot_rx = Some(rx);
            ctx.request_screenshot(move |img| {
                let _ = tx.send(img);
            });
        }
        if let Some(img) = self.shot_rx.as_ref().and_then(|r| r.try_recv().ok()) {
            let bytes: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
            if let Some(dir) = file.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let ok = image::save_buffer_with_format(&file, &bytes, img.resolution()[0] as u32, img.resolution()[1] as u32, image::ColorType::Rgba8, image::ImageFormat::Png);
            if let Err(e) = &ok {
                eprintln!("The picture couldn't be saved: {e}");
            }
            std::process::exit(ok.is_err() as i32);
        }
        if self.frames > 1200 {
            eprintln!("The picture never arrived.");
            std::process::exit(2);
        }
    }
}

fn kind_icon(k: Kind) -> Icon {
    match k {
        Kind::Folder => Icon::Folder,
        Kind::Text => Icon::Text,
        Kind::Merge => Icon::Merge,
        Kind::Table => Icon::Table,
        Kind::Hex => Icon::Hex,
        Kind::Picture => Icon::Picture,
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Pictures of the screen never touch the network.
        if self.shot.is_none() {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
            self.checker.poll(&mut self.store, now);
            if self.checker.running() {
                ctx.request_repaint_after(std::time::Duration::from_secs(1));
            }
        }
        self.drops(&ctx);
        if ctx.input(|i| i.viewport().close_requested()) {
            if self.shot.is_none() && self.tabs.iter().any(|t| t.view.dirty()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.quitting = true;
            } else if let Some(p) = finish_close(self.installing, self.update_window.as_ref().and_then(UpdateWindow::ready)) {
                // This close is the last one, so the installer may be handed over.
                *self.install.lock().unwrap_or_else(|e| e.into_inner()) = Some(p);
            }
        }
        self.menu(ui);
        self.tab_strip(ui);
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::W)) && self.closing.is_none() {
            if let Some(n) = self.now {
                self.ask_close(n);
            }
        }
        let mut wants = Vec::new();
        match self.now {
            None => self.home(ui),
            Some(n) => {
                let pal = self.pal;
                let mut cx = Cx { pal: &pal, open: Vec::new(), note: None };
                let tab = &mut self.tabs[n];
                if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S)) {
                    match tab.view.save() {
                        Ok(()) => cx.say("Saved."),
                        Err(e) => cx.say(e),
                    }
                }
                egui::CentralPanel::default().frame(egui::Frame::NONE.fill(pal.bg).inner_margin(egui::Margin { left: 6, right: 6, top: 4, bottom: 4 })).show(ui, |ui| {
                    ui.push_id(tab.id, |ui| tab.view.ui(ui, &mut cx));
                });
                wants = cx.open;
                if let Some(t) = cx.note {
                    self.note = Some((t, ctx.input(|i| i.time)));
                }
            }
        }
        for (k, p) in wants {
            self.open(k, p);
        }
        self.windows(ui);
        self.screenshot(&ctx);
    }
}

/// Saves the app's mark where File Explorer can show it. The entries work without it too.
#[cfg(windows)]
fn save_menu_icon() {
    let Some(f) = explorer::icon_file() else { return };
    if let Some(dir) = f.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&f, icon::ico());
}

fn main() -> eframe::Result {
    let a = args();
    let mut vp = egui::ViewportBuilder::default()
        .with_title("Paralign")
        .with_icon(icon::app_icon())
        .with_inner_size(a.size.unwrap_or([1280.0, 800.0]))
        .with_min_inner_size([760.0, 480.0]);
    let mut options = eframe::NativeOptions::default();
    if a.shot.is_some() {
        vp = vp.with_active(false);
        if cfg!(windows) {
            vp = vp.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
        options.glow_options.vsync = false;
    }
    options.viewport = vp;
    let install = Arc::new(Mutex::new(None));
    let slot = install.clone();
    let done = eframe::run_native("Paralign", options, Box::new(move |cc| Ok(Box::new(App::new(cc, a, slot)))));
    // The window has gone, so the installer can replace this copy. It isn't told to keep quiet, so its own errors show.
    // A failed start has no window left to tell, and the old version keeps working.
    #[cfg(windows)]
    if let Some(path) = install.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = std::process::Command::new(path).args(["/SILENT", "/SP-", "/NORESTART", "/REOPEN=1"]).spawn();
    }
    done
}

#[cfg(test)]
mod tests {
    use super::finish_close;
    use std::path::Path;

    #[test]
    fn the_installer_is_handed_over_only_when_still_wanted() {
        let ready = Path::new("setup.exe");
        assert_eq!(finish_close(true, Some(ready)).as_deref(), Some(ready));
        assert_eq!(finish_close(false, Some(ready)), None, "an ordinary close, or Keep working");
        assert_eq!(finish_close(true, None), None, "nothing ready");
    }
}
