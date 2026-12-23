//! Before files with unsaved changes close, however they do (their tab, ⌘W, their repository, the
//! window, Akyba itself), one question: save them, don't, or stay. A save that fails keeps the
//! question up, saying why, and the files open.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Duration;

use akyba_design::{color, space, text};
use gpui_kit::component::WindowExt as _;
use gpui_kit::{App, Entity, EntityId, ParentElement as _, StatefulInteractiveElement as _, Styled as _};
use gpui_kit::{Window, WindowId, div};

use objc2::runtime::{AnyClass, AnyObject, Sel};
use objc2::sel;

use crate::chrome;
use crate::editor::editor_view::{EditorView, Saving};
use crate::theme::TypeScale as _;
use crate::theme::{self, len};

/// How long a linked Mac has to say it saved a file.
const PATIENCE: Duration = Duration::from_secs(10);
/// How often its answer is looked for.
const LOOK: Duration = Duration::from_millis(50);

/// An open file with unsaved changes, and the editor it's open in.
#[derive(Clone)]
pub struct Unsaved {
    pub editor: Entity<EditorView>,
    pub file: EntityId,
    pub name: String,
    /// Its repository, whose formatter it's saved with.
    pub root: PathBuf,
}

type Then = Box<dyn Fn(&mut Window, &mut App)>;

/// What AppKit calls `applicationShouldTerminate:` as; it answers an `NSApplicationTerminateReply`.
type ShouldTerminate = extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> usize;

/// One question, while it's up.
struct Asked {
    files: Vec<Unsaved>,
    format: bool,
    /// What was being done: goes on once the files are saved, or given up.
    then: Then,
    saving: Cell<bool>,
    problem: RefCell<Option<String>>,
}

thread_local! {
    /// How many files have unsaved changes in each window.
    static COUNTS: RefCell<HashMap<WindowId, usize>> = RefCell::new(HashMap::new());
    /// Everything has been asked: Akyba is quitting.
    static QUITTING: Cell<bool> = const { Cell::new(false) };
    /// Where macOS's own way to quit goes to be asked about first.
    static ASK: RefCell<Option<async_channel::Sender<()>>> = const { RefCell::new(None) };
    /// The question that's up: another isn't put over it (⌘Q again, say).
    static UP: RefCell<Weak<Asked>> = const { RefCell::new(Weak::new()) };
}

/// Asks what to do with `files`, then does `then`, unless the answer is to stay. `format` saves them
/// with their project's formatter.
pub fn ask(
    files: Vec<Unsaved>,
    format: bool,
    then: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    if UP.with_borrow(|up| up.strong_count() > 0) {
        return;
    }
    let (saving, problem) = (Cell::new(false), RefCell::default());
    let asked = Rc::new(Asked { files, format, then: Box::new(then), saving, problem });
    UP.set(Rc::downgrade(&asked));
    window.open_dialog(cx, move |dialog, _, _| {
        let names: Vec<String> = asked.files.iter().map(|file| file.name.clone()).collect();
        let (title, stake) = akyba_core::files::unsaved::question(&names);
        let (dropped, saved, on_return) = (asked.clone(), asked.clone(), asked.clone());
        let words = div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_2))
            .text_scale(text::BODY)
            .child(div().text_color(theme::color(color::INK_MUTED)).child(stake))
            .children(asked.problem.borrow().clone().map(chrome::problem));
        let buttons = chrome::button_group(
            space::SPACE_3,
            [
                chrome::button("unsaved-cancel", "Cancel", false).on_click(|_, window, cx| window.close_dialog(cx)),
                chrome::button("unsaved-drop", "Don't save", false).on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    (dropped.then)(window, cx);
                }),
                chrome::button("unsaved-save", save_words(asked.saving.get(), asked.files.len()), true)
                    .on_click(move |_, window, cx| save(&saved, window, cx)),
            ],
        );
        let content = chrome::over_buttons_near(words, chrome::Above::Words, div().flex().justify_end().child(buttons));
        chrome::question(dialog, title, akyba_design::size::DIALOG_SMALL, content).on_ok(move |_, window, cx| {
            save(&on_return, window, cx);
            // It closes once they're saved.
            false
        })
    });
}

/// The save button's words: what it does to the files asked about, one or all of them.
fn save_words(saving: bool, files: usize) -> &'static str {
    match (saving, files) {
        (true, _) => "Saving…",
        (false, 1) => "Save",
        (false, _) => "Save all",
    }
}

