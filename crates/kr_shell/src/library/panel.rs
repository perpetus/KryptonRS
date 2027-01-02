//! The panel view: its rail, footer and the section beside them.

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, Context, Entity, FocusHandle, KeyDownEvent, Render, Role,
    Subscription, WeakEntity, Window, canvas, div, linear_color_stop, linear_gradient, px,
};
use kr_core::{
    model::library::{LIBRARY_SECTION_COUNT, LibrarySection},
    presentation::library::sections::library_section_text,
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, Sprite, SpriteIcon,
    color::with_opacity,
    tokens::{library::LIBRARY, library_panel::PANEL_EASE},
};

use super::{
    colors::{LibraryColors, css_shadow},
    list::ListSection,
    media::MediaSection,
    spaces::SpacesSection,
};
use crate::{
    ChromeSurface, ShellSession, TextInputSurface, calendar::prepare_library_calendar,
    chrome::tooltip::tooltip_dismiss,
};

/// Section sprites by [`LibrarySection::index`].
const SPRITES: [Sprite; LIBRARY_SECTION_COUNT] = [
    Sprite::Media,
    Sprite::Downloads,
    Sprite::Boosts,
    Sprite::Spaces,
    Sprite::History,
    Sprite::Routing,
];

/// The open Library. The shell creates it on first use and drops it once the
/// panel has been closed for a while.
pub(crate) struct LibraryPanel {
    session: WeakEntity<ShellSession>,
    focus: FocusHandle,
    sprites: [Entity<SpriteIcon>; LIBRARY_SECTION_COUNT],
    /// Sections already shown, which appear at once from then on.
    shown: [bool; LIBRARY_SECTION_COUNT],
    fading: Option<LibrarySection>,
    pressed: Option<LibrarySection>,
    released: Option<LibrarySection>,
    customizing: bool,
    /// Sections drawn as a searchable list, created when first shown.
    lists: [Option<Entity<ListSection>>; LIBRARY_SECTION_COUNT],
    media: Option<Entity<MediaSection>>,
    spaces: Option<Entity<SpacesSection>>,
    focused: Option<LibrarySection>,
    /// The question the keyboard was last taken for.
    asked: Option<u64>,
    _library: Subscription,
}

impl LibraryPanel {
    pub(crate) fn new(session: &Entity<ShellSession>, cx: &mut Context<Self>) -> Self {
        let signal = session.read(cx).library_signal();
        prepare_library_calendar(cx);
        Self {
            session: session.downgrade(),
            focus: cx.focus_handle(),
            sprites: SPRITES
                .map(|sprite| cx.new(|_| SpriteIcon::new(sprite, LIBRARY.tab_icon_size))),
            shown: [false; LIBRARY_SECTION_COUNT],
            fading: None,
            pressed: None,
            released: None,
            customizing: false,
            lists: Default::default(),
            media: None,
            spaces: None,
            focused: None,
            asked: None,
            _library: cx.observe(&signal, |_, _, cx| cx.notify()),
        }
    }

    pub(super) const fn session(&self) -> &WeakEntity<ShellSession> {
        &self.session
    }

    pub(super) const fn customizing(&self) -> bool {
        self.customizing
    }

    pub(super) const fn pressed(&self) -> Option<LibrarySection> {
        self.pressed
    }

