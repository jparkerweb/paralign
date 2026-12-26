//! Works the real screens with clicks and keys, without a window.

use super::{Cx, View, make};
use crate::store::Kind;
use crate::theme::Pal;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Shape, Ui, pos2, vec2};
use std::path::PathBuf;
use std::time::Duration;

struct Hand {
    ctx: egui::Context,
    pal: Pal,
    view: Box<dyn View>,
    texts: Vec<(String, Pos2)>,
    opened: Vec<(Kind, Vec<PathBuf>)>,
    time: f64,
}

fn gather(s: &Shape, clip: Rect, out: &mut Vec<(String, Pos2)>) {
    match s {
        Shape::Vec(v) => v.iter().for_each(|s| gather(s, clip, out)),
        Shape::Text(t) => {
            let c = t.pos + t.galley.rect.center().to_vec2();
            if clip.contains(c) {
                out.push((t.galley.text().to_owned(), c));
            }
        }
        _ => {}
    }
}

/// Runs one frame of `f` and returns the text it showed, with where.
fn run(ctx: &egui::Context, time: &mut f64, mut events: Vec<Event>, modifiers: Modifiers, f: impl FnMut(&mut Ui)) -> Vec<(String, Pos2)> {
    *time += 0.1;
    events.insert(0, Event::ModifiersChanged(modifiers));
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
        time: Some(*time),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, f);
    // Nothing is painted here, so the textures aren't needed.
    out.textures_delta.clear();
    let mut texts = Vec::new();
    for s in &out.shapes {
        gather(&s.shape, s.clip_rect, &mut texts);
    }
    texts
}

/// The pointer moves to the topmost place showing exactly this text, presses, lets go and moves away.
fn click_at(texts: &[(String, Pos2)], t: &str) -> [Event; 4] {
    let Some(p) = texts.iter().rev().find(|x| x.0 == t).map(|x| x.1) else {
        panic!("{t:?} isn't on the screen: {:?}", texts.iter().map(|x| &x.0).collect::<Vec<_>>())
    };
    let button = |pressed| Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    [Event::PointerMoved(p), button(true), button(false), Event::PointerMoved(pos2(1275.0, 795.0))]
}

impl Hand {
    fn new(kind: Kind, paths: Vec<PathBuf>) -> Self {
        let ctx = egui::Context::default();
        let pal = Pal::get(false);
        pal.apply(&ctx);
        let mut h = Self { ctx, pal, view: make(kind, paths), texts: Vec::new(), opened: Vec::new(), time: 0.0 };
        h.settle();
        h
    }

    fn frame(&mut self, events: Vec<Event>, modifiers: Modifiers) {
        let (view, pal, opened) = (&mut self.view, &self.pal, &mut self.opened);
        self.texts = run(&self.ctx, &mut self.time, events, modifiers, |ui| {
            let mut cx = Cx { pal, open: Vec::new(), note: None };
            view.ui(ui, &mut cx);
            opened.append(&mut cx.open);
        });
    }

    /// Lets background work finish and the screen come to rest.
    fn settle(&mut self) {
        for _ in 0..12 {
            std::thread::sleep(Duration::from_millis(15));
            self.frame(vec![], Modifiers::NONE);
        }
    }

    fn sees(&self, t: &str) -> bool {
        self.texts.iter().any(|x| x.0 == t)
    }

    /// Clicks the topmost place showing exactly this text.
    fn click(&mut self, t: &str) {
        for e in click_at(&self.texts, t) {
            self.frame(vec![e], Modifiers::NONE);
        }
        self.settle();
    }

    /// Clicks an arrow in a text margin, found from the line number beside it. `nth` 0 is the left side.
    fn click_arrow(&mut self, line: &str, nth: usize, whole_block: bool) {
        let n = self.texts.iter().filter(|x| x.0 == line).nth(nth).expect("that line number isn't on the screen").1;
        let p = n + vec2(if whole_block { -45.0 } else { 16.0 }, 0.0);
        let button = |pressed| Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        for e in [Event::PointerMoved(p), button(true), button(false), Event::PointerMoved(pos2(1275.0, 795.0))] {
            self.frame(vec![e], Modifiers::NONE);
        }
        self.settle();
    }

