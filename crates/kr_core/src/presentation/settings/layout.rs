//! Settings layout presets, toggle visibility and edits.

use crate::core::flags::Flags;
use crate::layout::{
    horizontal_layout::with_tab_layout,
    shell_layout::{compact_target, frameless, with_browser_layout},
};
use crate::model::{
    layout::{
        CompactMode, LayoutFlag, LayoutPrefs, PageMargins, TabLayout, ToolbarLayout,
        browser_layout_of, tab_layout_of,
    },
    settings::{LayoutChoice, LayoutEdit},
    ui_text::{layout::LayoutText, settings::SettingsText},
};

/// One of the six layout cards, in source order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutChoiceItem {
    pub choice: LayoutChoice,
    pub label: LayoutText,
    pub horizontal: bool,
}

/// Layout card order is shared with onboarding.
pub const SETTINGS_LAYOUTS: [LayoutChoiceItem; 6] = {
    use LayoutChoice as Choice;
    use LayoutText as Text;
    [
        LayoutChoiceItem {
            choice: Choice::Classic,
            label: Text::LayoutClassic,
            horizontal: true,
        },
        LayoutChoiceItem {
            choice: Choice::Compact,
            label: Text::LayoutCompact,
            horizontal: true,
        },
        LayoutChoiceItem {
            choice: Choice::Dynamic,
            label: Text::LayoutDynamic,
            horizontal: true,
        },
        LayoutChoiceItem {
            choice: Choice::Sidebar,
            label: Text::LayoutSidebar,
            horizontal: false,
        },
        LayoutChoiceItem {
            choice: Choice::SidebarAndToolbar,
            label: Text::LayoutSidebarToolbar,
            horizontal: false,
        },
        LayoutChoiceItem {
            choice: Choice::Collapsed,
            label: Text::LayoutCollapsed,
            horizontal: false,
        },
    ]
};

/// Layout preferences displayed in standalone Settings rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutOption {
    SeamlessToolbar,
    SidebarRight,
    CenteredAddress,
    MinimalAddress,
    RoundedFrame,
    NarrowSidebarRail,
    CompactMode,
    PinSidebar,
    PinTop,
    PageMargins,
    NewTabsAtTop,
    MiddleClickSleep,
    QuickWindowForExternalLinks,
    QuickWindowGlobalShortcut,
    GlanceShiftClick,
    GlanceCrossSite,
    WorkspaceSwipe,
}

/// The source's nine availability-gated toggles, in its control order.
pub const SETTINGS_LAYOUT_OPTIONS: [(LayoutOption, super::text::SettingsLabel); 9] = {
    use super::text::SettingsLabel;
    use LayoutOption as Option;
    use SettingsText as Text;
    [
        (
            Option::SeamlessToolbar,
            SettingsLabel::Layout(LayoutText::SettingsSeamlessToolbar),
        ),
        (
            Option::SidebarRight,
            SettingsLabel::Settings(Text::SettingsSidebarRight),
        ),
        (
            Option::CenteredAddress,
            SettingsLabel::Settings(Text::SettingsCenteredAddress),
        ),
        (
            Option::MinimalAddress,
            SettingsLabel::Settings(Text::SettingsMinimalAddress),
        ),
        (
            Option::RoundedFrame,
            SettingsLabel::Settings(Text::SettingsRoundedFrame),
        ),
        (
            Option::NarrowSidebarRail,
            SettingsLabel::Settings(Text::SettingsNarrowRail),
        ),
        (
            Option::CompactMode,
            SettingsLabel::Settings(Text::SettingsFrameless),
        ),
        (
            Option::PinSidebar,
            SettingsLabel::Settings(Text::SettingsFramelessPinSidebar),
        ),
        (
            Option::PinTop,
            SettingsLabel::Settings(Text::SettingsFramelessPinTop),
        ),
    ]
};

/// Horizontal choices take precedence over saved vertical arrangement flags.
#[must_use]
pub fn selected_layout(prefs: &LayoutPrefs) -> LayoutChoice {
    match tab_layout_of(prefs.flags) {
        TabLayout::Classic => LayoutChoice::Classic,
        TabLayout::Compact => LayoutChoice::Compact,
        TabLayout::Dynamic => LayoutChoice::Dynamic,
        TabLayout::Vertical => match browser_layout_of(prefs.flags) {
            ToolbarLayout::Single => LayoutChoice::Sidebar,
            ToolbarLayout::Multiple => LayoutChoice::SidebarAndToolbar,
            ToolbarLayout::Collapsed => LayoutChoice::Collapsed,
        },
    }
}

