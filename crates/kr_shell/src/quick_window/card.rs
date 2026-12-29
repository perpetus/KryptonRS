//! What the quick window's introduction and download cards show
//! (`quick_window_cards.cpp:32-330`).

use gpui::prelude::*;
use gpui::{
    AnyElement, App, BoxShadow, Context, Div, FontStyle, FontWeight, HighlightStyle, Pixels, Rgba,
    Role, SharedString, StyledText, WeakEntity, Window, div, point, px, transparent_black,
};
use kr_core::{
    core::{color::mix, ids::DownloadId},
    model::downloads::DownloadState,
    presentation::{
        library::palette::library_palette,
        quick_window::{QuickWindow, present_quick_window},
    },
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, HoverFill, Icon, IconView, ProgressRing, Theme, color::with_opacity,
    tokens::settings::QUICK_WINDOW,
};

use crate::{
    ShellSession,
    chrome::{
        backdrop::{core_color_to_rgba, rgba_to_core_color},
        tooltip::{tooltip_dismiss, tooltip_hover, tooltip_leave},
    },
};

/// The document glyph beside a file, from the Windows icon font.
const FILE_GLYPH: &str = "\u{E8A5}";
/// A platform progress ring's stroke, as a share of its size.
const RING_STROKE: f32 = 0.125;
/// Stands in for the window's name while its sentence is split around it.
const NAME_MARK: &str = "\u{FFFC}";

/// One card, and the notice its close button dismisses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CardKind {
    Intro,
    Download(DownloadId),
}

impl CardKind {
    /// Room around the card for its glow; input passes through it.
    pub(super) fn margin(self) -> Pixels {
        match self {
            Self::Intro => px(0.0),
            Self::Download(_) => QUICK_WINDOW.overlay_inset,
        }
    }
}

/// What a card last drew, so an unrelated change doesn't repaint it.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum CardContent {
    Intro {
        shortcut: SharedString,
    },
    Download {
        name: SharedString,
        status: SharedString,
        /// How far a running download is.
        progress: Option<f32>,
        complete: bool,
    },
}

impl CardContent {
    pub(super) fn read(kind: CardKind, session: &ShellSession) -> Option<Self> {
        let quick = quick_window(session)?;
        match kind {
            CardKind::Intro => Some(Self::Intro {
                shortcut: quick.info.close_shortcut.clone().into(),
            }),
            CardKind::Download(id) => {
                let download = quick.downloads.iter().find(|item| item.id == id)?;
                Some(Self::Download {
                    name: download.file_name.clone().into(),
                    status: download.status.clone().into(),
                    progress: (download.state == DownloadState::InProgress)
                        .then_some(download.progress),
                    complete: download.state == DownloadState::Complete,
                })
            }
        }
    }
}

pub(super) fn quick_window(session: &ShellSession) -> Option<QuickWindow<'_>> {
    let store = session.store();
    present_quick_window(
        &session.layout(),
        store.window(),
        store.workspaces(),
        store.library(),
    )
}

/// The theme values a card draws with.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct CardLook {
    colors: CardColors,
    family: SharedString,
    font_size: Pixels,
    radius: Pixels,
    glow: bool,
}

impl CardLook {
    pub(super) fn read(kind: CardKind, session: &ShellSession, cx: &App) -> Self {
        let theme = session.resolved_theme(cx);
        let colors = CardColors::resolve(kind, session, theme);
        let (radius, glow) = match kind {
            CardKind::Intro => (
                theme.corner(|corners| corners.card, QUICK_WINDOW.intro_radius),
                false,
            ),
            CardKind::Download(_) => (
                theme.corner(|corners| corners.popover, QUICK_WINDOW.download_radius),
                theme.customization.show_shadows && !colors.contrast,
            ),
        };
        Self {
            colors,
            family: theme.typography.family.clone(),
            font_size: theme.scale_font(theme.typography.size),
            radius,
            glow,
        }
    }
}

/// Colours a card resolves from the window's theme.
#[derive(Clone, Copy, Debug, PartialEq)]
struct CardColors {
    fill: Rgba,
    ink: Rgba,
    ring: Rgba,
    contrast: bool,
}

