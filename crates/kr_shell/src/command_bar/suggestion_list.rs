//! Virtualized command-bar suggestion list (`suggestion_list.cpp:23-607`).

use std::{num::NonZeroU32, ops::Range, sync::Arc};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, FontWeight, HighlightStyle, Modifiers, MouseButton,
    ObjectFit, RenderImage, Role, ScrollStrategy, SharedString, StyledText,
    UniformListScrollHandle, Window, div, img, px, rgba, uniform_list,
};
use kr_core::{
    core::flags::Flags,
    model::{
        navigation::Disposition,
        suggestions::{Suggestion, SuggestionClassification, SuggestionKind, SuggestionTextStyle},
    },
};
use kr_ui::{
    ActiveTheme as _, Icon, IconArtwork, IconRole, IconSurface, IconView, tokens::search::OVERLAY,
};

use crate::chrome::image_cache::StoreImageCache;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PressedRemove {
    index: usize,
    request: NonZeroU32,
    generation: u64,
}

/// View state owned by [`super::view::CommandBarView`] for rendering rows.
pub(crate) struct SuggestionListState {
    pub(crate) scroll_handle: UniformListScrollHandle,
    pub(crate) images: StoreImageCache,
    last_selected: Option<usize>,
    pub(crate) hovered_row: Option<usize>,
    pressed_remove: Option<PressedRemove>,
}

impl Default for SuggestionListState {
    fn default() -> Self {
        Self {
            scroll_handle: UniformListScrollHandle::new(),
            images: StoreImageCache::default(),
            last_selected: None,
            hovered_row: None,
            pressed_remove: None,
        }
    }
}

impl SuggestionListState {
    pub(crate) fn reset(&mut self) {
        self.images.clear();
        self.last_selected = None;
        self.hovered_row = None;
        self.pressed_remove = None;
    }

    pub(crate) fn set_hovered(&mut self, index: usize, hovered: bool) -> bool {
        let next = if hovered {
            Some(index)
        } else if self.hovered_row == Some(index) {
            None
        } else {
            return false;
        };
        if next == self.hovered_row {
            return false;
        }
        self.hovered_row = next;
        true
    }

    pub(crate) const fn set_pressed_remove(
        &mut self,
        index: usize,
        request: NonZeroU32,
        generation: u64,
    ) {
        self.pressed_remove = Some(PressedRemove {
            index,
            request,
            generation,
        });
    }

    pub(crate) fn take_matching_remove_press(
        &mut self,
        index: usize,
        request: NonZeroU32,
        generation: u64,
    ) -> bool {
        let Some(pressed) = self.pressed_remove.take() else {
            return true;
        };
        pressed.index == index && pressed.request == request && pressed.generation == generation
    }

    pub(crate) fn sync_selection(&mut self, selected: Option<usize>, count: usize) {
        let valid = selected.filter(|&index| index < count);
        if valid != self.last_selected {
            self.last_selected = valid;
            if let Some(index) = valid {
                self.scroll_handle
                    .scroll_to_item(index, ScrollStrategy::Nearest);
            }
        }
    }
}

/// Converts pointer modifier state into a browser navigation [`Disposition`]
/// (`suggestion_list.cpp:23-36`).
#[must_use]
pub(crate) const fn click_disposition(modifiers: Modifiers) -> Disposition {
    if modifiers.control {
        if modifiers.shift {
            Disposition::NewTab
        } else {
            Disposition::NewBackgroundTab
        }
    } else if modifiers.shift {
        Disposition::NewWindow
    } else {
        Disposition::CurrentTab
    }
}

/// Maps a suggestion kind to its fallback pack icon role
/// (`suggestion_list.cpp:38-54`).
#[must_use]
const fn suggestion_icon_role(kind: SuggestionKind) -> IconRole {
    match kind {
        SuggestionKind::History => IconRole::History,
        SuggestionKind::Bookmark => IconRole::Bookmark,
        SuggestionKind::OpenTab => IconRole::Tab,
        SuggestionKind::Command => IconRole::Command,
        SuggestionKind::Search | SuggestionKind::Bang => IconRole::Search,
        SuggestionKind::Url => IconRole::Globe,
    }
}