    /// Whether `section`'s pressed look is moving in or out.
    pub(super) fn was_pressed(&self, section: LibrarySection) -> bool {
        self.pressed == Some(section) || self.released == Some(section)
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "a section's index is below LIBRARY_SECTION_COUNT"
    )]
    pub(super) const fn sprite(&self, section: LibrarySection) -> &Entity<SpriteIcon> {
        &self.sprites[section.index()]
    }

    fn list(&self, section: LibrarySection) -> Option<&Entity<ListSection>> {
        self.lists.get(section.index())?.as_ref()
    }

    fn mount_list(&mut self, section: LibrarySection, cx: &mut Context<Self>) {
        match section {
            LibrarySection::Media => {
                let session = self.session.clone();
                self.media
                    .get_or_insert_with(|| cx.new(|cx| MediaSection::new(session, cx)));
                return;
            }
            LibrarySection::Spaces => {
                if self.spaces.is_none()
                    && let Some(session) = self.session.upgrade()
                {
                    self.spaces = Some(cx.new(|cx| SpacesSection::new(&session, cx)));
                }
                return;
            }
            LibrarySection::History
            | LibrarySection::Downloads
            | LibrarySection::Boosts
            | LibrarySection::Routing => {}
        }
        let session = self.session.clone();
        if let Some(slot) = self.lists.get_mut(section.index())
            && slot.is_none()
        {
            *slot = Some(cx.new(|cx| ListSection::new(session, section, cx)));
        }
    }

    /// Takes keyboard focus for the panel's window.
    pub(crate) fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let section = session.read(cx).store().library().section;
        if let Some(list) = self.list(section).cloned() {
            list.update(cx, |list, cx| list.focus(window, cx));
            return;
        }
        if section == LibrarySection::Media
            && let Some(media) = self.media.clone()
            && media.update(cx, |media, cx| media.focus(window, cx))
        {
            return;
        }
        window.focus(&self.focus, cx);
        session.update(cx, |session, cx| {
            session.publish_text_input(Some(TextInputSurface::Chrome(ChromeSurface::Library)), cx);
        });
    }

    /// Ends whatever only makes sense while the panel is open.
    pub(crate) fn closing(&mut self, cx: &mut Context<Self>) {
        self.customizing = false;
        self.focused = None;
        if let Some(spaces) = &self.spaces {
            spaces.update(cx, SpacesSection::closing);
        }
        self.pressed = None;
        self.released = None;
        tooltip_dismiss(cx);
        cx.notify();
    }

    pub(super) fn close(&self, cx: &mut Context<Self>) {
        self.update_session(cx, ShellSession::dismiss_library);
    }

    /// Sends an intent to the session once this view's own update has ended.
    pub(super) fn update_session(
        &self,
        cx: &mut Context<Self>,
        update: impl FnOnce(&mut ShellSession, &mut Context<ShellSession>) + 'static,
    ) {
        let session = self.session.clone();
        cx.defer(move |cx| {
            if let Err(error) = session.update(cx, update) {
                log::debug!("library: the session closed before an update ran: {error}");
            }
        });
    }

    pub(super) fn toggle_customizing(&mut self, cx: &mut Context<Self>) {
        self.customizing = !self.customizing;
        cx.notify();
    }

    pub(super) fn set_tab_shown(
        &self,
        section: LibrarySection,
        shown: bool,
        cx: &mut Context<Self>,
    ) {
        self.update_session(cx, move |session, cx| {
            session.update_library(cx, |store| store.set_library_rail_section(section, shown));
        });
    }

    pub(super) fn press_tab(&mut self, section: Option<LibrarySection>, cx: &mut Context<Self>) {
        if self.pressed == section {
            return;
        }
        self.released = self.pressed;
        self.pressed = section;
        cx.notify();
    }

    pub(super) fn select_section(
        &self,
        section: LibrarySection,
        _window: &Window,
        cx: &mut Context<Self>,
    ) {
        let selected = self
            .session
            .upgrade()
            .is_some_and(|session| session.read(cx).store().library().section == section);
        if selected {
            return;
        }
        if cx.theme().animations_enabled(cx) {
            let ms = LIBRARY.sprite_ms * cx.theme().customization.motion_speed.scale();
            self.sprite(section).update(cx, |sprite, cx| {
                let last = SPRITES
                    .get(section.index())
                    .map_or(0, |sprite| sprite.frame_count().saturating_sub(1));
                sprite.play(0, last, ms, false, false, cx);
            });
        }
        self.update_session(cx, move |session, cx| {
            session.dispatch(
                kr_core::command::UiCommand::Library(
                    kr_core::command::library::LibraryAction::Select(section),
                ),
                kr_core::command::CommandOrigin::User,
                cx,
            );
        });
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        if event.keystroke.key != "escape" || modifiers.modified() {
            return;
        }
        cx.stop_propagation();
        if self.answer(false, cx) {
            return;
        }
        let active = self
            .session
            .upgrade()
            .map(|session| session.read(cx).store().library().section);
        if let Some(list) = active.and_then(|section| self.list(section)).cloned()
            && list.update(cx, ListSection::escape)
        {
            return;
        }
        if active == Some(LibrarySection::Media)
            && let Some(media) = self.media.clone()
            && media.update(cx, MediaSection::escape)
        {
            return;
        }
        if active == Some(LibrarySection::Spaces)
            && let Some(spaces) = self.spaces.clone()
            && spaces.update(cx, SpacesSection::escape)
        {
            return;
        }
        self.close(cx);
    }

    /// Marks `section` as shown. The first time, its content fades in.
    fn track_shown(&mut self, section: LibrarySection) {
        if let Some(shown) = self.shown.get_mut(section.index())
            && !std::mem::replace(shown, true)
        {
            self.fading = Some(section);
        } else if self.fading != Some(section) {
            self.fading = None;
        }
    }

    fn sync_sprites(&self, active: LibrarySection, downloading: bool, cx: &mut Context<Self>) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let colors = LibraryColors::resolve(session.read(cx), cx);
        for (index, sprite) in self.sprites.iter().enumerate() {
            let filled = index == active.index()
                || (downloading && index == LibrarySection::Downloads.index());
            let fill = if filled {
                colors.icon_fill
            } else {
                with_opacity(colors.icon_fill, 0.0)
            };
            sprite.update(cx, |sprite, cx| {
                sprite.set_colors(colors.icon, fill, false, cx);
            });
        }
    }
}

