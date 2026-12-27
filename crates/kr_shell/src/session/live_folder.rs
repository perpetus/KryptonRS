//! Editing the source of a host-owned live folder.

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyWindowHandle, App, Context, Entity, Focusable as _, RenderOnce, Role,
    SharedString, WeakEntity, Window, div, svg, transparent_black,
};
use kr_core::{
    core::{
        geometry::Rect,
        ids::{FolderId, SpaceId},
    },
    model::{
        folder::{FolderCommand, FolderCommandKind, LiveFolderProvider},
        navigation::Disposition,
        ui_text::folders::FoldersText,
    },
    presentation::menus::live_folder::{
        is_github_live_folder, live_folder_needs_sign_in, present_live_folder_draft,
        present_live_folder_feedback, present_live_folder_fields,
    },
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, NumberBox, PaintedControl as _, TextInput, TextInputPolicy, TextInputScope,
    TextInputVariant,
    tokens::{menus::MENU_LINE_HEIGHT, tabs::LIVE_FOLDER_EDITOR},
};

use super::{ShellSession, TextInputSurface};
use crate::{
    ChromeSurface, ShellHost,
    workspace::popup::{
        FlyoutAfterOpenHook, FlyoutContentBuilder, FlyoutDismissCallback, FlyoutGeometry,
        FlyoutWindowController,
    },
};

const PROVIDERS: [(LiveFolderProvider, FoldersText); 4] = [
    (LiveFolderProvider::Off, FoldersText::LiveFolderOff),
    (LiveFolderProvider::Rss, FoldersText::LiveFolderRss),
    (
        LiveFolderProvider::PullRequests,
        FoldersText::LiveFolderPulls,
    ),
    (LiveFolderProvider::Issues, FoldersText::LiveFolderIssues),
];
const MIN_INTERVAL: u32 = 15;
const MAX_INTERVAL: u32 = 480;
const MIN_ITEMS: u32 = 1;
const MAX_ITEMS: u32 = 100;
const SOURCE_LIMIT: usize = 2048;
pub(crate) const LOGIN_URL: &str = "https://github.com/login";

pub(crate) const fn provider_icon(provider: LiveFolderProvider) -> Option<&'static str> {
    match provider {
        LiveFolderProvider::Off => None,
        LiveFolderProvider::Rss => Some("icons/logo-rss.svg"),
        LiveFolderProvider::PullRequests | LiveFolderProvider::Issues => {
            Some("icons/logo-github.svg")
        }
    }
}

/// What saving the editor changes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum EditorTarget {
    Folder(FolderId),
    /// A feed folder that saving creates in this Space.
    NewFeed(SpaceId),
}

struct Draft {
    provider: LiveFolderProvider,
    source: String,
    interval: u32,
    limit: u32,
    quick_feed: bool,
}

pub(super) struct LiveFolderEditor {
    session: WeakEntity<ShellSession>,
    host: Rc<dyn ShellHost>,
    flyout: FlyoutWindowController,
    surface: Rc<Cell<Option<ChromeSurface>>>,
    target: Option<EditorTarget>,
    provider: LiveFolderProvider,
    quick_feed: bool,
    invalid: bool,
    serial: u64,
    source: Entity<TextInput>,
    interval: Entity<TextInput>,
    limit: Entity<TextInput>,
}

impl LiveFolderEditor {
    pub(super) fn new(
        session: WeakEntity<ShellSession>,
        host: Rc<dyn ShellHost>,
        surface: Rc<Cell<Option<ChromeSurface>>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let editor = cx.weak_entity();
        let source = cx.new(|cx| {
            let mut input =
                TextInput::new("live-folder-source", t!("folders-live-folder-source"), cx);
            input.set_variant(TextInputVariant::Bare, cx);
            input.on_submit(move |_, _, cx| {
                let editor = editor.clone();
                cx.defer(move |cx| drop(editor.update(cx, Self::save)));
            });
            input
        });
        let interval = numeric_input(
            "live-folder-interval-input",
            t!("folders-live-folder-interval"),
            cx,
        );
        let limit = numeric_input(
            "live-folder-limit-input",
            t!("folders-live-folder-limit"),
            cx,
        );
        Self {
            flyout: FlyoutWindowController::new(session.clone(), Rc::clone(&host)),
            session,
            host,
            surface,
            target: None,
            provider: LiveFolderProvider::Off,
            quick_feed: false,
            invalid: false,
            serial: 0,
            source,
            interval,
            limit,
        }
    }

