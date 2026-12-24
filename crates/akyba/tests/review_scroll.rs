//! A review scrolls, changes its layout and folds without reading its state while it's being drawn:
//! GPUI panics on that, and a panic while drawing closes Akyba and every terminal in it.
use std::{cell::RefCell, fmt::Write as _, rc::Rc};

use gpui_kit::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, ScrollDelta, ScrollEvent, Styled as _,
    TestAppContext, VisualTestContext, Window,
    component::diff::{Diff, DiffFile, DiffLinePosition, DiffLineRange, DiffMode, DiffSide, DiffState},
    div, point, px, size,
};

/// The paths whose headers were drawn, in order.
type Headers = Rc<RefCell<Vec<String>>>;

struct Review {
    state: Entity<DiffState>,
    headers: Headers,
}

impl Render for Review {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let headers = self.headers.clone();
        div().size_full().child(Diff::new(&self.state).size_full().render_header(move |file, _, _| {
            headers.borrow_mut().push(file.path().to_string());
            div().child(file.path().to_string())
        }))
    }
}

/// A long changed file, a new one, a deleted one and a renamed one.
fn patch() -> String {
    let mut patch = "diff --git a/long.rs b/long.rs\n--- a/long.rs\n+++ b/long.rs\n@@ -1,200 +1,400 @@\n".to_owned();
    for line in 0..200 {
        let _ = writeln!(patch, " let kept_{line} = {line};\n+let added_{line} = {line};");
    }
    patch.push_str(
        "diff --git a/new.rs b/new.rs\nnew file mode 100644\n--- /dev/null\n+++ b/new.rs\n@@ -0,0 +1,40 @@\n",
    );
    patch.push_str(&"+new\n".repeat(40));
    patch.push_str(
        "diff --git a/gone.rs b/gone.rs\ndeleted file mode 100644\n--- a/gone.rs\n+++ /dev/null\n@@ -1,40 +0,0 @@\n",
    );
    patch.push_str(&"-gone\n".repeat(40));
    patch.push_str("diff --git a/old.rs b/moved.rs\nsimilarity index 100%\nrename from old.rs\nrename to moved.rs\n");
    patch
}

fn files() -> Vec<DiffFile> {
    DiffFile::parse(&patch()).expect("the patch above is well formed")
}

fn scroll(cx: &mut VisualTestContext, by: f32) {
    cx.simulate_event(ScrollEvent {
        position: point(px(200.), px(200.)),
        delta: ScrollDelta::Pixels(point(px(0.), px(by))),
        ..Default::default()
    });
    cx.run_until_parked();
}

#[test]
fn a_review_scrolls_under_its_files_headers() {
    let mut app = TestAppContext::single();
    app.update(gpui_kit::component::init);
    let headers = Headers::default();
    let state = app.new(|cx| DiffState::new(files(), cx));
    let window = app.open_window(size(px(800.), px(400.)), {
        let (state, headers) = (state.clone(), headers.clone());
        move |_, _| Review { state, headers }
    });
    let cx = &mut VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();

    // Deep in the first file, its header is out of the list but still drawn at the top.
    scroll(cx, -900.);
    headers.borrow_mut().clear();
    scroll(cx, -900.);
    assert!(headers.borrow().iter().any(|path| path == "long.rs"), "the file's header stays at the top");

    for mode in [DiffMode::Split, DiffMode::Unified] {
        state.update(cx, |state, cx| state.set_mode(mode, cx));
        cx.run_until_parked();
        // Through every file to the end, and back.
        for by in [-300., 300.] {
            for _ in 0..60 {
                scroll(cx, by);
            }
        }
    }

    // Files fold, open and change while one of them is under its header.
    scroll(cx, -900.);
    for folded in [true, false] {
        state.update(cx, |state, cx| state.set_file_collapsed("long.rs", folded, cx));
        cx.run_until_parked();
        scroll(cx, -300.);
    }
    state.update(cx, |state, cx| state.set_files(files().into_iter().skip(1), cx));
    cx.run_until_parked();
    scroll(cx, -300.);
    state.update(cx, |state, cx| state.set_files(Vec::new(), cx));
    cx.run_until_parked();
}