impl CardColors {
    fn resolve(kind: CardKind, session: &ShellSession, theme: &Theme) -> Self {
        let text = theme.palette.text;
        if theme.system.high_contrast {
            return Self {
                fill: theme.palette.overlay,
                ink: text,
                ring: text,
                contrast: true,
            };
        }
        let style = session.store().window().theme;
        let palette = library_palette(style.accent, style.dark, rgba_to_core_color(text));
        let (accent, accent_ink) =
            theme.accent_fill(core_color_to_rgba(palette.accent), QUICK_WINDOW.intro_ink);
        let (fill, ink) = match kind {
            CardKind::Intro => (accent, accent_ink),
            CardKind::Download(_) if theme.look_colors().is_some() => (theme.palette.overlay, text),
            CardKind::Download(_) => {
                let (base, amount) = if style.dark {
                    (
                        QUICK_WINDOW.download_dark_base,
                        QUICK_WINDOW.download_dark_accent_mix,
                    )
                } else {
                    (
                        QUICK_WINDOW.download_light_base,
                        QUICK_WINDOW.download_light_accent_mix,
                    )
                };
                let fill = mix(rgba_to_core_color(base), style.accent, amount);
                (core_color_to_rgba(fill), text)
            }
        };
        Self {
            fill,
            ink,
            ring: accent,
            contrast: false,
        }
    }
}

/// One card's window contents.
pub(super) struct CardView {
    session: WeakEntity<ShellSession>,
    kind: CardKind,
    content: CardContent,
    look: CardLook,
}

impl CardView {
    pub(super) const fn new(
        session: WeakEntity<ShellSession>,
        kind: CardKind,
        content: CardContent,
        look: CardLook,
    ) -> Self {
        Self {
            session,
            kind,
            content,
            look,
        }
    }

    /// Takes what the card shows now, and reports whether that is new.
    pub(super) fn update(
        &mut self,
        content: CardContent,
        look: CardLook,
        cx: &mut Context<Self>,
    ) -> bool {
        let changed = self.content != content || self.look != look;
        if changed {
            self.content = content;
            self.look = look;
            cx.notify();
        }
        changed
    }

    /// The card itself, without the room around it.
    pub(super) fn card(&self, cx: &App) -> Div {
        let theme = cx.theme();
        let colors = self.look.colors;
        let card = div()
            .flex()
            .bg(colors.fill)
            .rounded(self.look.radius)
            .font_family(self.look.family.clone())
            .text_color(colors.ink);
        match &self.content {
            CardContent::Intro { shortcut } => self.intro(card, shortcut, colors, theme),
            CardContent::Download {
                name,
                status,
                progress,
                complete,
            } => self.download(card, name, status, *progress, *complete, colors, theme),
        }
    }