/// Select a layout card. Horizontal cards preserve the saved vertical arrangement.
#[must_use]
pub fn select_layout(mut prefs: LayoutPrefs, choice: LayoutChoice) -> LayoutPrefs {
    let flags = prefs.flags;
    prefs.flags = match choice {
        LayoutChoice::Classic => with_tab_layout(flags, TabLayout::Classic),
        LayoutChoice::Compact => with_tab_layout(flags, TabLayout::Compact),
        LayoutChoice::Dynamic => with_tab_layout(flags, TabLayout::Dynamic),
        LayoutChoice::Sidebar => with_tab_layout(
            with_browser_layout(flags, ToolbarLayout::Single),
            TabLayout::Vertical,
        ),
        LayoutChoice::Collapsed => with_tab_layout(
            with_browser_layout(flags, ToolbarLayout::Collapsed),
            TabLayout::Vertical,
        ),
        LayoutChoice::SidebarAndToolbar => with_tab_layout(
            with_browser_layout(flags, ToolbarLayout::Multiple),
            TabLayout::Vertical,
        ),
    };
    prefs
}

fn explicit_targets(flags: &mut Flags<LayoutFlag>) {
    if !flags.has(LayoutFlag::CompactTargetsExplicit)
        && !flags.has(LayoutFlag::CompactHideSidebar)
        && !flags.has(LayoutFlag::CompactHideToolbar)
    {
        let target = if tab_layout_of(*flags) == TabLayout::Vertical {
            LayoutFlag::CompactHideSidebar
        } else {
            LayoutFlag::CompactHideToolbar
        };
        flags.set(target, true);
    }
    flags.set(LayoutFlag::CompactTargetsExplicit, true);
}

/// Apply a typed edit without disturbing unrelated layout preferences.
#[must_use]
pub fn edit_layout(mut prefs: LayoutPrefs, edit: LayoutEdit) -> LayoutPrefs {
    let flags = &mut prefs.flags;
    match edit {
        LayoutEdit::SeamlessToolbar(on) => flags.set(LayoutFlag::SeamlessToolbar, on),
        LayoutEdit::SidebarRight(on) => flags.set(LayoutFlag::SidebarRight, on),
        LayoutEdit::CenteredAddress(on) => flags.set(LayoutFlag::CenteredAddress, on),
        LayoutEdit::MinimalAddress(on) => flags.set(LayoutFlag::MinimalAddress, on),
        LayoutEdit::RoundedFrame(on) => flags.set(LayoutFlag::SquareFrame, !on),
        LayoutEdit::PageMargins(margins) => {
            flags.set(
                LayoutFlag::CompactPageBorders,
                margins == PageMargins::Compact,
            );
            flags.set(LayoutFlag::MinimalMargins, margins == PageMargins::Minimal);
        }
        LayoutEdit::NarrowSidebarRail(on) => flags.set(LayoutFlag::NarrowSidebarRail, on),
        LayoutEdit::CompactMode(on) => {
            if on
                && !flags.has(LayoutFlag::CompactMode)
                && !flags.has(LayoutFlag::CompactTargetsExplicit)
                && tab_layout_of(*flags) == TabLayout::Vertical
            {
                flags.set(LayoutFlag::CompactHideSidebar, true);
                flags.set(LayoutFlag::CompactHideToolbar, true);
                flags.set(LayoutFlag::CompactTargetsExplicit, true);
            }
            flags.set(LayoutFlag::CompactMode, on);
            flags.set(LayoutFlag::FramelessMode, on);
        }
        LayoutEdit::PinTop(on) => {
            explicit_targets(flags);
            flags.set(LayoutFlag::CompactHideToolbar, !on);
        }
        LayoutEdit::PinSidebar(on) => {
            explicit_targets(flags);
            flags.set(LayoutFlag::CompactHideSidebar, !on);
        }
        LayoutEdit::WorkspaceSwipe(on) => flags.set(LayoutFlag::WorkspaceSwipe, on),
        LayoutEdit::NewTabsAtTop(on) => flags.set(LayoutFlag::NewTabsAtEnd, !on),
        LayoutEdit::MiddleClickSleep(on) => flags.set(LayoutFlag::MiddleClickSleep, on),
        LayoutEdit::QuickWindowForExternalLinks(on) => {
            flags.set(LayoutFlag::ExternalLinksInMain, !on);
        }
        LayoutEdit::QuickWindowGlobalShortcut(on) => {
            flags.set(LayoutFlag::QuickWindowGlobalShortcutOff, !on);
        }
        LayoutEdit::GlanceShiftClick(on) => flags.set(LayoutFlag::GlanceShiftClickOff, !on),
        LayoutEdit::GlanceCrossSite(on) => flags.set(LayoutFlag::GlanceCrossSiteOff, !on),
    }
    prefs
}