/// A patch of whole files, one hunk each: every line of `kept`, with the ones in `added` new.
fn whole(files: &[(&str, &[&str])]) -> Vec<DiffFile> {
    let mut patch = String::new();
    for (path, lines) in files {
        let new = lines.iter().filter(|line| line.starts_with('+')).count();
        let _ = writeln!(patch, "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}");
        let _ = writeln!(patch, "@@ -1,{} +1,{} @@", lines.len() - new, lines.len());
        for line in *lines {
            let _ = writeln!(patch, "{line}");
        }
    }
    DiffFile::parse(&patch).expect("the patch above is well formed")
}

/// Sixty lines named after `name`, the 40th of them new.
fn sixty(name: &str) -> Vec<String> {
    (1..=60).map(|line| format!("{}{name} {line}", if line == 40 { '+' } else { ' ' })).collect()
}

fn strs(lines: &[String]) -> Vec<&str> {
    lines.iter().map(String::as_str).collect()
}

/// A review of `a.rs` and `b.rs`, drawn, with line `line` of `b.rs` at the top.
fn reading_line(app: &mut TestAppContext, line: usize) -> (Entity<DiffState>, VisualTestContext) {
    app.update(gpui_kit::component::init);
    let state = app.new(|cx| DiffState::new(whole(&[("a.rs", &strs(&sixty("a"))), ("b.rs", &strs(&sixty("b")))]), cx));
    let window = app.open_window(size(px(800.), px(400.)), {
        let state = state.clone();
        move |_, _| Review { state, headers: Headers::default() }
    });
    let mut cx = VisualTestContext::from_window(window.into(), app);
    cx.run_until_parked();
    state.update(&mut cx, |state, cx| {
        state.scroll_to_line(DiffLinePosition::new("b.rs", DiffSide::Modified, line), cx);
    });
    cx.run_until_parked();
    (state, cx)
}

fn top(state: &Entity<DiffState>, cx: &mut VisualTestContext) -> Option<(String, usize)> {
    cx.run_until_parked();
    state.read_with(cx, |state, _| state.line_at_top().map(|line| (line.path().to_string(), line.line())))
}

#[test]
fn a_review_stays_where_it_was_read_as_its_files_change() {
    let mut app = TestAppContext::single();
    // Line 10 is far from the change: it shows because it was unfolded. GPUI scrolls it out from
    // under the pinned header, so the line at the very top is a few above it.
    let (state, mut cx) = reading_line(&mut app, 10);
    let cx = &mut cx;
    let (path, line) = top(&state, cx).expect("a line is at the top");
    assert_eq!(path, "b.rs");
    assert!((3..=10).contains(&line), "{line}");
    let update = |a: &[String], b: &[String], cx: &mut VisualTestContext| {
        let files = whole(&[("a.rs", &strs(a)), ("b.rs", &strs(b))]);
        state.update(cx, |state, cx| state.update_files(files, cx));
    };

    // Lines added above, in the file and in the one before it: the same line, at its new number.
    let (mut a, mut b) = (sixty("a"), sixty("b"));
    a.splice(5..5, ["+new".to_owned(), "+newer".to_owned()]);
    b.splice(2..2, ["+new".to_owned(), "+newer".to_owned(), "+newest".to_owned()]);
    update(&a, &b, cx);
    assert_eq!(top(&state, cx), Some(("b.rs".to_owned(), line + 3)));

    // Below: nothing moves.
    b.push("+last".to_owned());
    update(&a, &b, cx);
    assert_eq!(top(&state, cx), Some(("b.rs".to_owned(), line + 3)));

    // The line itself goes: the next one left.
    b.remove(line + 2);
    update(&a, &b, cx);
    assert_eq!(top(&state, cx), Some(("b.rs".to_owned(), line + 3)));
    state.read_with(cx, |state, _| assert_eq!(state.files()[1].additions(), 5));

    // A folded file stays folded.
    state.update(cx, |state, cx| state.set_file_collapsed("a.rs", true, cx));
    a.push("+last".to_owned());
    update(&a, &b, cx);
    state.read_with(cx, |state, _| assert!(state.is_file_collapsed("a.rs")));
    assert_eq!(top(&state, cx), Some(("b.rs".to_owned(), line + 3)));
}

