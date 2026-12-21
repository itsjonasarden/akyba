//! Choosing one value: a dropdown that keeps its own open state, and the lists it and a field's
//! suggestions open.

use akyba_design::{Choices, color, space};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _, px,
};

use crate::chrome::{
    CONTROL_HEIGHT, MENU_INSET, agent_mark, dropdown_row_with, dropdown_with, floating, look, menu_label, menu_list,
};
use crate::theme::{self, len};
use akyba_design::icon;

/// A dropdown's open list, hung under it and drawn over a dialog: `search` on top when it's given
/// (for a long list), then the values, scrolling past a few. It never leaves the dialog or window
/// it's in: it stands on the field when there's more room over it, and scrolls sooner when neither
/// side has room for it all. The field has to be `relative`, with this its child. A click outside
/// closes it.
pub fn dropdown_list(
    id: &'static str,
    search: Option<AnyElement>,
    rows: Vec<AnyElement>,
    dismiss: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    dropdown_list_sized(id, search, rows, px(look().control_column), dismiss)
}

/// A dropdown's open list as wide as its field, `width`.
pub fn dropdown_list_sized(
    id: &'static str,
    search: Option<AnyElement>,
    rows: Vec<AnyElement>,
    width: Pixels,
    dismiss: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    hung_list(id, search, rows, width, false, dismiss)
}

/// A dropdown's open list hung from the right edge of what opened it: for a chip at a field's end,
/// whose list would otherwise run past the dialog.
pub fn dropdown_list_from_end(
    id: &'static str,
    rows: Vec<AnyElement>,
    width: Pixels,
    dismiss: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    hung_list(id, None, rows, width, true, dismiss)
}

fn hung_list(
    id: &'static str,
    search: Option<AnyElement>,
    rows: Vec<AnyElement>,
    width: Pixels,
    from_end: bool,
    dismiss: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    // Esc closes the list alone, not the dialog it's drawn over.
    let dismiss: crate::shell::menu::Close = std::rc::Rc::new(dismiss);
    let up = crate::shell::menu::opens_up(id);
    // Seven values, or fewer where the dialog or window has less room, past the search and the gap.
    let searched = if search.is_some() { len(CONTROL_HEIGHT + 2. * space::SPACE_1) } else { px(0.) };
    let tallest =
        (px(akyba_design::size::ROW * 7.) + px(2.)).min(crate::shell::menu::room(id) - searched - len(space::SPACE_1));
    // Its rows meet one under another and run to the edge's inner side (`menu_list`), so a row's
    // fill runs the list's full width, as a group row's does the sidebar's. The search keeps an inset.
    let list = floating(div())
        .id(id)
        .flex()
        .flex_col()
        .w(width)
        .occlude()
        .child(crate::shell::menu::mark_open(&dismiss))
        .on_mouse_down_out(move |_, window, cx| dismiss(window, cx))
        .children(search.map(|search| div().p(len(space::SPACE_1)).child(search)))
        .child(
            div()
                .id((id, 1_usize))
                .flex()
                .flex_col()
                .max_h(tallest)
                .overflow_y_scroll()
                .child(menu_list().children(rows)),
        )
        .child(crate::shell::menu::measure_hung(id));
    let (point, anchor) = match (up, from_end) {
        (true, false) => (div().absolute().bottom_full().left_0(), gpui_kit::Anchor::BottomLeft),
        (false, false) => (div().absolute().top_full().left_0(), gpui_kit::Anchor::TopLeft),
        (true, true) => (div().absolute().bottom_full().right_0(), gpui_kit::Anchor::BottomRight),
        (false, true) => (div().absolute().top_full().right_0(), gpui_kit::Anchor::TopRight),
    };
    // The gap from its field, on whichever side it hangs (a margin is lost on a list standing up).
    let list = div().map(|gap| if up { gap.pb(len(space::SPACE_1)) } else { gap.pt(len(space::SPACE_1)) }).child(list);
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .child(crate::shell::menu::measure_button(id))
        .child(
            point.child(
                gpui_kit::deferred(gpui_kit::anchored().anchor(anchor).snap_to_window_with_margin(px(8.)).child(list))
                    .with_priority(crate::shell::menu::MENU_LAYER),
            ),
        )
        .into_any_element()
}

/// How many rows a field's list shows before it scrolls.
const FIELD_LIST_ROWS: f32 = 8.;

/// The list under a search field as it's typed in: hung off the field's bottom edge (or standing on
/// its top one, with no room under it), as wide as the field, over whatever is there, so nothing on
/// the page moves for it. As tall as its rows, up to eight, then it scrolls (`scroll` keeps the
/// selected one in view). The field has to be `relative`, with this its child. A click outside
/// closes it.
pub fn field_list(
    id: &'static str,
    rows: Vec<AnyElement>,
    scroll: &gpui_kit::ScrollHandle,
    dismiss: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let up = crate::shell::menu::opens_up(id);
    let dismiss: crate::shell::menu::Close = std::rc::Rc::new(dismiss);
    let list = floating(div())
        .id(id)
        .child(crate::shell::menu::mark_open(&dismiss))
        .w(crate::shell::menu::width_over(id))
        .occlude()
        .on_mouse_down_out(move |_, window, cx| dismiss(window, cx))
        .child(
            div()
                .id((id, 1_usize))
                .flex()
                .flex_col()
                .max_h(px(akyba_design::size::ROW * FIELD_LIST_ROWS) + px(2.))
                .overflow_y_scroll()
                .track_scroll(scroll)
                .child(menu_list().children(rows)),
        )
        .child(crate::shell::menu::measure_hung(id));
    // 4 clear of the field, as every floating list hangs from what opened it.
    let (point, anchor) = if up {
        (div().absolute().bottom_full().pb(len(space::SPACE_1)), gpui_kit::Anchor::BottomLeft)
    } else {
        (div().absolute().top_full().pt(len(space::SPACE_1)), gpui_kit::Anchor::TopLeft)
    };
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .child(crate::shell::menu::measure_button(id))
        .child(
            point.left_0().child(
                gpui_kit::deferred(gpui_kit::anchored().anchor(anchor).snap_to_window_with_margin(px(8.)).child(list))
                    .with_priority(crate::shell::menu::MENU_LAYER),
            ),
        )
        .into_any_element()
}

