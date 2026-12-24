//! Menus that open from a button: the New agent arrow, a pane's ⋯ and the repo's ⋯. They hold what
//! would otherwise be found only by typing in the command palette, grouped by where it applies.
//! Each item dispatches the same action the palette and the menu bar do, so all three stay in step.

use akyba_design::{color, radius, space};
use gpui_kit::{
    Action, Anchor, AnyElement, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, SharedString,
    StatefulInteractiveElement as _, Styled as _, anchored, canvas, deferred, div, prelude::FluentBuilder as _, px,
};

use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use akyba_design::icon;
use akyba_design::text;

/// One line of a menu: an icon (empty for none; `CHECK` for the picked one of a few choices, drawn
/// at its right end), what it does, and the action that does it. `None` is a separator.
pub type Item = Option<(&'static str, &'static str, Box<dyn Action>)>;

/// The icon of the picked line among choices: a check at the line's right end, not an icon.
pub const CHECK: &str = "check";

/// What a click on a fact does: opens what it names (a ticket, a pull request, a log).
pub type Open = Box<dyn Fn(&mut gpui_kit::Window, &mut gpui_kit::App)>;

/// Closes the menu, shared by a click outside it and every fact.
pub type Close = std::rc::Rc<dyn Fn(&mut gpui_kit::Window, &mut gpui_kit::App)>;

/// The same, held by the menu alone.
type WeakClose = std::rc::Weak<dyn Fn(&mut gpui_kit::Window, &mut gpui_kit::App)>;

/// A line about the work, above a menu's actions (the pane's ⋯ menu starts with them, under
/// "This work", as on the iPhone): its mark, what it is in a few words, a second line when there's
/// more to say, and what a click opens. Without `open` it is only read.
pub struct Fact {
    pub mark: AnyElement,
    pub words: SharedString,
    pub detail: Option<SharedString>,
    /// A word or two after the words, on their line (`Fact::tag`).
    pub tag: Option<SharedString>,
    pub open: Option<Open>,
    /// A section's title among the facts (`Fact::heading`), not a fact.
    pub heading: bool,
    /// The one picked among facts that pick one (`Fact::picked`): pressed, with a check at its end.
    pub picked: bool,
}

impl Fact {
    pub fn new(mark: impl IntoElement, words: impl Into<SharedString>) -> Self {
        Self {
            mark: mark.into_any_element(),
            words: words.into(),
            detail: None,
            tag: None,
            open: None,
            heading: false,
            picked: false,
        }
    }

    /// A section's title among the facts, as "This work" is above them all.
    pub fn heading(words: &'static str) -> Self {
        Self { heading: true, ..Self::new(div(), words) }
    }

    /// Marks the fact that's picked when the facts pick one, as a dropdown's value is: the line
    /// pressed and a check at its end, its own icon kept.
    #[must_use]
    pub fn picked(mut self, picked: bool) -> Self {
        self.picked = picked;
        self
    }

    #[must_use]
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// A word or two after the line's words, on their baseline, faint and the same size (`chrome::tag`):
    /// who wrote the changes, what a way of merging does. A longer thought is a `detail`, under them.
    #[must_use]
    pub fn tag(mut self, tag: impl Into<SharedString>) -> Self {
        self.tag = Some(tag.into());
        self
    }

    /// What the line does when it's a choice (a group to move to, a way to start): lit as the
    /// menu's actions are.
    #[must_use]
    pub fn act(self, act: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static) -> Self {
        self.open(act)
    }

    #[must_use]
    pub fn open(mut self, open: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static) -> Self {
        self.open = Some(Box::new(open));
        self
    }
}