    /// Drags over the text from one line number's row to another's, on the left (0) or right (1).
    fn drag_lines(&mut self, from: &str, to: &str, nth: usize) {
        let at = |t: &str| self.texts.iter().filter(|x| x.0 == t).nth(nth).unwrap().1 + vec2(80.0, 0.0);
        let (a, b) = (at(from), at(to));
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        let steps = [Event::PointerMoved(a), button(a, true), Event::PointerMoved(a.lerp(b, 0.5)), Event::PointerMoved(b), button(b, false)];
        for e in steps.into_iter().chain([Event::PointerMoved(pos2(1275.0, 795.0))]) {
            self.frame(vec![e], Modifiers::NONE);
        }
        self.settle();
    }

    fn press(&mut self, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }], modifiers);
        }
        self.settle();
    }
}

/// Works any piece of a screen that isn't a whole tab, such as a window's contents.
struct Pad<F: FnMut(&mut Ui, &Pal)> {
    ctx: egui::Context,
    pal: Pal,
    draw: F,
    texts: Vec<(String, Pos2)>,
    time: f64,
}

impl<F: FnMut(&mut Ui, &Pal)> Pad<F> {
    fn new(draw: F) -> Self {
        let ctx = egui::Context::default();
        let pal = Pal::get(false);
        pal.apply(&ctx);
        let mut p = Self { ctx, pal, draw, texts: Vec::new(), time: 0.0 };
        for _ in 0..3 {
            p.frame(vec![]);
        }
        p
    }

    fn frame(&mut self, events: Vec<Event>) {
        let (draw, pal) = (&mut self.draw, &self.pal);
        self.texts = run(&self.ctx, &mut self.time, events, Modifiers::NONE, |ui| draw(ui, pal));
    }

    fn sees(&self, t: &str) -> bool {
        self.texts.iter().any(|x| x.0 == t)
    }

    fn click(&mut self, t: &str) {
        for e in click_at(&self.texts, t) {
            self.frame(vec![e]);
        }
    }
}

fn temp(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("paralign-screen-{}-{name}", std::process::id()));
    for (f, text) in files {
        let p = root.join(f);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    root
}

#[test]
fn copy_and_sync_folders_by_hand() {
    let t = temp("folders", &[("l/a.txt", "longer text"), ("l/b.txt", "bee"), ("l/c.txt", "sea"), ("r/a.txt", "old"), ("r/keep.txt", "mine")]);
    let read = |f: &str| std::fs::read_to_string(t.join(f)).ok();
    let mut h = Hand::new(Kind::Folder, vec![t.join("l"), t.join("r")]);

    // Saying no changes nothing.
    h.click("b.txt");
    h.press(Key::ArrowRight, Modifiers::COMMAND);
    assert!(h.sees("Copy 1 file to the right?"));
    h.click("Cancel");
    assert!(!h.sees("Go ahead"));
    assert_eq!(read("r/b.txt"), None);

    // Saying yes copies only what was chosen.
    h.click("b.txt");
    h.click("To right");
    h.click("Go ahead");
    assert_eq!(read("r/b.txt").as_deref(), Some("bee"));
    assert_eq!(read("r/c.txt"), None);

    // Updating the right side brings the rest over and leaves its own files alone.
    h.click("Sync");
    h.click("Sync now");
    assert_eq!(read("r/c.txt").as_deref(), Some("sea"));
    assert_eq!(read("r/keep.txt").as_deref(), Some("mine"));
    assert_eq!(read("l/keep.txt"), None);

    h.click("c.txt");
    h.press(Key::Enter, Modifiers::NONE);
    assert_eq!(h.opened, [(Kind::Text, vec![t.join("l/c.txt"), t.join("r/c.txt")])]);
    std::fs::remove_dir_all(&t).unwrap();
}

