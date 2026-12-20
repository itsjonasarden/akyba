//! The card that rises from the status bar when an account passes 90% of a limit, and again at 95%:
//! which account and how close, when it resets, and where its agents can go on. What to tell of is
//! `akyba_core::agents::limits::nearing`'s to say; this draws it and does what's picked.

use akyba_core::agents::limits::{self, Choice, Nearing};
use akyba_design::{color, icon, space, text};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use crate::chrome;
use crate::shell::menu;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};

/// The account to tell of now, when there is one: none in a run nobody may see.
pub fn now(settings: &crate::settings::Settings, cx: &App) -> Option<Nearing> {
    if crate::spike::is_hidden() {
        return None;
    }
    let standings = crate::agents::limits::standings(settings, cx);
    limits::nearing(&standings, crate::agents::usage::put_away(cx)?, crate::agents::usage::unix_now())
}

/// Puts the card away at its mark, in every window: it comes back at 95%, then with the next window.
fn put_away(nearing: &Nearing, cx: &mut App) {
    crate::agents::usage::put_away_at(&nearing.whose, &nearing.limit, nearing.mark, cx);
}

/// Carries the account's agents on in `to`: every pane on it resumes its session there (one at work
/// once its turn ends), and new agents start there.
fn continue_in(nearing: &Nearing, to: &Choice, cx: &mut App) {
    put_away(nearing, cx);
    let (agent, from, used) = (nearing.agent, nearing.account.clone(), limits::whole(nearing.limit.percent));
    let limit = limits::words(&nearing.limit.label);
    let workspaces = crate::workspace::all();
    if let Some((_, first)) = workspaces.first() {
        let account = to.account.clone();
        first.update(cx, |workspace, cx| {
            workspace.change_settings(|settings| _ = settings.default_accounts.insert(agent, account), cx);
        });
    }
    if !to.resumes {
        return;
    }
    for (_, workspace) in workspaces {
        workspace.update(cx, |workspace, cx| workspace.move_near(agent, &from, to, &limit, used, cx));
    }
}

/// The card: what's near, when it resets, and Continue in the first account that can (its others in
/// a list beside it) and Not now; only OK when there's nowhere to go.
pub fn card(
    nearing: &Nearing,
    name: &str,
    choosing: bool,
    choose: impl Fn(bool, &mut App) + Clone + 'static,
    cx: &App,
) -> AnyElement {
    let now = crate::agents::usage::unix_now();
    let resets = nearing
        .limit
        .resets_at
        .and_then(|at| limits::resets_words(at, now))
        .map(|at| format!("It resets {}.", at.replace(' ', "\u{a0}")));
    let mut buttons = div().flex().items_center().justify_end().gap(len(space::SPACE_2));
    if let Some(first) = nearing.to.first() {
        let (told, picked) = (nearing.clone(), first.clone());
        let not_now = nearing.clone();
        buttons = buttons
            .child(chrome::quiet_button("nearing-not-now", "Not now").on_click(move |_, _, cx| put_away(&not_now, cx)))
            .child(
                chrome::button("nearing-continue", format!("Continue in {}", first.name), true)
                    .on_click(move |_, _, cx| continue_in(&told, &picked, cx)),
            );
        if nearing.to.len() > 1 {
            let toggle = choose.clone();
            let others = nearing.to[1..].iter().map(|choice| {
                let (told, picked, close) = (nearing.clone(), choice.clone(), choose.clone());
                let mark = chrome::agent_mark(choice.agent, icon::SM, theme::color(color::INK_MUTED));
                menu::Fact::new(mark, format!("Continue in {}", choice.name)).act(move |_, cx| {
                    close(false, cx);
                    continue_in(&told, &picked, cx);
                })
            });
            let others: Vec<menu::Fact> = others.collect();
            let dismiss = move |_: &mut Window, cx: &mut App| choose(false, cx);
            buttons = buttons.child(
                div()
                    .relative()
                    .child(
                        chrome::icon_button("nearing-others", "chevron-down", true)
                            .tooltip(chrome::tip("Other accounts"))
                            .on_click(move |_, _, cx| toggle(!choosing, cx)),
                    )
                    .children(choosing.then(|| {
                        menu::render("nearing-others-menu", None, others, Vec::new(), |_, _, _| {}, dismiss, cx)
                    })),
            );
        }
    } else {
        let told = nearing.clone();
        buttons =
            buttons.child(chrome::button("nearing-ok", "OK", false).on_click(move |_, _, cx| put_away(&told, cx)));
    }
    crate::agents::agents_view::surface("nearing")
        .w(px(akyba_design::size::ROW * 10.))
        .gap(len(space::SPACE_3))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(len(space::SPACE_1))
                .child(
                    div()
                        .text_scale(text::LABEL)
                        .text_color(theme::color(color::INK))
                        .child(limits::nearing_title(name, &nearing.limit)),
                )
                .children(resets.map(|resets| {
                    div().text_scale(text::META).text_color(theme::color(color::INK_MUTED)).child(resets)
                })),
        )
        .child(buttons)
        .into_any_element()
}