    fn intro(&self, card: Div, shortcut: &SharedString, colors: CardColors, theme: &Theme) -> Div {
        let detail = if shortcut.is_empty() {
            t!("quick-window-intro")
        } else {
            t!("quick-window-intro-with-shortcut", shortcut = shortcut)
        };
        card.items_start()
            .px(QUICK_WINDOW.intro_padding_inline)
            .py(QUICK_WINDOW.intro_padding_block)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(QUICK_WINDOW.intro_gap)
                    .child(
                        div()
                            .text_size(QUICK_WINDOW.intro_title_size)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(intro_title()),
                    )
                    .child(
                        div()
                            .text_size(QUICK_WINDOW.card_text_size)
                            .opacity(if colors.contrast {
                                1.0
                            } else {
                                QUICK_WINDOW.intro_text_opacity
                            })
                            .child(detail),
                    ),
            )
            .child(self.dismiss(t!("quick-window-dismiss-intro"), colors, theme))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "The download's shown fields, already matched out of the card's content"
    )]
    fn download(
        &self,
        card: Div,
        name: &SharedString,
        status: &SharedString,
        progress: Option<f32>,
        complete: bool,
        colors: CardColors,
        theme: &Theme,
    ) -> Div {
        let line = || div().overflow_hidden().whitespace_nowrap().text_ellipsis();
        let ring = progress.map(|progress| ProgressRing {
            size: QUICK_WINDOW.download_ring,
            stroke: QUICK_WINDOW.download_ring * RING_STROKE,
            track: transparent_black().into(),
            fill: colors.ring,
            progress,
            turn: 0.0,
        });
        let icon_opacity = if complete || colors.contrast {
            1.0
        } else {
            QUICK_WINDOW.download_pending_opacity
        };
        card.items_start()
            .px(QUICK_WINDOW.download_padding_inline)
            .py(QUICK_WINDOW.download_padding_block)
            .when(self.look.glow, |el| {
                el.shadow(vec![BoxShadow {
                    color: with_opacity(
                        QUICK_WINDOW.download_glow_ink,
                        QUICK_WINDOW.download_glow_opacity,
                    )
                    .into(),
                    offset: point(px(0.0), px(0.0)),
                    // GPUI takes a Gaussian sigma, a third of a composition
                    // shadow's radius.
                    blur_radius: (QUICK_WINDOW.download_glow_radius
                        + QUICK_WINDOW.download_glow_spread)
                        / 3.0,
                    spread_radius: px(0.0),
                    inset: false,
                }])
            })
            .child(
                div()
                    .relative()
                    .flex_none()
                    .size(QUICK_WINDOW.download_ring)
                    .mr(QUICK_WINDOW.download_icon_gap)
                    .child(
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .opacity(icon_opacity)
                            .font_family(theme.typography.icon_family.clone())
                            .text_size(QUICK_WINDOW.download_icon)
                            .line_height(QUICK_WINDOW.download_icon)
                            .child(FILE_GLYPH),
                    )
                    .children(ring.map(|ring| div().absolute().inset_0().child(ring))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .child(self.file_name(line(), name))
                    .child(
                        line()
                            .text_size(QUICK_WINDOW.card_text_size)
                            .opacity(if colors.contrast {
                                1.0
                            } else {
                                QUICK_WINDOW.download_status_opacity
                            })
                            .child(status.clone()),
                    ),
            )
            .child(self.dismiss(t!("quick-window-dismiss-download"), colors, theme))
    }

    fn file_name(&self, line: Div, name: &SharedString) -> impl IntoElement {
        let session = self.session.clone();
        let text = name.clone();
        line.id("quick-download-name")
            .text_size(self.look.font_size)
            .font_weight(FontWeight::MEDIUM)
            .on_hover(move |&hovered, window, cx| {
                let owner = "quick-download-name".into();
                if !hovered {
                    tooltip_leave(&owner, cx);
                } else if let Some(session) = session.upgrade() {
                    let host = std::rc::Rc::clone(session.read(cx).host());
                    tooltip_hover(owner, text.clone(), host, window, cx);
                }
            })
            .on_any_mouse_down(|_, _, cx| tooltip_dismiss(cx))
            .child(name.clone())
    }

    /// The close button. It takes no focus and is no tab stop: the page keeps
    /// the keyboard.
    fn dismiss(&self, label: SharedString, colors: CardColors, theme: &Theme) -> AnyElement {
        const ID: &str = "quick-card-dismiss";
        let session = self.session.clone();
        let kind = self.kind;
        let hover = theme.palette.button_hover;
        let pressed = theme.palette.button_pressed;
        let opacity = if colors.contrast {
            1.0
        } else {
            QUICK_WINDOW.dismiss_opacity
        };
        let radius = theme.corner(|corners| corners.small, QUICK_WINDOW.dismiss_radius);
        div()
            .id(ID)
            .role(Role::Button)
            .aria_label(label)
            .group(ID)
            .capture_any_mouse_down(|_, window, _| window.prevent_default())
            .flex_none()
            .p(QUICK_WINDOW.dismiss_padding)
            .relative()
            .rounded(radius)
            .child(HoverFill::button(hover, radius).pressed(pressed))
            .on_click(move |_, _, cx| {
                let session = session.clone();
                cx.defer(move |cx| {
                    let Some(session) = session.upgrade() else {
                        return;
                    };
                    let browser = std::rc::Rc::clone(session.read(cx).browser());
                    browser.dismiss_quick_window_notice(
                        match kind {
                            CardKind::Intro => None,
                            CardKind::Download(id) => Some(id),
                        },
                        cx,
                    );
                });
            })
            .child(
                div()
                    .opacity(opacity)
                    .group_hover(ID, |el| el.opacity(1.0))
                    .child(
                        IconView::new(Icon::Close)
                            .size(QUICK_WINDOW.chevron_size)
                            .color(colors.ink),
                    ),
            )
            .into_any_element()
    }
}

/// "Opened in Quick window", with the window's name in italics.
fn intro_title() -> StyledText {
    let name = t!("quick-window-name");
    let pattern = t!("quick-window-intro-prefix", workspace = NAME_MARK);
    let Some((before, after)) = pattern.split_once(NAME_MARK) else {
        return StyledText::new(pattern);
    };
    let range = before.len()..before.len() + name.len();
    let style = HighlightStyle {
        font_style: Some(FontStyle::Italic),
        ..HighlightStyle::default()
    };
    StyledText::new(format!("{before}{name}{after}")).with_highlights([(range, style)])
}

impl Render for CardView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p(self.kind.margin())
            .child(self.card(cx).size_full())
    }
}