/// Converts a UTF-16 code-unit classification offset into a UTF-8 byte index
/// on a valid `char` boundary.
fn utf16_offset_to_utf8_byte(text: &str, offset_utf16: u32) -> usize {
    let mut utf16_count = 0_u32;
    for (byte_index, ch) in text.char_indices() {
        if utf16_count >= offset_utf16 {
            return byte_index;
        }
        utf16_count = utf16_count.saturating_add(1 + u32::from(ch.len_utf16() == 2));
    }
    text.len()
}

struct StyledSpan<'a> {
    text: &'a str,
    secondary: bool,
    style: Flags<SuggestionTextStyle>,
}

fn collect_spans<'a>(
    text: &'a str,
    classes: &[SuggestionClassification],
    secondary: bool,
    out: &mut Vec<StyledSpan<'a>>,
) {
    if text.is_empty() {
        return;
    }
    if classes.is_empty() {
        out.push(StyledSpan {
            text,
            secondary,
            style: Flags::default(),
        });
        return;
    }
    for (idx, item) in classes.iter().enumerate() {
        let start = utf16_offset_to_utf8_byte(text, item.offset);
        let end = classes.get(idx + 1).map_or(text.len(), |next| {
            utf16_offset_to_utf8_byte(text, next.offset)
        });
        if start < end
            && let Some(slice) = text.get(start..end)
        {
            out.push(StyledSpan {
                text: slice,
                secondary,
                style: item.style,
            });
        }
    }
}

fn render_suggestion_text(row: &Suggestion, selected: bool, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let foreground = if selected {
        theme.search.selected_text
    } else {
        theme.search.text
    };
    let detail_color = if selected {
        theme.search.selected_text
    } else {
        theme.search.description
    };

    let mut spans = Vec::with_capacity(
        row.contents_class.len().max(1) + row.description_class.len().max(1) + 1,
    );
    collect_spans(&row.contents, &row.contents_class, false, &mut spans);
    // An open tab's description renders as the trailing action chip instead
    // (`suggestion_list.cpp:344-349`).
    if !row.description.is_empty() && !row.tab_switch {
        spans.push(StyledSpan {
            text: OVERLAY.description_separator,
            secondary: true,
            style: Flags::default(),
        });
        collect_spans(&row.description, &row.description_class, true, &mut spans);
    }

    let has_toolbelt = spans
        .iter()
        .any(|span| span.style.has(SuggestionTextStyle::Toolbelt));

    if has_toolbelt {
        let mut line = div()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .flex_row()
            .items_baseline();
        for span in spans {
            let color = if !selected && span.style.has(SuggestionTextStyle::Url) {
                theme.search.url
            } else if span.secondary || span.style.has(SuggestionTextStyle::Dim) {
                detail_color
            } else {
                foreground
            };
            let weight = if span.style.has(SuggestionTextStyle::Match) {
                FontWeight::BOLD
            } else {
                FontWeight::MEDIUM
            };
            let size = if span.style.has(SuggestionTextStyle::Toolbelt) {
                theme.typography.size_small
            } else {
                theme.typography.size
            };
            line = line.child(
                div()
                    .whitespace_nowrap()
                    .text_size(size)
                    .font_weight(weight)
                    .text_color(color)
                    .child(SharedString::from(span.text.to_owned())),
            );
        }
        return line.into_any_element();
    }

    let total_len: usize = spans.iter().map(|span| span.text.len()).sum();
    let mut combined = String::with_capacity(total_len);
    let mut highlights = Vec::with_capacity(spans.len());
    for span in spans {
        let start = combined.len();
        combined.push_str(span.text);
        let end = combined.len();
        let color = if !selected && span.style.has(SuggestionTextStyle::Url) {
            theme.search.url
        } else if span.secondary || span.style.has(SuggestionTextStyle::Dim) {
            detail_color
        } else {
            foreground
        };
        let weight = if span.style.has(SuggestionTextStyle::Match) {
            FontWeight::BOLD
        } else {
            FontWeight::MEDIUM
        };
        highlights.push((
            start..end,
            HighlightStyle {
                color: Some(color.into()),
                font_weight: Some(weight),
                ..Default::default()
            },
        ));
    }

    div()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .text_size(theme.typography.size)
        .font_weight(FontWeight::MEDIUM)
        .text_color(foreground)
        .child(StyledText::new(combined).with_highlights(highlights))
        .into_any_element()
}