/// Read the switch value. Page margins have their own typed selection.
#[must_use]
pub fn layout_option_value(prefs: &LayoutPrefs, option: LayoutOption) -> Option<bool> {
    let mut flags = prefs.flags;
    Some(match option {
        LayoutOption::SeamlessToolbar => flags.has(LayoutFlag::SeamlessToolbar),
        LayoutOption::SidebarRight => flags.has(LayoutFlag::SidebarRight),
        LayoutOption::CenteredAddress => flags.has(LayoutFlag::CenteredAddress),
        LayoutOption::MinimalAddress => flags.has(LayoutFlag::MinimalAddress),
        LayoutOption::RoundedFrame => !flags.has(LayoutFlag::SquareFrame),
        LayoutOption::NarrowSidebarRail => flags.has(LayoutFlag::NarrowSidebarRail),
        LayoutOption::CompactMode => flags.has(LayoutFlag::CompactMode),
        LayoutOption::PinSidebar | LayoutOption::PinTop => {
            explicit_targets(&mut flags);
            !flags.has(if option == LayoutOption::PinTop {
                LayoutFlag::CompactHideToolbar
            } else {
                LayoutFlag::CompactHideSidebar
            })
        }
        LayoutOption::PageMargins => return None,
        LayoutOption::NewTabsAtTop => !flags.has(LayoutFlag::NewTabsAtEnd),
        LayoutOption::MiddleClickSleep => flags.has(LayoutFlag::MiddleClickSleep),
        LayoutOption::QuickWindowForExternalLinks => !flags.has(LayoutFlag::ExternalLinksInMain),
        LayoutOption::QuickWindowGlobalShortcut => {
            !flags.has(LayoutFlag::QuickWindowGlobalShortcutOff)
        }
        LayoutOption::GlanceShiftClick => !flags.has(LayoutFlag::GlanceShiftClickOff),
        LayoutOption::GlanceCrossSite => !flags.has(LayoutFlag::GlanceCrossSiteOff),
        LayoutOption::WorkspaceSwipe => flags.has(LayoutFlag::WorkspaceSwipe),
    })
}

/// Test where a layout option is applicable independently of edit capability.
#[must_use]
pub fn layout_option_available(prefs: &LayoutPrefs, option: LayoutOption) -> bool {
    let flags = prefs.flags;
    let tabs = tab_layout_of(flags);
    let vertical = tabs == TabLayout::Vertical;
    let toolbar = browser_layout_of(flags);
    let compact = flags.has(LayoutFlag::CompactMode);
    match option {
        LayoutOption::SeamlessToolbar => {
            tabs != TabLayout::Dynamic
                && (!vertical || toolbar != ToolbarLayout::Single)
                && !matches!(
                    compact_target(flags, toolbar),
                    CompactMode::HideToolbar | CompactMode::HideBoth
                )
        }
        LayoutOption::SidebarRight | LayoutOption::NewTabsAtTop => vertical,
        LayoutOption::NarrowSidebarRail => vertical && toolbar == ToolbarLayout::Collapsed,
        LayoutOption::PinSidebar => vertical && compact,
        LayoutOption::CenteredAddress => {
            tabs != TabLayout::Compact && (!vertical || toolbar != ToolbarLayout::Single)
        }
        LayoutOption::PageMargins => !frameless(flags),
        LayoutOption::PinTop => vertical && compact && toolbar != ToolbarLayout::Single,
        LayoutOption::MinimalAddress
        | LayoutOption::RoundedFrame
        | LayoutOption::CompactMode
        | LayoutOption::MiddleClickSleep
        | LayoutOption::QuickWindowForExternalLinks
        | LayoutOption::QuickWindowGlobalShortcut
        | LayoutOption::GlanceShiftClick
        | LayoutOption::GlanceCrossSite
        | LayoutOption::WorkspaceSwipe => true,
    }
}
