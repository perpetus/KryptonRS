//! A dialog's text with its emphasized parts and links.

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, FontWeight, HighlightStyle, InteractiveText, Role, SharedString,
    StyledText, UnderlineStyle, Window, div, px,
};
use kr_core::model::browser_dialog::{DialogAction, DialogText};
use kr_ui::{Theme, focus_stop::focus_visible};

use super::view::{Control, DialogView};

impl DialogView {
    pub(super) fn text(
        &self,
        field: u64,
        text: &DialogText,
        theme: &Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let content = SharedString::from(text.text.clone());
        if text.spans.is_empty() {
            return div().child(content).into_any_element();
        }
        let links: Vec<_> = text
            .spans
            .iter()
            .enumerate()
            .filter(|(_, span)| span.link)
            .map(|(index, span)| {
                let handle = self.handle(Control::Link(field, index), cx);
                (index, span, handle)
            })
            .collect();
        let highlights = text.spans.iter().enumerate().map(|(index, span)| {
            let focused = links
                .iter()
                .any(|(link, _, handle)| *link == index && focus_visible(handle, window, cx));
            let link = if theme.system.high_contrast {
                theme.palette.text
            } else {
                theme.accent
            };
            let style = HighlightStyle {
                color: span.link.then(|| link.into()),
                font_weight: span.emphasized.then_some(FontWeight::SEMIBOLD),
                underline: span.link.then(|| UnderlineStyle {
                    thickness: px(1.0),
                    color: Some(link.into()),
                    wavy: false,
                }),
                background_color: focused.then(|| theme.palette.selection.into()),
                ..HighlightStyle::default()
            };
            (span.range.clone(), style)
        });
        let styled = StyledText::new(content).with_highlights(highlights.collect::<Vec<_>>());
        if links.is_empty() {
            return div().child(styled).into_any_element();
        }
        let ranges = links
            .iter()
            .map(|(_, span, _)| span.range.clone())
            .collect();
        let targets: Vec<_> = links.iter().map(|(index, ..)| *index).collect();
        let view = cx.weak_entity();
        let open = move |link: usize, cx: &mut gpui::App| {
            if let Some(span) = targets.get(link).copied() {
                drop(view.update(cx, |view, cx| {
                    view.act(DialogAction::OpenLink { field, span }, cx);
                }));
            }
        };
        // The pointer uses the text. Tab and screen readers use a stop per link.
        let stops = links.iter().map(|(index, span, handle)| {
            let index = *index;
            let name = if span.accessible_name.is_empty() {
                text.text.get(span.range.clone()).unwrap_or_default()
            } else {
                &span.accessible_name
            };
            div()
                .id(SharedString::from(format!("dialog-link-{field}-{index}")))
                .role(Role::Link)
                .aria_label(name.to_owned())
                .absolute()
                .size_0()
                .track_focus(handle)
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.act(DialogAction::OpenLink { field, span: index }, cx);
                }))
        });
        div()
            .relative()
            .child(
                InteractiveText::new(SharedString::from(format!("dialog-text-{field}")), styled)
                    .on_click(ranges, move |link, _, cx| open(link, cx)),
            )
            .children(stops)
            .into_any_element()
    }
}
