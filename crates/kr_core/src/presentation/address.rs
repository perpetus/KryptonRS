//! Address display and editor rules shared by the browser window and quick window.

use std::num::NonZeroU32;

use crate::core::flags::Flags;
use crate::layout::shell_layout::ShellLayout;
use crate::model::{
    actions::Action,
    address::{AddressSelection, display_url_authority},
    appearance::{
        AppearanceFlag, AppearancePrefs, SearchBarBehavior, selected_search_bar_behavior,
    },
    layout::{LayoutFlag, TabLayout, tab_layout_of},
    loading_progress::is_progress_page,
    navigation::SecurityLevel,
    suggestions::Suggestion,
    ui_text::{address::AddressText, navigation::NavigationText},
};
use crate::presentation::{
    actions::{ActionItem, ActionRows, present_dictation_action},
    chrome_layout::address_chrome_visible,
};
use crate::state::{command_bar::CommandBarState, loading_state::NavigationState};

/// Text for the idle address field. Browser strings are borrowed verbatim.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddressDisplayText<'a> {
    Browser(&'a str),
    Placeholder(AddressText),
}

/// The security button's visibility, browser level and localized accessible name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SiteSecurity {
    pub visible: bool,
    pub level: SecurityLevel,
    pub label: NavigationText,
}

/// Idle address display data. The renderer handles shaping and overflow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddressDisplay<'a> {
    pub text: AddressDisplayText<'a>,
    pub security: SiteSecurity,
}

/// Show the smaller web address only while the field is idle, with the quick
/// window retaining the full URL when the browser provides no display text.
#[must_use]
pub fn present_address<'a>(
    navigation: &'a NavigationState,
    bar: &CommandBarState,
    layout: &ShellLayout,
    prefs: Flags<LayoutFlag>,
    actions: &ActionRows,
) -> AddressDisplay<'a> {
    let nav = navigation.nav();
    let display_text = if layout.quick {
        if nav.display_text.is_empty() {
            nav.full_url.as_str()
        } else {
            nav.display_text.as_str()
        }
    } else if prefs.has(LayoutFlag::MinimalAddress)
        && !navigation.address_focused()
        && !bar.open
        && is_progress_page(&nav.full_url)
    {
        display_url_authority(&nav.full_url)
    } else {
        nav.display_text.as_str()
    };
    let show_security = if layout.quick {
        !layout.address_only && !actions.has_site_tools()
    } else {
        tab_layout_of(prefs) != TabLayout::Vertical || !actions.has_site_tools()
    };
    AddressDisplay {
        text: if display_text.is_empty() {
            AddressDisplayText::Placeholder(AddressText::Address)
        } else {
            AddressDisplayText::Browser(display_text)
        },
        security: SiteSecurity {
            visible: show_security,
            level: nav.security,
            label: NavigationText::Security,
        },
    }
}

/// Placement of the command bar relative to the fixed address controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandBarPlacement {
    Attached,
    Floating,
}

/// The visible command bar uses the accepted browser suggestions without copying
/// their text or classification ranges.
#[derive(Debug)]
pub struct CommandBar<'a> {
    pub open: bool,
    pub placement: CommandBarPlacement,
    pub automatic_focus: Option<u64>,
    pub menu_backdrop: bool,
    pub show_glow: bool,
    pub address_only: bool,
    pub tab_search: bool,
    pub text: &'a str,
    pub select_all: bool,
    pub selection: AddressSelection,
    pub edit_revision: u64,
    pub open_serial: u32,
    pub suggestions: &'a [Suggestion],
    pub waiting: bool,
    pub suggestion_request: Option<NonZeroU32>,
    pub suggestion_generation: u64,
    pub selected: Option<usize>,
    pub microphone: Option<ActionItem<'a>>,
    pub listening: bool,
    pub voice_serial: u32,
    pub voice_level: f32,
}

/// A launcher always floats. Attached editors follow the layout and appearance rule.
#[must_use]
pub fn present_command_bar<'a>(
    bar: &'a CommandBarState,
    navigation: &NavigationState,
    layout: &ShellLayout,
    prefs: &AppearancePrefs,
    actions: &'a [Action],
) -> CommandBar<'a> {
    let floating = bar.launcher
        || bar.open
            && (!address_chrome_visible(layout)
                || match selected_search_bar_behavior(prefs) {
                    SearchBarBehavior::AlwaysFloating => true,
                    SearchBarBehavior::FloatingOnType => bar.typed,
                    SearchBarBehavior::Normal => false,
                });
    let dictates =
        bar.open && !bar.tab_search && navigation.address_focused() && !bar.selection.composing;
    let microphone = if dictates {
        present_dictation_action(actions)
    } else {
        None
    };

    CommandBar {
        open: bar.open,
        placement: if floating {
            CommandBarPlacement::Floating
        } else {
            CommandBarPlacement::Attached
        },
        automatic_focus: bar.automatic_focus,
        menu_backdrop: prefs.flags.has(AppearanceFlag::SearchBarMenuBackdrop),
        show_glow: !prefs.flags.has(AppearanceFlag::HideAddressGlow),
        address_only: layout.address_only,
        tab_search: bar.tab_search,
        text: &bar.text,
        select_all: bar.select_all,
        selection: bar.selection,
        edit_revision: bar.edit_revision,
        open_serial: bar.open_serial,
        suggestions: bar.display_suggestions(),
        waiting: bar.waiting_for_suggestions(),
        suggestion_request: bar.request_id(),
        suggestion_generation: bar.generation,
        selected: bar.selected(),
        microphone,
        listening: microphone.is_some_and(|action| action.active),
        voice_serial: bar.voice_serial,
        voice_level: bar.voice_level,
    }
}