#[test]
fn carry_a_text_change_across_undo_and_save() {
    let t = temp("text", &[("l.txt", "one\ntwo left\nthree\n"), ("r.txt", "one\ntwo right\nthree\n")]);
    let read = || std::fs::read_to_string(t.join("r.txt")).unwrap();
    let mut h = Hand::new(Kind::Text, vec![t.join("l.txt"), t.join("r.txt")]);
    h.press(Key::F7, Modifiers::NONE);
    h.click("To right");
    assert!(h.view.dirty());
    assert_eq!(read(), "one\ntwo right\nthree\n", "nothing is written before saving");
    h.click("Undo");
    h.click("Redo");
    h.click("Save");
    assert!(!h.view.dirty());
    assert_eq!(read(), "one\ntwo left\nthree\n");
    std::fs::remove_dir_all(&t).unwrap();
}

#[test]
fn margin_arrows_copy_a_line_or_a_block() {
    let t = temp("arrows", &[("l.txt", "one\naaa left\nbbb left\nsame\nonly here\nend\n"), ("r.txt", "one\naaa right\nbbb right\nsame\nend\n")]);
    let read = |f: &str| std::fs::read_to_string(t.join(f)).unwrap();
    let mut h = Hand::new(Kind::Text, vec![t.join("l.txt"), t.join("r.txt")]);

    // One line to the right, and the rest of its block stays as it was.
    h.click_arrow("2", 0, false);
    h.view.save().unwrap();
    assert_eq!(read("r.txt"), "one\naaa left\nbbb right\nsame\nend\n");
    assert_eq!(read("l.txt"), "one\naaa left\nbbb left\nsame\nonly here\nend\n");

    // What's left of the block, to the left.
    h.click_arrow("3", 1, true);
    h.view.save().unwrap();
    assert_eq!(read("l.txt"), "one\naaa left\nbbb right\nsame\nonly here\nend\n");

    // A line only the left has goes across whole, and then nothing differs.
    h.click_arrow("5", 0, true);
    h.view.save().unwrap();
    assert_eq!(read("r.txt"), read("l.txt"));
    assert!(h.sees("The files match"));
    std::fs::remove_dir_all(&t).unwrap();
}

#[test]
fn a_dragged_selection_copies_just_those_lines() {
    let left = "one\naaa left\nbbb left\nccc left\nsame\nddd left\nend\n";
    let right = "one\naaa right\nbbb right\nccc right\nsame\nddd right\nend\n";
    let t = temp("dragged", &[("l.txt", left), ("r.txt", right)]);
    let read = |f: &str| std::fs::read_to_string(t.join(f)).unwrap();
    let mut h = Hand::new(Kind::Text, vec![t.join("l.txt"), t.join("r.txt")]);

    // Part of one block, dragged on the left and sent to the right.
    h.drag_lines("2", "3", 0);
    h.click_arrow("2", 0, false);
    h.view.save().unwrap();
    assert_eq!(read("r.txt"), "one\naaa left\nbbb left\nccc right\nsame\nddd right\nend\n");
    assert_eq!(read("l.txt"), left);

    // Across two blocks, dragged upwards on the right and sent to the left.
    h.drag_lines("6", "4", 1);
    h.click_arrow("4", 1, false);
    h.view.save().unwrap();
    assert_eq!(read("l.txt"), "one\naaa left\nbbb left\nccc right\nsame\nddd right\nend\n");
    assert_eq!(read("l.txt"), read("r.txt"));

    // Matching lines have nothing to copy, so there's no arrow and nothing changes.
    h.drag_lines("2", "3", 0);
    h.click_arrow("2", 0, false);
    assert!(!h.view.dirty());
    std::fs::remove_dir_all(&t).unwrap();
}

/// Drags in the panel underneath, from the middle of a line's text to its end.
fn drag_back_half(h: &mut Hand, text: &str) -> Pos2 {
    let a = low(h, text);
    let b = pos2(1200.0, a.y);
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    for e in [Event::PointerMoved(a), button(a, true), Event::PointerMoved(a.lerp(b, 0.5)), Event::PointerMoved(b), button(b, false)] {
        h.frame(vec![e], Modifiers::NONE);
    }
    h.settle();
    a
}

/// Where a text is lowest on the screen, which is the panel underneath.
fn low(h: &Hand, text: &str) -> Pos2 {
    h.texts.iter().filter(|x| x.0 == text).map(|x| x.1).max_by(|a, b| a.y.total_cmp(&b.y)).expect("that line isn't in the panel")
}