/// Wraps a `uniform_list` container sized to the visible suggestion rows.
pub(crate) fn render_suggestion_viewport<V: 'static>(
    count: usize,
    max_height_dip: f32,
    scroll_handle: &UniformListScrollHandle,
    render_range: impl Fn(&mut V, Range<usize>, &mut Window, &mut Context<V>) -> Vec<AnyElement>
    + 'static,
    cx: &Context<V>,
) -> AnyElement {
    if count == 0 || max_height_dip <= 0.0 {
        return div().into_any_element();
    }
    let list_height_dip = ((count as f32) * f32::from(OVERLAY.row_height)).min(max_height_dip);

    div()
        .id("command-bar-suggestions-host")
        .w_full()
        .h(px(list_height_dip))
        .px(OVERLAY.results_padding)
        .mb(OVERLAY.results_bottom_margin)
        .child(
            uniform_list("command-bar-suggestions", count, cx.processor(render_range))
                .track_scroll(scroll_handle)
                .size_full(),
        )
        .into_any_element()
}

pub(crate) struct SuggestionRowSnapshot {
    pub(crate) index: usize,
    pub(crate) count: usize,
    pub(crate) row: Suggestion,
    pub(crate) selected: bool,
    pub(crate) hovered: bool,
    pub(crate) request: Option<NonZeroU32>,
    pub(crate) generation: u64,
    pub(crate) bitmap: Option<Arc<RenderImage>>,
    pub(crate) can_remove: bool,
    pub(crate) clipboard: bool,
}