    pub(super) const fn folder(&self) -> Option<FolderId> {
        match self.target {
            Some(EditorTarget::Folder(id)) => Some(id),
            Some(EditorTarget::NewFeed(_)) | None => None,
        }
    }

    /// The Space a feed folder is being added to, while its address is asked.
    pub(super) const fn new_feed_space(&self) -> Option<SpaceId> {
        match self.target {
            Some(EditorTarget::NewFeed(space)) => Some(space),
            Some(EditorTarget::Folder(_)) | None => None,
        }
    }

    pub(super) fn open(
        &mut self,
        id: FolderId,
        preset: Option<LiveFolderProvider>,
        anchor: Rect,
        cx: &mut Context<Self>,
    ) {
        let session = self.session.clone();
        let Some(session) = session.upgrade() else {
            self.hide(cx);
            return;
        };
        let Some(folder) = session
            .read(cx)
            .store()
            .folders()
            .find(id)
            .filter(|folder| folder.live_supported)
        else {
            self.hide(cx);
            return;
        };
        let draft = present_live_folder_draft(folder, preset);
        let draft = Draft {
            provider: draft.provider,
            source: draft.source.to_owned(),
            interval: draft.interval_minutes,
            limit: draft.max_items,
            quick_feed: preset == Some(LiveFolderProvider::Rss),
        };
        self.begin(EditorTarget::Folder(id), draft, anchor, cx);
    }

    /// Asks for the address of a feed folder that saving will create.
    pub(super) fn open_new_feed(&mut self, space: SpaceId, anchor: Rect, cx: &mut Context<Self>) {
        let defaults = FolderCommand::default();
        let draft = Draft {
            provider: LiveFolderProvider::Rss,
            source: String::new(),
            interval: defaults.live_interval_minutes,
            limit: defaults.live_max_items,
            quick_feed: true,
        };
        self.begin(EditorTarget::NewFeed(space), draft, anchor, cx);
    }

    fn begin(&mut self, target: EditorTarget, draft: Draft, anchor: Rect, cx: &mut Context<Self>) {
        self.provider = draft.provider;
        self.target = Some(target);
        self.quick_feed = draft.quick_feed;
        self.invalid = false;
        self.serial = self.serial.wrapping_add(1);
        self.update_source(draft.source, cx);
        self.interval.update(cx, |input, cx| {
            input.set_value(draft.interval.to_string(), cx);
        });
        self.limit
            .update(cx, |input, cx| input.set_value(draft.limit.to_string(), cx));
        let serial = self.serial;
        let editor = cx.weak_entity();
        self.host.with_popup_anchor(
            Box::new(move |parent, cx| {
                drop(editor.update(cx, |editor, cx| {
                    editor.complete_open(parent, anchor, serial, cx);
                }));
            }),
            cx,
        );
    }

    fn complete_open(
        &mut self,
        parent: AnyWindowHandle,
        anchor: Rect,
        serial: u64,
        cx: &mut Context<Self>,
    ) {
        if serial != self.serial || self.target.is_none() {
            return;
        }
        let Some(session) = self.session.upgrade() else {
            self.hide(cx);
            return;
        };
        let (offset, rtl) = {
            let session = session.read(cx);
            let client = session.window_state().client;
            (
                session.parent_offset_in_frame(parent.window_id(), &session.layout(), client),
                session.store().window().right_to_left,
            )
        };
        let height = if self.quick_feed {
            let theme = cx.theme();
            f32::from(
                LIVE_FOLDER_EDITOR.padding * 2.0
                    + theme.sizes.menu.border_width * 2.0
                    + theme.spacing.section_gap * 2.0
                    + theme.scale_font(theme.typography.size) * MENU_LINE_HEIGHT
                    + theme.sizes.settings.button_min_height * 2.0,
            )
        } else {
            f32::from(LIVE_FOLDER_EDITOR.max_height)
        };
        let Ok(geometry) = parent.update(cx, |_, window, cx| {
            FlyoutGeometry::compute(
                f32::from(LIVE_FOLDER_EDITOR.width),
                height,
                f32::from(cx.theme().resolve_radius(cx.theme().sizes.menu.radius)),
                f32::from(cx.theme().sizes.menu.border_width),
                window,
                cx,
            )
        }) else {
            self.hide(cx);
            return;
        };
        let weak = cx.weak_entity();
        let build: FlyoutContentBuilder = Rc::new(move |_, cx| {
            weak.upgrade().map_or_else(
                || div().into_any_element(),
                |editor| editor.read(cx).content(&editor, cx),
            )
        });
        let weak = cx.weak_entity();
        let dismiss: FlyoutDismissCallback = Rc::new(move |cx| {
            drop(weak.update(cx, Self::hide));
        });
        let source = self.source.clone();
        let fields = present_live_folder_fields(self.provider);
        let session = self.session.clone();
        let after_open: FlyoutAfterOpenHook = Rc::new(move |popup, window, cx| {
            if fields.enabled {
                source.focus_handle(cx).focus(window, cx);
            }
            popup.set_text_input_active(true);
            let session = session.clone();
            cx.defer(move |cx| {
                drop(session.update(cx, |session, cx| {
                    session.publish_text_input(Some(TextInputSurface::Popup), cx);
                }));
            });
        });
        self.flyout.open(
            parent,
            Rect {
                x: anchor.x - offset.0,
                y: anchor.y - offset.1,
                ..anchor
            },
            rtl,
            geometry,
            build,
            dismiss,
            Some(after_open),
            cx,
        );
    }