/// A value to choose in a `choice`: its words, and an agent's mark before them when it names one.
#[derive(Clone)]
pub struct Choice {
    pub label: SharedString,
    pub agent: Option<akyba_core::agents::Agent>,
    /// The section it's listed under in a long list (a model's family): a label over the first
    /// value of each.
    pub section: Option<SharedString>,
}

impl Choice {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self { label: label.into(), agent: None, section: None }
    }

    pub fn agent(agent: akyba_core::agents::Agent) -> Self {
        Self { label: agent.name().into(), agent: Some(agent), section: None }
    }

    /// The same, listed under `section`.
    #[must_use]
    pub fn in_section(self, section: impl Into<SharedString>) -> Self {
        Self { section: Some(section.into()), ..self }
    }
}

/// A section's label in a choice's list: a menu's section title (`menu_label`) over its first
/// value, lined up with the values' words past the column their check sits in.
fn choice_section(words: SharedString) -> AnyElement {
    // The list's 1px is part of the inset, as a menu line's.
    menu_label(words).flex_none().pl(len(MENU_INSET + icon::SM + space::SPACE_2) - px(1.)).into_any_element()
}

/// The open choice, and the one a click outside just closed with when.
type OpenChoice = (Option<SharedString>, Option<(SharedString, std::time::Instant)>);

thread_local! {
    /// Which choice's list is open (one at a time, as only one can be under the pointer), and the
    /// one a click outside just closed, with when: the click on its own field that closed it must
    /// not open it again.
    // `AKYBA_CHOICE_OPEN=<id>` opens that choice's list from the start, for a spike's picture.
    static OPEN_CHOICE: std::cell::RefCell<OpenChoice> =
        std::cell::RefCell::new((std::env::var("AKYBA_CHOICE_OPEN").ok().map(SharedString::from), None));
}

/// One value out of several: a dropdown that keeps its own open state, so a view only says what
/// the values are, which is chosen, and what picking one does. As wide as the settings' controls
/// unless `width` says otherwise. Every choice of one value in Akyba is one of these; only on and
/// off is a switch.
pub fn choice(
    id: impl Into<SharedString>,
    values: &[Choice],
    current: usize,
    width: Option<Pixels>,
    pick: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let Choices::Dropdown = look().choices;
    let id: SharedString = id.into();
    let open = OPEN_CHOICE.with(|open| open.borrow().0.as_ref() == Some(&id));
    let width = width.unwrap_or_else(|| px(look().control_column));
    let mark = |agent: Option<akyba_core::agents::Agent>, ink| {
        agent.map(|agent| agent_mark(agent, icon::SM, theme::color(ink)).into_any_element())
    };
    let shown = values.get(current).cloned().unwrap_or_else(|| Choice::new(""));
    let toggled = id.clone();
    let field = dropdown_with(ElementId::Name(id.clone()), mark(shown.agent, color::INK), shown.label, open)
        .w(width)
        .on_click(move |_, window, _| {
            OPEN_CHOICE.with(|open| {
                let mut open = open.borrow_mut();
                let just_closed =
                    open.1.as_ref().is_some_and(|(closed, at)| *closed == toggled && at.elapsed().as_millis() < 400);
                open.0 = (open.0.as_ref() != Some(&toggled) && !just_closed).then(|| toggled.clone());
                open.1 = None;
            });
            window.refresh();
        });
    if !open {
        return field.into_any_element();
    }
    let pick = std::rc::Rc::new(pick);
    let rows = values
        .iter()
        .enumerate()
        .flat_map(|(index, value)| {
            let pick = pick.clone();
            // A section's label over the first of its values.
            let starts = value
                .section
                .as_ref()
                .filter(|section| index == 0 || values[index - 1].section.as_ref() != Some(*section));
            let label = starts.cloned().map(choice_section);
            let row = dropdown_row_with(
                ElementId::NamedInteger(id.clone(), index as u64),
                mark(value.agent, color::INK),
                value.label.clone(),
                index == current,
            )
            .on_click(move |_, window, cx| {
                OPEN_CHOICE.with(|open| open.borrow_mut().0 = None);
                pick(index, window, cx);
                window.refresh();
            })
            .into_any_element();
            label.into_iter().chain([row])
        })
        .collect();
    let closed = id.clone();
    field
        .child(dropdown_list_sized("choice-list", None, rows, width, move |window, _| {
            OPEN_CHOICE.with(|open| {
                let mut open = open.borrow_mut();
                if open.0.as_ref() == Some(&closed) {
                    open.0 = None;
                    open.1 = Some((closed.clone(), std::time::Instant::now()));
                }
            });
            window.refresh();
        }))
        .into_any_element()
}
