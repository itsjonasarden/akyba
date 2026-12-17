//! Menus that open from a button: the New agent arrow, a pane's ⋯ and the repo's ⋯. They hold what
//! would otherwise be found only by typing in the command palette, grouped by where it applies.
//! Each item dispatches the same action the palette and the menu bar do, so all three stay in step.

use akyba_design::{color, radius, space};
use gpui_kit::{
    Action, Anchor, AnyElement, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    SharedString, StatefulInteractiveElement as _, Styled as _, anchored, canvas, deferred, div,
    prelude::FluentBuilder as _, px,
};

use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use akyba_design::icon;
use akyba_design::text;

/// One line of a menu: an icon (empty for none), what it does, and the action that does it. `None`
/// is a separator.
pub type Item = Option<(&'static str, &'static str, Box<dyn Action>)>;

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
    pub open: Option<Open>,
    /// A section's title among the facts (`Fact::heading`), not a fact.
    pub heading: bool,
    /// A choice to make (`Fact::act`), lit under the pointer as a menu's actions are, rather than
    /// a fact about the work outlined.
    pub choice: bool,
}

impl Fact {
    pub fn new(mark: impl IntoElement, words: impl Into<SharedString>) -> Self {
        Self {
            mark: mark.into_any_element(),
            words: words.into(),
            detail: None,
            open: None,
            heading: false,
            choice: false,
        }
    }

    /// A section's title among the facts, as "This work" is above them all.
    pub fn heading(words: &'static str) -> Self {
        Self { heading: true, ..Self::new(div(), words) }
    }