impl Render for LibraryPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(session) = self.session.upgrade() else {
            return div().into_any_element();
        };
        let (section, downloading, on_right, client_height, colors) = {
            let session = session.read(cx);
            let library = session.store().library();
            (
                library.section,
                kr_core::presentation::library::downloads::present_download_stack(library)
                    .downloading,
                session.library_layout().on_right,
                px(session.window_state().client.height),
                LibraryColors::resolve(session, cx),
            )
        };
        self.track_shown(section);
        self.mount_list(section, cx);
        // Showing another section moves the keyboard to its search field.
        if self
            .focused
            .replace(section)
            .is_some_and(|previous| previous != section)
        {
            let panel = cx.weak_entity();
            window.on_next_frame(move |window, cx| {
                let _closed = panel.update(cx, |panel, cx| panel.focus(window, cx));
            });
        }
        // A question takes the keyboard, so Escape answers it. The section
        // gets it back afterwards.
        let asked = session
            .read(cx)
            .store()
            .library()
            .confirmation
            .map(|request| request.serial);
        if self.asked != asked {
            self.asked = asked;
            let panel = cx.weak_entity();
            window.on_next_frame(move |window, cx| {
                let _closed = panel.update(cx, |panel, cx| {
                    if panel.asked.is_some() {
                        window.focus(&panel.focus, cx);
                    } else {
                        panel.focus(window, cx);
                    }
                });
            });
        }
        let origin = session.read(cx).library_origin();
        self.sync_sprites(section, downloading, cx);
        let showing_media =
            section == LibrarySection::Media && session.read(cx).store().library().open;
        if !showing_media && let Some(media) = &self.media {
            media.update(cx, |media, _| media.hide(window));
        }

        let highlight = with_opacity(kr_ui::color::rgb(0x00FF_FFFF), LIBRARY.side_highlight_alpha);
        let clear = with_opacity(highlight, 0.0);
        // The highlight and shadow both sit on the edge facing the content.
        let (angle, shadow) = if on_right {
            (270.0, -LIBRARY.side_shadow_offset)
        } else {
            (90.0, LIBRARY.side_shadow_offset)
        };
        let side = div()
            .flex()
            .flex_none()
            .flex_col()
            .justify_between()
            .w(LIBRARY.side_width)
            .h_full()
            .when(!colors.high_contrast, |el| {
                el.bg(linear_gradient(
                    angle,
                    linear_color_stop(clear, 0.0),
                    linear_color_stop(highlight, 1.0),
                ))
                .shadow(css_shadow(
                    with_opacity(kr_ui::color::rgb(0), LIBRARY.side_shadow_alpha),
                    shadow,
                    px(0.0),
                    LIBRARY.side_shadow_blur,
                    px(0.0),
                ))
            })
            .child(div())
            .child(self.render_rail(client_height, colors, cx))
            .child(self.render_footer(on_right, colors, cx));

        let fades = self.fading == Some(section) && cx.theme().animations_enabled(cx);
        let content = div()
            .id(("library-section", section.index()))
            .role(Role::TabPanel)
            .aria_label(kr_i18n::text(library_section_text(section).fluent_id()))
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .relative()
            .h_full()
            .overflow_hidden()
            .children(self.list(section).cloned())
            .when(section == LibrarySection::Media, |el| {
                el.children(self.media.clone())
            })
            .when(section == LibrarySection::Spaces, |el| {
                el.children(self.spaces.clone())
            })
            .children(Self::render_confirmation(session.read(cx), colors, cx));
        let content = if fades {
            content
                .with_animation(
                    ("library-section-fade", section.index()),
                    Animation::new(cx.theme().duration(LIBRARY.section_fade_ms))
                        .with_easing(PANEL_EASE.easing()),
                    Styled::opacity,
                )
                .into_any_element()
        } else {
            content.into_any_element()
        };

        div()
            .id("library-panel")
            .role(Role::Dialog)
            .aria_label(t!("library-library"))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .flex()
            .when(on_right, Styled::flex_row_reverse)
            .text_color(colors.text)
            .child(
                canvas(
                    move |bounds, window, _| origin.set(window.visual_bounds(bounds).origin),
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(side)
            .child(content)
            .into_any_element()
    }
}
