use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, Empty, Entity, IntoElement, ParentElement as _, Render, Styled,
    WeakEntity, Window, div, prelude::FluentBuilder as _,
};

use crate::{
    ActiveTheme as _,
    highlighter::DiagnosticEntry,
    input::{
        EditorState,
        popovers::{Popover, hover_popover::hover_markdown, render_markdown},
    },
};

pub struct DiagnosticPopover {
    state: WeakEntity<EditorState>,
    pub(crate) diagnostic: Rc<DiagnosticEntry>,
    // Akyba's patch: the symbol's type, under the error in the same card.
    hover: Option<String>,
}

impl DiagnosticPopover {
    pub fn new(
        diagnostic: &DiagnosticEntry,
        hover: Option<&lsp_types::Hover>,
        state: Entity<EditorState>,
        cx: &mut App,
    ) -> Entity<Self> {
        let diagnostic = Rc::new(diagnostic.clone());
        let hover = hover.map(hover_markdown);

        cx.new(|_| Self {
            diagnostic,
            hover,
            state: state.downgrade(),
        })
    }
}

impl Render for DiagnosticPopover {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(state) = self.state.upgrade() else {
            return Empty.into_any_element();
        };
        let message = self.diagnostic.message.clone();
        let hover = self.hover.clone();
        let ink = cx.theme().foreground;

        let (border, bg, fg) = (
            crate::highlighter::diagnostic_border(self.diagnostic.severity, cx),
            crate::highlighter::diagnostic_background(self.diagnostic.severity, cx),
            crate::highlighter::diagnostic_foreground(self.diagnostic.severity, cx),
        );

        Popover::new(
            "diagnostic-popover",
            state,
            self.diagnostic.range.clone(),
            move |window, cx| {
                let message = render_markdown("message", message.clone(), window, cx);
                let hover = hover
                    .clone()
                    .map(|hover| render_markdown("hover", hover, window, cx));
                div().child(message).when_some(hover, |card, hover| {
                    card.child(
                        div()
                            .mt_1()
                            .text_color(ink)
                            .child(hover),
                    )
                })
            },
        )
        .px_1()
        .py_0p5()
        .bg(bg)
        .text_color(fg)
        .border_1()
        .border_color(border)
        .into_any_element()
    }
}