    #[must_use]
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// What the line does when it's a choice (a group to move to, a way to start): lit as the
    /// menu's actions are.
    #[must_use]
    pub fn act(self, act: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static) -> Self {
        Self { choice: true, ..self.open(act) }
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

/// The layer every menu is drawn on: above a dialog (which the main window's lists are under),
/// as a dropdown's list is, so a ⋯ inside a dialog opens over it rather than behind.
const MENU_LAYER: usize = 10;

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
}

impl Place {
    /// Whether the menu opens upward: it doesn't fit under its button, and there's more room over
    /// it. Until it has been measured, it hangs down.
    fn up(self) -> bool {
        let gap = px(space::SPACE_2 + WINDOW_MARGIN);
        let below = self.window - self.button_bottom - gap;
        let above = self.button_top - gap;
        self.menu > below && above > below
    }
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
fn room(id: &'static str) -> Pixels {
    let window = WINDOW_HEIGHT.get();
    let place = PLACES.with_borrow(|places| places.get(id).copied()).filter(|place| place.window == window);
    place.map_or(window - px(2. * WINDOW_MARGIN), |place| {
        let gap = px(space::SPACE_2 + WINDOW_MARGIN);
        (window - place.button_bottom - gap).max(place.button_top - gap)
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
    // Clear of the strip the button sits in (whose padding is SPACE_1), so the menu's edge never
    // lies on a header's line or the button's own edge. Padding, not a margin: the window's edge
    // keeps its distance from the gap and the menu both.
    let gap = len(space::SPACE_2);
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
    let list = lines(id, items, pick, dismiss, cx);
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

/// A section's label: small words above its lines.
fn section_label(words: &'static str) -> impl IntoElement {
    div()
        .px(len(space::SPACE_2))
        .pt(len(space::SPACE_1))
        .pb(len(space::SPACE_0))
        .text_scale(text::META)
        .text_color(theme::color(color::INK_FAINT))
        .child(words)
}

/// A fact's line: its mark, its words and second line; outlined under the pointer when it opens
/// something.
fn fact_line(index: usize, fact: Fact, close: Close) -> AnyElement {
    let Fact { mark, words, detail, open, heading, choice } = fact;
    if heading {
        return div()
            .px(len(space::SPACE_2))
            .pt(len(space::SPACE_2))
            .pb(len(space::SPACE_0))
            .text_scale(text::META)
            .text_color(theme::color(color::INK_FAINT))
            .child(words)
            .into_any_element();
    }
    // The mark centred on the words, as a menu item's icon is: on the one line, or between the two
    // of a fact with a second line.
    let line = div()
        .id(("menu-fact", index))
        .flex()
        .items_center()
        .gap(len(space::SPACE_3))
        .min_h(len(chrome::CONTROL_HEIGHT))
        .px(len(space::SPACE_2))
        .pt(len(space::SPACE_2))
        // Rajdhani leaves more room above its capitals than its words use below: 2px more at the
        // foot makes a two-line fact look evenly padded, as on the iPhone.
        .pb(len(space::SPACE_2) + px(2.))
        .text_scale(text::LABEL)
        .child(div().flex().flex_none().items_center().child(mark))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                // Each line as tall as its letters, so a name and its second line read as one.
                .child(div().line_height(px(text::LABEL.size)).text_color(chrome::row_name(false)).child(words))
                .children(detail.map(|detail| {
                    div()
                        .mt(px(2.)) // off-scale: the tight gap between a name and its second line
                        .text_scale(text::META)
                        .line_height(px(text::META.size))
                        .text_color(theme::color(color::INK_MUTED))
                        .child(detail)
                })),
        );
    match open {
        Some(open) if choice => line
            .cursor_pointer()
            .rounded(theme::corner(radius::RADIUS_SM))
            .hover(|s| s.bg(theme::fill_hover()))
            .on_click(move |_, window, cx| {
                open(window, cx);
                close(window, cx);
            })
            .into_any_element(),
        Some(open) => line
            .cursor_pointer()
            .relative()
            .group("menu-fact")
            .child(chrome::hover_outline("menu-fact"))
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
        .max_w(px(akyba_design::size::DIALOG_SMALL))
        .rounded(theme::corner(radius::RADIUS_MD))
        .occlude()
        .on_mouse_down_out(move |_, window, cx| outside(window, cx));
    let mut list = div().flex().flex_col().flex_none().p(len(space::SPACE_1));
    if !facts.is_empty() {
        list = list.children(label.map(section_label));
        for (index, fact) in facts.into_iter().enumerate() {
            list = list.child(fact_line(index, fact, dismiss.clone()));
        }
        // A line between the facts and the actions, only when actions follow.
        if !items.is_empty() {
            list = list.child(
                div().h(px(1.)).mx(len(space::SPACE_2)).my(len(space::SPACE_1)).bg(crate::chrome::line::inside()),
            );
        }
    }
    for (index, item) in items.into_iter().enumerate() {
        let Some((icon, label, action)) = item else {
            list = list.child(
                div().h(px(1.)).mx(len(space::SPACE_2)).my(len(space::SPACE_1)).bg(crate::chrome::line::inside()),
            );
            continue;
        };
        let pick = pick.clone();
        list = list.child(
            div()
                .id(("menu-item", index))
                .flex()
                .items_center()
                .gap(len(space::SPACE_3))
                .h(len(chrome::CONTROL_HEIGHT))
                .px(len(space::SPACE_2))
                .rounded(theme::corner(radius::RADIUS_SM))
                .cursor_pointer()
                .map(|line| {
                    // As a choice list: the line under the pointer outlined.
                    let akyba_design::Menus::Outline = chrome::look().menus;
                    line.relative().group("menu-line").child(chrome::hover_outline("menu-line"))
                })
                .text_scale(text::LABEL)
                .font_weight(FontWeight::NORMAL)
                .text_color(theme::color(color::INK))
                // An empty icon keeps the line's words in step with the others (an unpicked choice beside a
                // picked one's check).
                .child(if icon.is_empty() {
                    div().size(px(icon::MD)).flex_none().into_any_element()
                } else {
                    chrome::icon(icon, icon::MD, theme::color(color::INK_MUTED)).into_any_element()
                })
                .child(div().flex_1().child(label))
                // Its shortcut, as macOS menus show it, so the keys are learned by using the menu.
                .children(shortcut(action.as_ref(), cx).map(|keys| {
                    div()
                        .pl(len(space::SPACE_4))
                        .text_scale(text::META)
                        .text_color(theme::color(color::INK_FAINT))
                        .child(keys)
                }))
                .on_click(move |_, window, cx| pick(action.boxed_clone(), window, cx)),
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
