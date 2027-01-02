//! Virtualized command-bar suggestion list (`suggestion_list.cpp:23-607`).

use std::{num::NonZeroU32, rc::Rc, sync::Arc};

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, ClickEvent, Context, Div, FontWeight,
    HighlightStyle, ListAlignment, ListState, Modifiers, MouseButton, ObjectFit, Pixels,
    RenderImage, Role, SharedString, StyledText, Window, div, ease_in_out, img, list, relative,
    rgba,
};
use kr_core::{
    core::flags::Flags,
    model::{
        navigation::Disposition,
        suggestions::{Suggestion, SuggestionClassification, SuggestionKind, SuggestionTextStyle},
    },
    state::command_bar::CommandBarState,
};
use kr_ui::{
    ActiveTheme as _, Icon, IconArtwork, IconRole, IconSurface, IconView,
    tokens::{motion::launcher as timing, search::OVERLAY},
};

use crate::{
    ShellHost,
    assistant::provider_tile::ProviderTile,
    chrome::tooltip::{tooltip_hover, tooltip_leave},
};

use super::{chat_rows::row_icon, geometry::row_height, suggestion_motion::SuggestionMotion};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PressedRemove {
    index: usize,
    request: NonZeroU32,
    generation: u64,
}

/// View state owned by [`super::view::CommandBarView`] for rendering rows.
pub(crate) struct SuggestionListState {
    pub(crate) scroll: ListState,
    row_batch: Option<(u64, bool, bool)>,
    pub(super) motion: SuggestionMotion,
    last_selected: Option<usize>,
    pub(crate) hovered_row: Option<usize>,
    pressed_remove: Option<PressedRemove>,
}

impl Default for SuggestionListState {
    fn default() -> Self {
        Self {
            scroll: ListState::new(0, ListAlignment::Top, OVERLAY.row_height),
            row_batch: None,
            motion: SuggestionMotion::default(),
            last_selected: None,
            hovered_row: None,
            pressed_remove: None,
        }
    }
}