/// Saves every file asked about, waits for the linked Macs among them to say so, and goes on.
fn save(asked: &Rc<Asked>, window: &mut Window, cx: &mut App) {
    if asked.saving.replace(true) {
        return;
    }
    asked.problem.take();
    for file in &asked.files {
        file.editor.update(cx, |editor, cx| editor.save_file(file.file, &file.root, asked.format, cx));
    }
    window.refresh();
    let asked = Rc::downgrade(asked);
    window
        .spawn(cx, async move |cx| {
            let mut waited = Duration::ZERO;
            loop {
                // Cancelled meanwhile: nothing goes on.
                let Some(asked) = asked.upgrade() else { return };
                let outcome = cx.update(|_, cx| outcome(&asked.files, waited >= PATIENCE, cx)).ok().flatten();
                if let Some(outcome) = outcome {
                    let _ = cx.update(|window, cx| {
                        asked.saving.set(false);
                        match outcome {
                            Ok(()) => {
                                window.close_dialog(cx);
                                (asked.then)(window, cx);
                            }
                            Err(why) => {
                                *asked.problem.borrow_mut() = Some(why);
                                window.refresh();
                            }
                        }
                    });
                    return;
                }
                drop(asked);
                cx.background_executor().timer(LOOK).await;
                waited += LOOK;
            }
        })
        .detach();
}

/// Whether the files are saved, or why one isn't; `None` while a linked Mac has yet to say, unless
/// it's `late`.
fn outcome(files: &[Unsaved], late: bool, cx: &App) -> Option<Result<(), String>> {
    let mut waiting = false;
    for file in files {
        match file.editor.read(cx).saving(file.file, cx) {
            Saving::Done => {}
            Saving::Failed(why) => return Some(Err(why)),
            Saving::Waiting if late => {
                return Some(Err(format!("Couldn't save {}: the other Mac doesn't answer.", file.name)));
            }
            Saving::Waiting => waiting = true,
        }
    }
    (!waiting).then_some(Ok(()))
}

/// Notes how many files have unsaved changes in `window`, for `may_quit`.
pub fn count(window: &Window, files: usize) {
    COUNTS.with_borrow_mut(|counts| counts.insert(window.window_handle().window_id(), files));
}

/// Quits without asking: everything has been.
pub fn quit(cx: &mut App) {
    QUITTING.set(true);
    cx.quit();
}

/// Has macOS ask before it quits Akyba itself: from the Dock, or as the Mac shuts down. Akyba's own
/// Quit asks on its way (`workspace::quit_asking`); these reach the app's delegate alone, which GPUI
/// doesn't answer for.
#[expect(unsafe_code, reason = "GPUI's app delegate has no method for this, so it's given one at run time")]
pub fn answer_macos(cx: &mut App) {
    let (ask, asked) = async_channel::unbounded();
    ASK.set(Some(ask));
    cx.spawn(async move |cx| {
        while asked.recv().await.is_ok() {
            cx.update(crate::workspace::quit_asking);
        }
    })
    .detach();
    let Some(delegate) = AnyClass::get(c"GPUIApplicationDelegate") else { return };
    // SAFETY: the method has the types AppKit documents for it (an NSApplicationTerminateReply is an
    // NSUInteger), and adding one to a registered class is what the runtime offers this for.
    unsafe {
        let answer = std::mem::transmute::<ShouldTerminate, objc2::runtime::Imp>(may_quit);
        let class = std::ptr::from_ref(delegate).cast_mut();
        objc2::ffi::class_addMethod(class, sel!(applicationShouldTerminate:), answer, c"Q@:@".as_ptr());
    }
}

/// `applicationShouldTerminate:`. Nothing of GPUI's is read here, since macOS may ask in the middle
/// of an update.
extern "C-unwind" fn may_quit(_: &AnyObject, _: Sel, _: *mut AnyObject) -> usize {
    const CANCEL: usize = 0;
    const NOW: usize = 1;
    let unsaved = COUNTS.with_borrow(|counts| counts.values().any(|files| *files > 0));
    if QUITTING.get() || !unsaved {
        return NOW;
    }
    ASK.with_borrow(|ask| {
        if let Some(ask) = ask {
            let _ = ask.try_send(());
        }
    });
    CANCEL
}