fn tap(h: &mut Hand, p: Pos2, times: usize) {
    let button = |pressed| Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(p)], Modifiers::NONE);
    for _ in 0..times {
        h.frame(vec![button(true)], Modifiers::NONE);
        h.frame(vec![button(false)], Modifiers::NONE);
    }
    h.settle();
}

#[test]
fn part_of_a_line_is_copied_up_or_down() {
    let t = temp("bits", &[("l.txt", "one\nabcd1234\nend\nthe red fox\n"), ("r.txt", "one\nabcd9876 tail\nend\nthe blue fox\n")]);
    let read = |f: &str| std::fs::read_to_string(t.join(f)).unwrap();
    let mut h = Hand::new(Kind::Text, vec![t.join("l.txt"), t.join("r.txt")]);
    let arrow_x = 28.0;

    let line = |f: &str, k: usize| read(f).lines().nth(k).unwrap().to_owned();
    let undo = |h: &mut Hand| {
        h.click("Undo");
        h.view.save().unwrap();
        assert_eq!(line("r.txt", 1), "abcd9876 tail");
    };

    // Selected in the top line, it's put in at the same place below, and nothing there is lost.
    let p = drag_back_half(&mut h, "abcd1234");
    let send = pos2(arrow_x, p.y);
    tap(&mut h, send, 1);
    h.view.save().unwrap();
    assert_eq!(line("r.txt", 1), "abcd12349876 tail");
    undo(&mut h);

    // Clicking the other line moves the marker, here to the end.
    drag_back_half(&mut h, "abcd1234");
    let below = low(&h, "abcd9876 tail");
    tap(&mut h, pos2(1200.0, below.y), 1);
    tap(&mut h, send, 1);
    h.view.save().unwrap();
    assert_eq!(line("r.txt", 1), "abcd9876 tail1234");
    undo(&mut h);

    // Text selected there is replaced. A double-click takes the whole difference.
    drag_back_half(&mut h, "abcd1234");
    tap(&mut h, below, 2);
    tap(&mut h, send, 1);
    h.view.save().unwrap();
    assert_eq!(line("r.txt", 1), "abcd1234");
    assert_eq!(line("l.txt", 1), "abcd1234", "the line it came from stays as it was");
    undo(&mut h);

    // Pasting and deleting at the marker, without touching the rest of the line.
    tap(&mut h, pos2(1200.0, below.y), 1);
    h.frame(vec![Event::Paste("!\n?".into())], Modifiers::NONE);
    h.press(Key::Backspace, Modifiers::NONE);
    h.view.save().unwrap();
    assert_eq!(line("r.txt", 1), "abcd9876 tail! ");
    assert_eq!(read("r.txt").lines().count(), 4);

    // From the bottom line up, on another row.
    h.press(Key::F7, Modifiers::NONE);
    let p = low(&h, "the blue fox");
    tap(&mut h, p, 2);
    tap(&mut h, pos2(arrow_x, p.y), 1);
    h.view.save().unwrap();
    assert_eq!(line("l.txt", 3), "the bluered fox");
    std::fs::remove_dir_all(&t).unwrap();
}

#[test]
fn double_clicking_a_line_above_edits_it() {
    let t = temp("edit", &[("l.txt", "one\ntwo left\nend\n"), ("r.txt", "one\ntwo right\nend\n")]);
    let mut h = Hand::new(Kind::Text, vec![t.join("l.txt"), t.join("r.txt")]);
    let p = h.texts.iter().filter(|x| x.0 == "two left").map(|x| x.1).min_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    tap(&mut h, p, 2);
    h.press(Key::End, Modifiers::NONE);
    h.frame(vec![Event::Text(" more".into())], Modifiers::NONE);
    h.press(Key::Enter, Modifiers::NONE);
    h.view.save().unwrap();
    assert_eq!(std::fs::read_to_string(t.join("l.txt")).unwrap(), "one\ntwo left more\nend\n");
    std::fs::remove_dir_all(&t).unwrap();
}

