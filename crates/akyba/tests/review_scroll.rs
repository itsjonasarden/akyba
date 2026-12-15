//! A review scrolls, changes its layout and folds without reading its state while it's being drawn:
//! GPUI panics on that, and a panic while drawing closes Akyba and every terminal in it.
use std::{cell::RefCell, fmt::Write as _, rc::Rc};

use gpui_kit::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, ScrollDelta, ScrollWheelEvent,
    Styled as _, TestAppContext, VisualTestContext, Window,
    component::diff::{Diff, DiffFile, DiffMode, DiffState},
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
    cx.simulate_event(ScrollWheelEvent {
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