/// Renders one visible suggestion row using [`cx.listener`] directly on view `V`.
pub(crate) fn render_suggestion_row<V: 'static>(
    snap: &SuggestionRowSnapshot,
    cx: &Context<V>,
    on_hover: impl Fn(&mut V, usize, bool, &mut Context<V>) + 'static,
    on_choose: impl Fn(&mut V, usize, Disposition, &mut Context<V>) + Clone + 'static,
    on_remove_down: impl Fn(&mut V, usize, NonZeroU32, u64) + 'static,
    on_remove: impl Fn(&mut V, NonZeroU32, u64, usize, &mut Context<V>) + 'static,
) -> AnyElement {
    let SuggestionRowSnapshot {
        index,
        count,
        row,
        selected,
        hovered,
        request,
        generation,
        bitmap,
        can_remove,
        clipboard,
    } = snap;
    let clipboard = *clipboard;
    let index = *index;
    let count = *count;
    let selected = *selected;
    let hovered = *hovered;
    let request = *request;
    let generation = *generation;
    let can_remove = *can_remove;
    let theme = cx.theme().clone();
    let transparent = rgba(0x0000_0000);
    let bg = if selected {
        theme.search_selected
    } else if hovered {
        theme.search.hover
    } else {
        transparent
    };
    let foreground = if selected {
        theme.search.selected_text
    } else {
        theme.search.text
    };
    let detail_color = if selected {
        theme.search.selected_text
    } else {
        theme.search.description
    };

    let icon_size = if row.rich_image {
        OVERLAY.rich_image_size
    } else {
        theme.spacing.icon_size
    };
    let icon_child = if let Some(bitmap) = bitmap.as_ref() {
        img(Arc::clone(bitmap))
            .w(icon_size)
            .h(icon_size)
            .object_fit(ObjectFit::Contain)
            .into_any_element()
    } else {
        IconView::new(Icon::Role(if clipboard {
            IconRole::ClipboardPaste
        } else {
            suggestion_icon_role(row.kind)
        }))
        .size(theme.spacing.icon_size)
        .color(foreground)
        .surface(IconSurface::Menu)
        .into_any_element()
    };

    let accessible_name: SharedString = if clipboard {
        format!("{} {}", kr_i18n::t!("clipboard-visit"), row.description).into()
    } else if row.tab_switch && !row.description.is_empty() {
        format!("{}, {}", row.contents, row.description).into()
    } else {
        row.contents.clone().into()
    };

    let show_remove = generation != 0
        && row.deletable
        && can_remove
        && (selected || hovered)
        && request.is_some();

    let on_choose_left = on_choose.clone();
    let on_choose_middle = on_choose;

    let mut item = div()
        .id(("command-bar-suggestion", index))
        .role(Role::ListItem)
        .aria_label(accessible_name)
        .aria_position_in_set(index + 1)
        .aria_size_of_set(count)
        .aria_selected(selected)
        .w_full()
        .h(OVERLAY.row_height)
        .px(OVERLAY.row_padding_inline)
        .py(OVERLAY.row_padding_block)
        .border(OVERLAY.row_border_width)
        .border_color(transparent)
        .rounded(theme.resolve_radius(OVERLAY.row_radius))
        .bg(bg)
        .flex()
        .flex_row()
        .items_center()
        .on_hover(cx.listener(move |this, &is_hovered, _window, cx| {
            on_hover(this, index, is_hovered, cx);
        }))
        .on_mouse_down(
            MouseButton::Middle,
            cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
            }),
        )
        .on_mouse_up(
            MouseButton::Middle,
            cx.listener(move |this, _, _window, cx| {
                on_choose_middle(this, index, Disposition::NewBackgroundTab, cx);
                cx.stop_propagation();
            }),
        )
        .on_click(cx.listener(move |this, event: &ClickEvent, _window, cx| {
            on_choose_left(this, index, click_disposition(event.modifiers()), cx);
        }))
        .child(
            div()
                .w(OVERLAY.rich_image_size + OVERLAY.icon_padding * 2.0)
                .p(OVERLAY.icon_padding)
                .rounded(theme.resolve_radius(OVERLAY.icon_radius))
                .mr(OVERLAY.icon_gap)
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .child(icon_child),
        )
        .child(div().flex_1().min_w_0().child(if clipboard {
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .text_size(theme.scale_font(theme.typography.size))
                        .text_color(foreground)
                        .child(kr_i18n::t!("clipboard-visit")),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(theme.scale_font(theme.typography.size_small))
                        .text_color(detail_color)
                        .child(row.description.clone()),
                )
                .into_any_element()
        } else {
            render_suggestion_text(row, selected, cx)
        }));

    if row.tab_switch {
        item = item.child(
            div()
                .ml(OVERLAY.icon_gap)
                .flex()
                .flex_row()
                .items_center()
                .gap(OVERLAY.action_gap)
                .flex_shrink_0()
                .child(
                    div()
                        .text_size(theme.typography.size_small)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(detail_color)
                        .child(row.description.clone()),
                )
                .child(
                    div()
                        .w(OVERLAY.action_chip_size)
                        .h(OVERLAY.action_chip_size)
                        .rounded(theme.resolve_radius(OVERLAY.action_chip_radius))
                        .bg(theme.palette.pill)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            IconView::new(Icon::Role(IconRole::Forward))
                                .size(OVERLAY.action_glyph_size)
                                .color(foreground)
                                .artwork(IconArtwork::FixedFluent),
                        ),
                ),
        );
    }

    if show_remove && let Some(req) = request {
        item = item.child(
            div()
                .id(("command-bar-remove", index))
                .role(Role::Button)
                .aria_label(kr_i18n::t!("address-remove-suggestion"))
                .ml(OVERLAY.icon_gap)
                .w(OVERLAY.action_chip_size)
                .h(OVERLAY.action_chip_size)
                .rounded(theme.resolve_radius(OVERLAY.action_chip_radius))
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .hover(|s| s.bg(theme.palette.button_hover))
                .active(|s| s.bg(theme.palette.button_pressed))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _window, cx| {
                        on_remove_down(this, index, req, generation);
                        cx.stop_propagation();
                    }),
                )
                .on_click(cx.listener(move |this, _, _window, cx| {
                    on_remove(this, req, generation, index, cx);
                    cx.stop_propagation();
                }))
                .child(
                    IconView::new(Icon::Role(IconRole::Close))
                        .size(OVERLAY.action_glyph_size)
                        .color(foreground)
                        .surface(IconSurface::Menu),
                ),
        );
    }

    item.into_any_element()
}