    pub(super) fn hide(&mut self, cx: &mut Context<Self>) {
        self.serial = self.serial.wrapping_add(1);
        let owned = self.target.take().is_some();
        self.flyout.hide(cx);
        if owned {
            self.surface.set(None);
            let session = self.session.clone();
            cx.defer(move |cx| {
                drop(session.update(cx, ShellSession::rename_flyout_closed));
            });
        }
    }

    pub(super) fn destroy(&self, cx: &mut App) {
        self.flyout.destroy(cx);
    }

    fn choose_provider(&mut self, provider: LiveFolderProvider, cx: &mut Context<Self>) {
        if self.provider == provider {
            return;
        }
        let source = if is_github_live_folder(provider) && is_github_live_folder(self.provider) {
            self.source.read(cx).value().to_owned()
        } else if is_github_live_folder(provider) {
            String::from("assignee:@me")
        } else {
            String::new()
        };
        self.provider = provider;
        self.invalid = false;
        self.update_source(source, cx);
        self.flyout.notify_content(cx);
    }

    fn update_source(&self, value: String, cx: &mut Context<Self>) {
        let fields = present_live_folder_fields(self.provider);
        self.source.update(cx, |input, cx| {
            input.set_label(kr_i18n::text(fields.source_label.fluent_id()), cx);
            input.set_placeholder(kr_i18n::text(fields.source_hint.fluent_id()), cx);
            input.set_read_only(!fields.enabled, cx);
            input.set_value(value, cx);
        });
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.target else {
            return;
        };
        let Some(interval) = numeric_value(&self.interval, MIN_INTERVAL..=MAX_INTERVAL, cx) else {
            self.reject(cx);
            return;
        };
        let Some(limit) = numeric_value(&self.limit, MIN_ITEMS..=MAX_ITEMS, cx) else {
            self.reject(cx);
            return;
        };
        let provider = self.provider;
        let source = if provider == LiveFolderProvider::Off {
            String::new()
        } else {
            self.source.read(cx).value().trim().to_owned()
        };
        if provider != LiveFolderProvider::Off && (source.is_empty() || source.len() > SOURCE_LIMIT)
        {
            self.reject(cx);
            return;
        }
        let session = self.session.clone();
        let weak = cx.weak_entity();
        let serial = self.serial;
        cx.defer(move |cx| {
            if weak.read_with(cx, |editor, _| editor.serial).ok() != Some(serial) {
                return;
            }
            let Some(session) = session.upgrade() else {
                return;
            };
            let browser = {
                let shell = session.read(cx);
                let store = shell.store();
                let current = match target {
                    EditorTarget::Folder(id) => store
                        .folders()
                        .find(id)
                        .is_some_and(|folder| folder.live_supported),
                    EditorTarget::NewFeed(space) => store.workspaces().active() == Some(space),
                };
                if !current {
                    return;
                }
                Rc::clone(shell.browser())
            };
            let (kind, folder, space) = match target {
                EditorTarget::Folder(id) => (FolderCommandKind::SetLive, Some(id), None),
                EditorTarget::NewFeed(space) => (FolderCommandKind::Create, None, Some(space)),
            };
            let accepted = browser
                .folder_command(
                    &FolderCommand {
                        kind,
                        folder,
                        space,
                        live_kind: provider,
                        live_source: &source,
                        live_interval_minutes: interval,
                        live_max_items: limit,
                        ..FolderCommand::default()
                    },
                    cx,
                )
                .is_ok();
            drop(weak.update(cx, |editor, cx| {
                if editor.serial == serial {
                    if accepted {
                        editor.hide(cx);
                    } else {
                        editor.reject(cx);
                    }
                }
            }));
        });
    }