#[test]
fn settle_a_conflict_and_save_the_result() {
    let t = temp("merge", &[("l.txt", "a left\nb\nc\n"), ("r.txt", "a right\nb\nc right\n"), ("o.txt", "a\nb\nc\n")]);
    let mut h = Hand::new(Kind::Merge, vec![t.join("l.txt"), t.join("r.txt"), t.join("o.txt"), t.join("out.txt")]);
    assert!(h.view.save().is_err(), "an open conflict can't be saved");
    h.press(Key::F8, Modifiers::NONE);
    h.click("Use left");
    h.click("Save result");
    assert_eq!(std::fs::read_to_string(t.join("out.txt")).unwrap(), "a left\nb\nc right\n");
    std::fs::remove_dir_all(&t).unwrap();
}

#[test]
fn about_page_shows_the_version_and_switch() {
    let (tx, rx) = std::sync::mpsc::channel();
    let mut p = Pad::new(move |ui, pal| {
        if let Some(a) = super::about::about(ui, pal, true) {
            tx.send(a).unwrap();
        }
    });
    assert!(p.sees("Version 0.1.0"));
    p.click("Look for new versions");
    assert_eq!(rx.try_iter().collect::<Vec<_>>(), [super::about::AboutAct::Checking(false)]);
}

#[test]
fn update_window_offers_the_release_page() {
    use super::update::{UpdateAct, UpdateWindow, update};
    let (tx, rx) = std::sync::mpsc::channel();
    let mut w = UpdateWindow { version: "9.9.9".into(), kind: crate::update::Kind::Zip, job: None };
    let mut p = Pad::new(move |ui, pal| {
        if let Some(a) = update(ui, pal, &mut w) {
            tx.send(a).unwrap();
        }
    });
    assert!(p.sees("Paralign 9.9.9 is out"));
    p.click("Open the release page");
    assert_eq!(rx.try_iter().collect::<Vec<_>>(), [UpdateAct::OpenPage]);
}

#[test]
fn update_window_walks_to_install() {
    use super::update::{UpdateAct, UpdateWindow, update};
    use crate::update::{Job, Kind, Step};
    use std::cell::RefCell;
    use std::rc::Rc;
    let w = Rc::new(RefCell::new(UpdateWindow { version: "9.9.9".into(), kind: Kind::Installed, job: None }));
    let (tx, rx) = std::sync::mpsc::channel();
    let shown = w.clone();
    let mut p = Pad::new(move |ui, pal| {
        if let Some(a) = update(ui, pal, &mut shown.borrow_mut()) {
            tx.send(a).unwrap();
        }
    });
    let at = |p: &mut Pad<_>, step: Step| {
        w.borrow_mut().job = Some(Job::at(step));
        for _ in 0..3 {
            p.frame(vec![]);
        }
    };
    assert!(p.sees("Update now"));
    p.click("Update now");
    assert_eq!(rx.try_iter().collect::<Vec<_>>(), [UpdateAct::Start]);
    at(&mut p, Step::Downloading { got: 5_000_000, total: Some(10_000_000) });
    assert!(p.sees("5.0 of 10.0 MB") && p.sees("Cancel"));
    p.click("Cancel");
    assert_eq!(rx.try_iter().collect::<Vec<_>>(), [UpdateAct::Cancel]);
    at(&mut p, Step::Downloading { got: 2_500_000, total: None });
    assert!(p.sees("2.5 MB"));
    at(&mut p, Step::Checking);
    assert!(p.sees("Checking the download"));
    at(&mut p, Step::Ready("setup.exe".into()));
    assert!(p.sees("Install and reopen"));
    p.click("Install and reopen");
    assert_eq!(rx.try_iter().collect::<Vec<_>>(), [UpdateAct::Install]);
    at(&mut p, Step::Failed("x".into()));
    assert!(p.sees("x") && p.sees("Try again"));
    p.click("Try again");
    assert_eq!(rx.try_iter().collect::<Vec<_>>(), [UpdateAct::Start]);
}

#[test]
fn zip_copy_gets_steps_by_hand() {
    use super::update::{UpdateWindow, update};
    let mut w = UpdateWindow { version: "9.9.9".into(), kind: crate::update::Kind::Zip, job: None };
    let p = Pad::new(move |ui, pal| {
        update(ui, pal, &mut w);
    });
    assert!(p.sees("Open the release page"));
    assert!(!p.sees("Update now"));
}