impl SuggestionListState {
    pub(crate) fn reset(&mut self) {
        self.scroll.reset(0);
        self.row_batch = None;
        self.last_selected = None;
        self.hovered_row = None;
        self.pressed_remove = None;
        self.motion.reset();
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

    pub(super) fn sync_rows(&mut self, bar: &CommandBarState, clipboard: bool) {
        let waiting = bar.waiting_for_suggestions();
        let batch = (bar.suggestion_batch(), clipboard, waiting);
        let new_count = usize::from(clipboard)
            + if waiting {
                usize::from(timing::PLACEHOLDER_COUNT)
            } else {
                bar.display_suggestions().len()
            };
        let previous_count = self.scroll.item_count();
        if self.row_batch != Some(batch) || new_count != previous_count {
            let retained = new_count.min(previous_count);
            self.scroll
                .splice(retained..previous_count, new_count - retained);
            self.scroll.remeasure_items(0..retained);
            self.row_batch = Some(batch);
            self.last_selected = None;
            // The pointer hasn't moved, so it's still on the same place.
            self.hovered_row = self.hovered_row.filter(|row| !waiting && *row < new_count);
        }
    }

    pub(crate) fn sync_selection(&mut self, selected: Option<usize>, count: usize) {
        let valid = selected.filter(|&index| index < count);
        if valid != self.last_selected {
            self.last_selected = valid;
            if let Some(index) = valid {
                self.scroll.scroll_to_reveal_item(index);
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
const fn suggestion_icon_role(row: &Suggestion) -> IconRole {
    if let Some(chat) = row.chat {
        return row_icon(chat);
    }
    match row.kind {
        SuggestionKind::History => IconRole::History,
        SuggestionKind::Bookmark => IconRole::Bookmark,
        SuggestionKind::OpenTab => IconRole::Tab,
        SuggestionKind::Command => IconRole::Command,
        SuggestionKind::Search => IconRole::Search,
        SuggestionKind::Url | SuggestionKind::Bang => IconRole::Globe,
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
                    .text_size(theme.scale_font(size))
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
        .text_size(theme.scale_font(theme.typography.size))
        .font_weight(FontWeight::MEDIUM)
        .text_color(foreground)
        .child(StyledText::new(combined).with_highlights(highlights))
        .into_any_element()
}

/// Bounded viewport with the same variable row metrics as the card geometry.
pub(crate) fn render_suggestion_viewport(
    height: Pixels,
    state: ListState,
    render_row: impl FnMut(usize, &mut Window, &mut App) -> AnyElement + 'static,
) -> AnyElement {
    div()
        .id("command-bar-suggestions-host")
        .w_full()
        .h(height)
        .flex_shrink_0()
        .px(OVERLAY.results_padding)
        .mb(OVERLAY.results_bottom_margin)
        .child(
            list(state, render_row)
                .fade_scrolled(timing::SCROLL_FADE)
                .size_full(),
        )
        .into_any_element()
}

/// The icon and text shapes of a row that waits for the first batch.
pub(super) fn placeholder_content(cx: &App) -> Div {
    let theme = cx.theme();
    let muted = theme.search.description;
    let radius = theme.corner(|corners| corners.small, OVERLAY.icon_radius);
    div()
        .size_full()
        .flex()
        .items_center()
        .gap(OVERLAY.icon_gap)
        .child(
            div()
                .w(OVERLAY.rich_image_size + OVERLAY.icon_padding * 2.0)
                .flex()
                .justify_center()
                .child(
                    div()
                        .size(theme.spacing.icon_size)
                        .rounded(radius)
                        .bg(muted),
                ),
        )
        .child(
            div()
                .w(relative(0.55))
                .h(timing::PLACEHOLDER_STROKE)
                .rounded(radius)
                .bg(muted),
        )
}

/// Opacity of the waiting rows at one point of their pulse.
pub(super) fn pulse(phase: f32) -> f32 {
    0.4 + (1.0 - (std::f32::consts::TAU * phase).cos().abs() * 0.5) * 0.3
}

pub(super) fn render_placeholder_row(index: usize, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let row = div()
        .id(("command-bar-pending", index))
        .w_full()
        .h(row_height(false, false, theme))
        .px(OVERLAY.row_padding_inline + OVERLAY.row_border_width)
        .child(placeholder_content(cx));
    if theme.animations_enabled(cx) {
        row.with_animation(
            ("command-bar-pending-pulse", index),
            Animation::new(theme.duration(timing::PULSE_MS))
                .repeat_synced()
                .with_steps(timing::PULSE_STEPS)
                .with_easing(ease_in_out),
            move |row, phase| row.opacity(pulse(phase)),
        )
        .into_any_element()
    } else {
        row.opacity(pulse(0.0)).into_any_element()
    }
}

pub(crate) struct SuggestionRowSnapshot<'a> {
    pub(crate) index: usize,
    pub(crate) key: u64,
    pub(crate) count: usize,
    pub(crate) row: &'a Suggestion,
    pub(crate) selected: bool,
    pub(crate) hovered: bool,
    pub(crate) request: Option<NonZeroU32>,
    pub(crate) generation: u64,
    pub(crate) can_remove: bool,
    pub(crate) actionable: bool,
    pub(crate) tooltip_host: &'a Rc<dyn ShellHost>,
    pub(crate) clipboard: bool,
}

/// What a row says: its icon, its text and an open tab's action.
pub(super) fn suggestion_content(
    row: &Suggestion,
    bitmap: Option<Arc<RenderImage>>,
    selected: bool,
    clipboard: bool,
    cx: &App,
) -> Div {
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
    let rich_image = row.rich_image && row.icon.is_some();
    let icon_size = if rich_image {
        OVERLAY.rich_image_size
    } else {
        theme.spacing.icon_size
    };
    let icon_child = if let Some(bitmap) = bitmap {
        img(bitmap)
            .w(icon_size)
            .h(icon_size)
            .object_fit(ObjectFit::Contain)
            .into_any_element()
    } else if let Some(provider) = &row.provider {
        ProviderTile::of_mark(provider).render(theme.spacing.icon_size, cx)
    } else {
        IconView::new(Icon::Role(if clipboard {
            IconRole::ClipboardPaste
        } else {
            suggestion_icon_role(row)
        }))
        .size(theme.spacing.icon_size)
        .color(foreground)
        .surface(IconSurface::Menu)
        .into_any_element()
    };

    let mut content = div()
        .size_full()
        .font_family(theme.typography.family.clone())
        .line_height(relative(OVERLAY.line_height))
        .flex()
        .flex_row()
        .items_center()
        .child(
            div()
                .w(OVERLAY.rich_image_size + OVERLAY.icon_padding * 2.0)
                .p(OVERLAY.icon_padding)
                .rounded(theme.corner(|corners| corners.small, OVERLAY.icon_radius))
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
        content = content.child(
            div()
                .ml(OVERLAY.icon_gap)
                .flex()
                .flex_row()
                .items_center()
                .gap(OVERLAY.action_gap)
                .flex_shrink_0()
                .child(
                    div()
                        .text_size(theme.scale_font(theme.typography.size_small))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(detail_color)
                        .child(row.description.clone()),
                )
                .child(
                    div()
                        .w(OVERLAY.action_chip_size)
                        .h(OVERLAY.action_chip_size)
                        .rounded(theme.corner(|corners| corners.small, OVERLAY.action_chip_radius))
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
    content
}

/// A row that the list no longer has, without its pointer and keyboard parts.
pub(super) fn render_leaving_row(
    row: &Suggestion,
    bitmap: Option<Arc<RenderImage>>,
    cx: &App,
) -> Div {
    let rich_image = row.rich_image && row.icon.is_some();
    div()
        .w_full()
        .h(row_height(rich_image, false, cx.theme()))
        .px(OVERLAY.row_padding_inline + OVERLAY.row_border_width)
        .py(OVERLAY.row_padding_block + OVERLAY.row_border_width)
        .child(suggestion_content(row, bitmap, false, false, cx))
}

/// Renders one visible suggestion row around `content`, using
/// [`cx.listener`] directly on view `V`.
pub(crate) fn render_suggestion_row<V: 'static>(
    snap: &SuggestionRowSnapshot<'_>,
    content: AnyElement,
    cx: &Context<V>,
    on_hover: impl Fn(&mut V, usize, bool, &mut Context<V>) + 'static,
    on_choose: impl Fn(&mut V, usize, Disposition, &mut Context<V>) + Clone + 'static,
    on_remove_down: impl Fn(&mut V, usize, NonZeroU32, u64) + 'static,
    on_remove: impl Fn(&mut V, NonZeroU32, u64, usize, &mut Context<V>) + 'static,
) -> AnyElement {
    let SuggestionRowSnapshot {
        index,
        key,
        count,
        row,
        selected,
        hovered,
        request,
        generation,
        can_remove,
        actionable,
        tooltip_host,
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
    let actionable = *actionable;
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
    let rich_image = row.rich_image && row.icon.is_some();

    let accessible_name: SharedString = if clipboard {
        format!("{} {}", kr_i18n::t!("clipboard-visit"), row.description).into()
    } else if row.tab_switch && !row.description.is_empty() {
        format!("{}, {}", row.contents, row.description).into()
    } else {
        row.contents.clone().into()
    };

    // It stays while a new batch is on its way. The store refuses a removal
    // from a batch that the browser has replaced.
    let show_remove = row.deletable && can_remove && (selected || hovered);

    let on_choose_left = on_choose.clone();
    let on_choose_middle = on_choose;

    let mut item = div()
        .id(("command-bar-suggestion", *key))
        .role(Role::ListItem)
        .aria_label(accessible_name)
        .aria_position_in_set(index + 1)
        .aria_size_of_set(count)
        .aria_selected(selected)
        .w_full()
        .h(row_height(rich_image, clipboard, &theme))
        .font_family(theme.typography.family.clone())
        .line_height(relative(OVERLAY.line_height))
        .px(OVERLAY.row_padding_inline)
        .py(OVERLAY.row_padding_block)
        .border(OVERLAY.row_border_width)
        .border_color(transparent)
        .rounded(theme.corner(|corners| corners.row, OVERLAY.row_radius))
        .bg(bg)
        .when(!selected, |row| row.active(|s| s.bg(theme.search.hover)))
        .flex()
        .flex_row()
        .items_center()
        .on_mouse_down(
            MouseButton::Middle,
            cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
            }),
        )
        .on_mouse_up(
            MouseButton::Middle,
            cx.listener(move |this, _, _window, cx| {
                if actionable {
                    on_choose_middle(this, index, Disposition::NewBackgroundTab, cx);
                }
                cx.stop_propagation();
            }),
        )
        .on_click(cx.listener(move |this, event: &ClickEvent, _window, cx| {
            if actionable {
                on_choose_left(this, index, click_disposition(event.modifiers()), cx);
            }
        }))
        .child(div().flex_1().min_w_0().h_full().child(content));

    if show_remove && let Some(req) = request {
        let remove_id = gpui::ElementId::from(("command-bar-remove", *key));
        let tooltip_host = Rc::clone(tooltip_host);
        item = item.child(
            div()
                .id(remove_id.clone())
                .role(Role::Button)
                .aria_label(kr_i18n::t!("address-remove-suggestion"))
                .ml(OVERLAY.icon_gap)
                .w(OVERLAY.action_chip_size)
                .h(OVERLAY.action_chip_size)
                .rounded(theme.corner(|corners| corners.small, OVERLAY.action_chip_radius))
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .hover(|s| s.bg(theme.palette.button_hover))
                .active(|s| s.bg(theme.palette.button_pressed))
                .on_hover(move |hovered, window, cx| {
                    if *hovered {
                        tooltip_hover(
                            remove_id.clone(),
                            kr_i18n::t!("address-remove-suggestion"),
                            Rc::clone(&tooltip_host),
                            window,
                            cx,
                        );
                    } else {
                        tooltip_leave(&remove_id, cx);
                    }
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _window, cx| {
                        crate::chrome::tooltip::tooltip_dismiss(cx);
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

    // The place keeps its hover when its content becomes another row. The row
    // itself doesn't, so a press on the old one never chooses the new one.
    div()
        .id(("command-bar-place", index))
        .w_full()
        .on_hover(cx.listener(move |this, &is_hovered, _window, cx| {
            on_hover(this, index, is_hovered, cx);
        }))
        .child(item)
        .into_any_element()
}