    fn reject(&mut self, cx: &mut Context<Self>) {
        self.invalid = true;
        self.flyout.notify_content(cx);
    }

    fn sign_in(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let browser = Rc::clone(session.read(cx).browser());
        self.hide(cx);
        cx.defer(move |cx| browser.navigate(LOGIN_URL, Disposition::NewTab, cx));
    }

    fn content(&self, entity: &Entity<Self>, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let transparent = transparent_black().into();
        let border = theme.menu.border;
        let source = present_live_folder_fields(self.provider);
        let editor = entity.downgrade();
        let interval_editor = editor.clone();
        let limit_editor = editor.clone();
        let sign_in_editor = editor.clone();
        let provider_editor = editor.clone();
        let status = self.session.upgrade().and_then(|session| {
            let folder = session.read(cx).store().folders().find(self.folder()?)?;
            let sign_in = live_folder_needs_sign_in(folder);
            Some((
                sign_in,
                present_live_folder_feedback(folder)
                    .map(|feedback| SharedString::from(feedback.text.to_owned())),
            ))
        });
        let show_sign_in = is_github_live_folder(self.provider)
            && status.as_ref().is_some_and(|(sign_in, _)| *sign_in);
        let status = status.and_then(|(_, label)| label);
        let source_paint = theme.field_paint(transparent_black().into(), border);
        let field = div()
            .flex()
            .flex_col()
            .gap(theme.sizes.menu.padding)
            // The feed editor has room for one line, so the label asks again.
            .child(if self.invalid && self.quick_feed {
                t!("folders-live-folder-feed-invalid")
            } else {
                kr_i18n::text(source.source_label.fluent_id())
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .min_h(theme.sizes.settings.button_min_height)
                    .px(theme.sizes.settings.button_padding_inline)
                    .rounded(theme.corner(|corners| corners.field, theme.radii.control_resource))
                    .border(theme.sizes.menu.border_width)
                    .border_color(source_paint.border)
                    .bg(source_paint.rest)
                    .child(self.source.clone()),
            );
        div()
            .id("live-folder-editor")
            .size_full()
            .overflow_y_scroll()
            .p(LIVE_FOLDER_EDITOR.padding)
            .flex()
            .flex_col()
            .gap(theme.spacing.section_gap)
            .font_family(theme.typography.family.clone())
            .text_size(theme.scale_font(theme.typography.size))
            .line_height(gpui::relative(MENU_LINE_HEIGHT))
            .text_color(theme.palette.text)
            .when(!self.quick_feed, |root| {
                root.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(theme.sizes.menu.padding)
                        .child(t!("folders-live-folder-provider"))
                        .children(PROVIDERS.into_iter().map(|(provider, label)| {
                            let selection = provider_editor.clone();
                            EditorButton::new(
                                ("live-source-provider", provider as u32),
                                kr_i18n::text(label.fluent_id()),
                                move |cx| {
                                    drop(selection.update(cx, |editor, cx| {
                                        editor.choose_provider(provider, cx);
                                    }));
                                },
                            )
                            .provider(provider, self.provider == provider)
                        })),
                )
            })
            .child(field)
            .when(!self.quick_feed, |root| {
                root.child(
                    div()
                        .flex()
                        .gap(theme.spacing.section_gap)
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .gap(theme.sizes.menu.padding)
                                .child(t!("folders-live-folder-interval"))
                                .child(
                                    spin_box(
                                        "live-folder-interval",
                                        t!("folders-live-folder-interval"),
                                        &self.interval,
                                        MIN_INTERVAL..=MAX_INTERVAL,
                                        15.0,
                                        interval_editor,
                                        cx,
                                    )
                                    .enabled(source.enabled)
                                    .border_color(border)
                                    .surface_color(transparent),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .gap(theme.sizes.menu.padding)
                                .child(t!("folders-live-folder-limit"))
                                .child(
                                    spin_box(
                                        "live-folder-limit",
                                        t!("folders-live-folder-limit"),
                                        &self.limit,
                                        MIN_ITEMS..=MAX_ITEMS,
                                        1.0,
                                        limit_editor,
                                        cx,
                                    )
                                    .enabled(source.enabled)
                                    .border_color(border)
                                    .surface_color(transparent),
                                ),
                        ),
                )
                .child(
                    div()
                        .text_color(theme.palette.text_muted)
                        .child(t!("folders-live-folder-help")),
                )
            })
            .when(show_sign_in, |root| {
                root.child(t!("folders-live-folder-signed-out"))
                    .child(EditorButton::new(
                        "live-folder-sign-in",
                        t!("folders-live-folder-sign-in"),
                        move |cx| drop(sign_in_editor.update(cx, Self::sign_in)),
                    ))
            })
            .when_some(
                status.filter(|_| !self.quick_feed && !show_sign_in),
                ParentElement::child,
            )
            .when(self.invalid && !self.quick_feed, |root| {
                root.child(t!("folders-live-folder-invalid"))
            })
            .child(EditorButton::new(
                "live-folder-save",
                t!("folders-save-folder"),
                move |cx| drop(editor.update(cx, Self::save)),
            ))
            .into_any_element()
    }
}