/// The menu's lines, under the button that opened it, its right edge on the button's: `facts`
/// first (under `label`, as the pane's ⋯ puts them under "This work"), then `items`. `pick` gets the chosen action; `dismiss` is called
/// for a click outside, and after a fact is opened.
pub fn render(
    id: &'static str,
    label: Option<&'static str>,
    facts: Vec<Fact>,
    items: Vec<Item>,
    pick: impl Fn(Box<dyn Action>, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    dismiss: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    cx: &gpui_kit::App,
) -> AnyElement {
    render_layer(id, label, facts, items, pick, dismiss, MENU_LAYER, cx)
}

/// The layer every menu, dropdown and list that hangs is drawn on: gpui-kit's layer for what pops
/// up over dialogs, as its own selects do. A dialog is drawn at 10 and one more for each dialog
/// under it, so a ⋯ inside a dialog, or a dialog over another, opens over it rather than behind.
pub const MENU_LAYER: usize = gpui_kit::base::POPUP_PRIORITY;

/// A menu from a button inside a dialog: drawn over the dialog too.
pub fn render_in_dialog(
    id: &'static str,
    facts: Vec<Fact>,
    dismiss: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    cx: &gpui_kit::App,
) -> AnyElement {
    render_layer(id, None, facts, Vec::new(), |_, _, _| {}, dismiss, MENU_LAYER, cx)
}

/// How far a menu keeps from the window's edges.
const WINDOW_MARGIN: f32 = 8.; // off-scale: the window's own inset, as every list that hangs keeps

/// Where a menu's button was and how tall the menu was, in the frame drawn last.
#[derive(Clone, Copy, Default, PartialEq)]
struct Place {
    button_top: Pixels,
    button_bottom: Pixels,
    button_width: Pixels,
    menu: Pixels,
    window: Pixels,
    /// The top and foot of what it must stay inside: the dialog it's in, or else the window.
    area_top: Pixels,
    area_bottom: Pixels,
}

impl Place {
    /// Whether the menu opens upward: it doesn't fit under its button, and there's more room over
    /// it. Until it has been measured, it hangs down.
    fn up(self) -> bool {
        let gap = px(space::SPACE_1 + WINDOW_MARGIN);
        let (above, below) = self.rooms(gap);
        self.menu > below && above > below
    }

    /// The room over its button and under it, inside the dialog or window, less `gap`. A dialog
    /// too short to hold a few lines either way (New agent before its rows) lets what hangs in it
    /// run past its edge, over the window, rather than squeeze it into a sliver.
    fn rooms(self, gap: Pixels) -> (Pixels, Pixels) {
        let inside = (self.button_top - self.area_top - gap, self.area_bottom - self.button_bottom - gap);
        if inside.0.max(inside.1) >= px(akyba_design::size::ROW * 4.) {
            return inside;
        }
        (self.button_top - gap, self.window - self.button_bottom - gap)
    }
}

thread_local! {
    /// The top and foot of the dialog being drawn, while its content is, so what hangs in it stays
    /// inside it rather than running over the window behind.
    static FRAME: std::cell::Cell<Option<(Pixels, Pixels)>> = const { std::cell::Cell::new(None) };
}

/// Laid first in a dialog's frame: notes its top and foot for the lists that hang in it.
pub fn frame_start() -> impl IntoElement {
    canvas(move |bounds, _, _| FRAME.set(Some((bounds.top(), bounds.bottom()))), |_, (), _, _| {})
        .absolute()
        .top_0()
        .left_0()
        .size_full()
}

/// Laid last in a dialog's frame: what's drawn after it keeps within the window again.
pub fn frame_end() -> impl IntoElement {
    canvas(move |_, _, _| FRAME.set(None), |_, (), _, _| {}).absolute().size_0()
}

thread_local! {
    /// Each menu's place by its id, measured as it's drawn, so the next frame can open it upward.
    static PLACES: std::cell::RefCell<std::collections::HashMap<&'static str, Place>> =
        std::cell::RefCell::default();
}

thread_local! {
    /// How tall the window being drawn is, for menus that open where nothing was measured.
    static WINDOW_HEIGHT: std::cell::Cell<Pixels> = const { std::cell::Cell::new(px(0.)) };
    /// What closes each window's menu. Only the menu itself holds it, so it's gone once the menu is.
    static OPEN: std::cell::RefCell<std::collections::HashMap<gpui_kit::WindowId, WeakClose>> = std::cell::RefCell::default();
}

/// Notes the window being drawn, so its menus keep within it.
pub fn note_window(window: &gpui_kit::Window) {
    WINDOW_HEIGHT.set(window.viewport_size().height);
}

fn open_in(window: &gpui_kit::Window) -> Option<Close> {
    OPEN.with_borrow(|open| open.get(&window.window_handle().window_id())?.upgrade())
}

/// Whether a menu is open in `window`.
pub fn is_open(window: &gpui_kit::Window) -> bool {
    open_in(window).is_some()
}

/// Esc closes an open menu and goes no further: not to the terminal or the dialog under it.
pub fn close_on_escape(cx: &mut gpui_kit::App) {
    cx.intercept_keystrokes(|event, window, cx| {
        if event.keystroke.key == "escape"
            && !event.keystroke.modifiers.modified()
            && let Some(close) = open_in(window)
        {
            close(window, cx);
            window.refresh();
            cx.stop_propagation();
        }
    })
    .detach();
}

/// An element that marks `dismiss` as what closes the window's open menu, for Esc, while it's
/// drawn. Held weakly: once the menu that owns `dismiss` is gone, so is the mark.
pub fn mark_open(dismiss: &Close) -> impl gpui_kit::IntoElement {
    let open = std::rc::Rc::downgrade(dismiss);
    canvas(
        move |_, window, _| {
            OPEN.with_borrow_mut(|menus| menus.insert(window.window_handle().window_id(), open));
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_0()
}

/// How tall a menu from the button `id` may be: the room over or under it, whichever is more. One
/// with more lines scrolls.
pub fn room(id: &'static str) -> Pixels {
    let window = WINDOW_HEIGHT.get();
    let place = PLACES.with_borrow(|places| places.get(id).copied()).filter(|place| place.window == window);
    place.map_or(window - px(2. * WINDOW_MARGIN), |place| {
        let (above, below) = place.rooms(px(space::SPACE_1 + WINDOW_MARGIN));
        above.max(below)
    })
}

/// Whether what hangs off the button or field `id` opens upward, for want of room under it.
pub fn opens_up(id: &'static str) -> bool {
    PLACES.with_borrow(|places| places.get(id).is_some_and(|place| place.up()))
}

/// How wide the button or field `id` was drawn last, for a list as wide as it is.
pub fn width_over(id: &'static str) -> Pixels {
    PLACES.with_borrow(|places| places.get(id).map_or(px(0.), |place| place.button_width))
}

/// Laid over what hangs, measures how tall it is; one that now fits the other way is drawn again.
pub fn measure_hung(id: &'static str) -> impl IntoElement {
    let up = opens_up(id);
    canvas(
        move |bounds, window, _| {
            let place = PLACES.with_borrow_mut(|places| {
                let place = places.entry(id).or_default();
                place.menu = bounds.size.height;
                *place
            });
            if place.up() != up {
                window.refresh();
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Laid over the button or field something hangs off, measures where it is, for the next frame.
pub fn measure_button(id: &'static str) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            let wider = PLACES.with_borrow_mut(|places| {
                let place = places.entry(id).or_default();
                place.button_top = bounds.top();
                place.button_bottom = bounds.bottom();
                place.window = window.viewport_size().height;
                (place.area_top, place.area_bottom) = FRAME.get().unwrap_or((px(0.), place.window));
                std::mem::replace(&mut place.button_width, bounds.size.width) != bounds.size.width
            });
            if wider {
                window.refresh();
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

#[expect(clippy::too_many_arguments, reason = "render's, and the layer it's drawn on")]
fn render_layer(
    id: &'static str,
    label: Option<&'static str>,
    facts: Vec<Fact>,
    items: Vec<Item>,
    pick: impl Fn(Box<dyn Action>, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    dismiss: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    layer: usize,
    cx: &gpui_kit::App,
) -> AnyElement {
    let up = opens_up(id);
    let list = lines_with(id, label, facts, items, pick, dismiss, cx).child(measure_hung(id));
    // 4 clear of the button, as every list that hangs keeps (a dropdown's, a chip's). Padding, not
    // a margin: the window's edge keeps its distance from the gap and the menu both.
    let gap = len(space::SPACE_1);
    let held = if up { div().pb(gap).child(list) } else { div().pt(gap).child(list) };
    // A point at the button's bottom right, from which the menu hangs, or its top right, over which
    // it stands when there's no room under it; drawn above everything.
    let point = if up { div().absolute().bottom_full().right_0() } else { div().absolute().top_full().right_0() };
    let anchor = if up { Anchor::BottomRight } else { Anchor::TopRight };
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .child(measure_button(id))
        .child(
            point.child(
                deferred(anchored().anchor(anchor).snap_to_window_with_margin(px(WINDOW_MARGIN)).child(held))
                    .with_priority(layer),
            ),
        )
        .into_any_element()
}

/// Facts that act, at `position` in the window, where a right click opened them.
pub fn facts_at(
    id: &'static str,
    facts: Vec<Fact>,
    position: gpui_kit::Point<gpui_kit::Pixels>,
    dismiss: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    cx: &gpui_kit::App,
) -> AnyElement {
    let list = lines_with(id, None, facts, Vec::new(), |_, _, _| {}, dismiss, cx);
    deferred(anchored().position(position).snap_to_window_with_margin(px(8.)).child(list))
        .with_priority(MENU_LAYER)
        .into_any_element()
}

/// The menu's lines above the button that opened it, its left edge on the button's: for a button
/// at the window's foot.
pub fn render_above(
    id: &'static str,
    items: Vec<Item>,
    pick: impl Fn(Box<dyn Action>, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    dismiss: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    cx: &gpui_kit::App,
) -> AnyElement {
    let list = lines(id, items, pick, dismiss, cx);
    above(list.mb(len(space::SPACE_1)).into_any_element())
}

/// Something drawn above the element it's in, its left edge on that element's, over everything.
pub fn above(content: AnyElement) -> AnyElement {
    div()
        .absolute()
        .bottom_full()
        .left_0()
        .child(
            deferred(anchored().anchor(Anchor::BottomLeft).snap_to_window_with_margin(px(8.)).child(content))
                .with_priority(MENU_LAYER),
        )
        .into_any_element()
}

/// The menu's lines at `position` in the window, where a right click opened it.
pub fn render_at(
    id: &'static str,
    items: Vec<Item>,
    position: gpui_kit::Point<gpui_kit::Pixels>,
    pick: impl Fn(Box<dyn Action>, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    dismiss: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    cx: &gpui_kit::App,
) -> AnyElement {
    render_at_off(id, items, &[], position, pick, dismiss, cx)
}

/// The same, with the lines at `off` (their places among `items`) drawn off: there, so the menu
/// keeps its shape, but faint, still under the pointer, and doing nothing.
pub fn render_at_off(
    id: &'static str,
    items: Vec<Item>,
    off: &[usize],
    position: gpui_kit::Point<gpui_kit::Pixels>,
    pick: impl Fn(Box<dyn Action>, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    dismiss: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    cx: &gpui_kit::App,
) -> AnyElement {
    let list = lines_off(id, None, Vec::new(), items, off, pick, dismiss, cx);
    deferred(anchored().position(position).snap_to_window_with_margin(px(8.)).child(list))
        .with_priority(MENU_LAYER)
        .into_any_element()
}

pub fn lines(
    id: &'static str,
    items: Vec<Item>,
    pick: impl Fn(Box<dyn Action>, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    dismiss: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    cx: &gpui_kit::App,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    lines_with(id, None, Vec::new(), items, pick, dismiss, cx)
}

/// A fact's line: its mark, its words and second line, drawn as every menu line is
/// (`chrome::menu_row`): a fill under the pointer when it opens or chooses something.
fn fact_line(index: usize, fact: Fact, close: Close) -> AnyElement {
    let Fact { mark, words, detail, tag, open, heading, picked } = fact;
    if heading {
        return chrome::menu_label(words).into_any_element();
    }
    let words = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        // Each line as tall as its letters, so a name and its second line read as one.
        .child(chrome::name_with_tag(words, tag).line_height(px(text::LABEL.size)).text_color(chrome::row_name()))
        .children(detail.map(|detail| {
            div()
                .mt(px(2.)) // off-scale: the tight gap between a name and its second line
                .text_scale(text::META)
                .line_height(px(text::META.size))
                .text_color(theme::color(color::INK_MUTED))
                .child(detail)
        }));
    // The mark centred on the words, as a menu item's icon is: on the one line, or between the two
    // of a fact with a second line. Only read, nothing lights under the pointer.
    let line = match &open {
        Some(_) => chrome::menu_row(("menu-fact", index), picked),
        None => chrome::menu_line(("menu-fact", index)),
    }
    .py(len(space::SPACE_3))
    .child(div().flex().flex_none().items_center().child(mark))
    .child(words)
    .children(picked.then(chrome::menu_check));
    match open {
        Some(open) => line
            .on_click(move |_, window, cx| {
                open(window, cx);
                close(window, cx);
            })
            .into_any_element(),
        None => line.into_any_element(),
    }
}

/// The menu's lines: `facts` (under `label`, when there is one), then `items`.
pub fn lines_with(
    id: &'static str,
    label: Option<&'static str>,
    facts: Vec<Fact>,
    items: Vec<Item>,
    pick: impl Fn(Box<dyn Action>, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    dismiss: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    cx: &gpui_kit::App,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    lines_off(id, label, facts, items, &[], pick, dismiss, cx)
}

/// `lines_with`, the lines at `off` drawn off (`render_at_off`).
#[allow(clippy::too_many_arguments)] // one menu's whole description, as `lines_with` takes it, and what's off
fn lines_off(
    id: &'static str,
    label: Option<&'static str>,
    facts: Vec<Fact>,
    items: Vec<Item>,
    off: &[usize],
    pick: impl Fn(Box<dyn Action>, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    dismiss: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    cx: &gpui_kit::App,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let pick = std::rc::Rc::new(pick);
    let dismiss: Close = std::rc::Rc::new(dismiss);
    let outside = dismiss.clone();
    // The card stays as its lines scroll inside it.
    let card = chrome::floating(div())
        .id(id)
        .max_h(room(id))
        .child(mark_open(&dismiss))
        .flex()
        .flex_col()
        .min_w(px(240.))
        .max_w(px(440.)) // off-scale: a menu grows with its words from 240 to 440
        .rounded(theme::corner(radius::RADIUS_MD))
        .occlude()
        .on_mouse_down_out(move |_, window, cx| outside(window, cx));
    let mut list = chrome::menu_list();
    if !facts.is_empty() {
        list = list.children(label.map(chrome::menu_label));
        for (index, fact) in facts.into_iter().enumerate() {
            list = list.child(fact_line(index, fact, dismiss.clone()));
        }
        // A line between the facts and the actions, only when actions follow.
        if !items.is_empty() {
            list = list.child(chrome::menu_separator());
        }
    }
    // A menu of choices alone (Unified or Side by side) keeps no icon column: its words start where
    // a dropdown's do, and the picked one's check stands at the right end.
    let choices_only = items.iter().flatten().all(|(icon, _, _)| icon.is_empty() || *icon == CHECK);
    for (index, item) in items.into_iter().enumerate() {
        let Some((icon, label, action)) = item else {
            list = list.child(chrome::menu_separator());
            continue;
        };
        let pick = pick.clone();
        let is_off = off.contains(&index);
        // A line that's off is read only: nothing lights under the pointer, its words and icon faint.
        let (line, ink, icon_ink) = if is_off {
            (chrome::menu_line(("menu-item", index)), color::INK_FAINT, color::INK_FAINT)
        } else {
            (chrome::menu_row(("menu-item", index), false), color::INK, color::INK_MUTED)
        };
        list = list.child(
            line.text_color(theme::color(ink))
                // An empty icon, or a check (drawn at the right), keeps the line's words in step with
                // the others' beside their icons.
                .when(!choices_only, |line| {
                    line.child(if icon.is_empty() || icon == CHECK {
                        div().size(px(icon::MD)).flex_none().into_any_element()
                    } else {
                        chrome::icon(icon, icon::MD, theme::color(icon_ink)).into_any_element()
                    })
                })
                .child(chrome::row_words(div().flex_1()).child(label))
                // Its shortcut, as macOS menus show it, so the keys are learned by using the menu.
                .children(shortcut(action.as_ref(), cx).map(chrome::menu_shortcut))
                .when(icon == CHECK, |line| line.child(chrome::menu_check()))
                .when(!is_off, |line| line.on_click(move |_, window, cx| pick(action.boxed_clone(), window, cx))),
        );
    }
    card.child(div().id("menu-scroll").flex().flex_col().min_h_0().overflow_y_scroll().child(list))
}

/// The keys that do `action` now (the person's own, when they changed them), written as macOS
/// writes them (⌘N).
fn shortcut(action: &dyn Action, cx: &gpui_kit::App) -> Option<String> {
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    let binding = keymap.bindings_for_action(action).last()?;
    let keystroke = binding.keystrokes().first()?;
    let keys = gpui_kit::component::kbd::Kbd::format(gpui_kit::AsKeystroke::as_keystroke(keystroke));
    // Escape as macOS menus write it, not as a symbol few people know, and Return in the thin
    // arrow the rest of Akyba uses.
    Some(if keys == "⎋" { "Esc".to_owned() } else { keys.replace(['⏎', '↵'], "↩") })
}