#[test]
fn a_review_whose_file_goes_shows_the_next_one() {
    let mut app = TestAppContext::single();
    let (state, mut cx) = reading_line(&mut app, 10);
    let cx = &mut cx;
    let c = sixty("c");
    let three = [("a.rs", sixty("a")), ("b.rs", sixty("b")), ("c.rs", c.clone())];
    let three: Vec<(&str, Vec<&str>)> = three.iter().map(|(path, lines)| (*path, strs(lines))).collect();
    let files = |paths: &[&str]| {
        let kept: Vec<(&str, &[&str])> = three
            .iter()
            .filter(|(path, _)| paths.contains(path))
            .map(|(path, lines)| (*path, lines.as_slice()))
            .collect();
        whole(&kept)
    };
    state.update(cx, |state, cx| state.update_files(files(&["a.rs", "b.rs", "c.rs"]), cx));
    // Long enough that the last file can be at the top.
    state.update(cx, DiffState::expand_unchanged);
    assert_eq!(top(&state, cx).map(|(path, _)| path), Some("b.rs".to_owned()));
    state.update(cx, |state, cx| state.update_files(files(&["a.rs", "c.rs"]), cx));
    assert_eq!(top(&state, cx).map(|(path, _)| path), Some("c.rs".to_owned()));
    state.update(cx, |state, cx| state.update_files(Vec::new(), cx));
    assert_eq!(top(&state, cx), None);
}

/// The folds a review drew in its last frame: how many lines each hid, and what shows them.
type Folds = Rc<RefCell<Vec<(usize, Rc<dyn Fn(&mut gpui_kit::App)>)>>>;

struct Folding {
    state: Entity<DiffState>,
    folds: Folds,
}

impl Render for Folding {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let folds = self.folds.clone();
        div().size_full().child(Diff::new(&self.state).size_full().render_fold(move |_, hidden, expand, _, _| {
            folds.borrow_mut().push((hidden, expand));
            div().h(px(28.)).child(format!("{hidden} unchanged lines"))
        }))
    }
}

#[test]
fn a_review_draws_the_folds_between_a_changes_lines_and_opens_them() {
    let mut app = TestAppContext::single();
    app.update(gpui_kit::component::init);
    // One hunk of sixty lines, the 40th new: the unchanged lines before and after it fold inside it.
    let state = app.new(|cx| DiffState::new(whole(&[("a.rs", &strs(&sixty("a")))]), cx));
    let folds = Folds::default();
    // Tall enough that every line shows once the folds open.
    let window = app.open_window(size(px(800.), px(2000.)), {
        let (state, folds) = (state.clone(), folds.clone());
        move |_, _| Folding { state, folds }
    });
    let cx = &mut VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    // A frame can draw a row more than once: each fold counted once.
    let hidden = |folds: &Folds| {
        let mut hidden: Vec<usize> = folds.borrow().iter().map(|(hidden, _)| *hidden).collect();
        hidden.sort_unstable();
        hidden.dedup();
        hidden
    };
    // Lines 1 to 36 above the change and its three lines of context, 44 to 60 below.
    assert_eq!(hidden(&folds), [17, 36], "both folds are the review's");
    let first = folds.borrow().iter().position(|(hidden, _)| *hidden == 36).expect("the fold above the change");
    // Its callback shows the fold's lines, and the review draws the other alone.
    let expand = folds.borrow()[first].1.clone();
    folds.borrow_mut().clear();
    cx.update(|_, cx| expand(cx));
    cx.run_until_parked();
    // The rows in view are drawn again in the next frame, whatever was cached of them.
    folds.borrow_mut().clear();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert_eq!(hidden(&folds), [17]);
}

#[test]
fn lines_are_found_again_in_a_newer_reading() {
    let before = whole(&[("a.rs", &[" one", " two", "+three", " four"])]);
    let after = whole(&[("a.rs", &["+zero", " one", " two", " four", "+five"])]);
    let moved = |line| before[0].line_in(&after[0], DiffSide::Modified, line);
    assert_eq!(moved(2), Some(3));
    // Gone: the nearest left. Never there: nothing.
    assert_eq!(moved(3), Some(4));
    assert_eq!(moved(9), None);
    let range = DiffLineRange::new("a.rs", DiffSide::Modified, 1, 4);
    let now = before[0].range_in(&after[0], &range).map(|range| (range.start(), range.end()));
    assert_eq!(now, Some((2, 4)));
}