fn numeric_input(id: &'static str, label: SharedString, cx: &mut App) -> Entity<TextInput> {
    cx.new(|cx| {
        let mut input = TextInput::new(id, label, cx);
        input.set_variant(TextInputVariant::Bare, cx);
        input.set_policy(
            TextInputPolicy {
                scope: TextInputScope::Number,
                ..TextInputPolicy::default()
            },
            cx,
        );
        input
    })
}

fn numeric_value(
    input: &Entity<TextInput>,
    range: std::ops::RangeInclusive<u32>,
    cx: &App,
) -> Option<u32> {
    input
        .read(cx)
        .value()
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|value| range.contains(value))
}

fn spin_box(
    id: &'static str,
    label: SharedString,
    input: &Entity<TextInput>,
    range: std::ops::RangeInclusive<u32>,
    step: f32,
    editor: WeakEntity<LiveFolderEditor>,
    cx: &App,
) -> NumberBox {
    #[expect(
        clippy::cast_precision_loss,
        reason = "the editor only uses small integral layout steps"
    )]
    let (min, max) = (*range.start() as f32, *range.end() as f32);
    let value = input.read(cx).value().parse().unwrap_or(min);
    let input = input.clone();
    NumberBox::new(id, label, input.clone(), value)
        .range(min, max)
        .step(step)
        .on_change(move |value, _, cx| {
            input.update(cx, |input, cx| input.set_value(format!("{value:.0}"), cx));
            drop(editor.update(cx, |editor, cx| editor.flyout.notify_content(cx)));
        })
}

#[derive(IntoElement)]
struct EditorButton {
    id: gpui::ElementId,
    label: SharedString,
    icon: Option<&'static str>,
    selected: bool,
    action: Box<dyn Fn(&mut App)>,
}

impl EditorButton {
    fn new(
        id: impl Into<gpui::ElementId>,
        label: SharedString,
        action: impl Fn(&mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            label,
            icon: None,
            selected: false,
            action: Box::new(action),
        }
    }

    fn provider(mut self, provider: LiveFolderProvider, selected: bool) -> Self {
        self.icon = provider_icon(provider);
        self.selected = selected;
        self
    }
}

impl RenderOnce for EditorButton {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let ink = theme.palette.text;
        let mut paint = theme.button_paint(transparent_black().into(), theme.menu.border);
        if self.selected {
            paint.border = theme
                .look_colors()
                .map_or(theme.palette.text_muted, |_| theme.accent);
        }
        div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.label.clone())
            .tab_stop(true)
            .min_h(theme.sizes.settings.button_min_height)
            .px(theme.sizes.settings.button_padding_inline)
            .flex()
            .items_center()
            .gap(theme.spacing.tab_icon_gap)
            .rounded(theme.corner(|corners| corners.button, theme.radii.control_resource))
            .border(theme.sizes.menu.border_width)
            .painted(paint)
            .on_click(move |_, _, cx| (self.action)(cx))
            .when_some(self.icon, |control, icon| {
                control.child(
                    svg()
                        .path(icon)
                        .size(theme.spacing.icon_size)
                        .text_color(ink),
                )
            })
            .child(self.label)
    }
}
