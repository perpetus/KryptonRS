//! Views the browser opens on its own, filled with sample data.
//!
//! `--open <view>` shows one as the preview starts, so it can be checked
//! without the page or site that would bring it up.

use std::rc::Rc;

use gpui::{Context, Window};
use kr_core::{
    core::{
        geometry::Rect,
        ids::{SpaceId, TabId, TaskId},
        result::{Error, ErrorCode, Result as CoreResult},
    },
    model::{
        boost::BoostDraft,
        browser_tools::{
            BrowserTask, PermissionKind, PermissionPrompt, PermissionRequest, TaskCategory,
        },
        multi_page::glance::{GlanceIdentity, GlancePhase, GlanceState},
        onboarding::OnboardingStep,
        window::QuickWindowInfo,
    },
    state::store::{Changes, Store},
};
use kr_shell::ShellSession;

use crate::{fake_assistant::AssistantSample, fake_browser::FakeBrowser};

/// One view `--open` can show.
#[derive(Clone, Copy, Debug)]
pub(crate) enum SampleView {
    Permission,
    Tasks,
    ThemeEditor,
    BoostEditor,
    SplitChooser,
    Glance,
    Notice,
    TabIcon,
    QuickWindow,
    Setup(OnboardingStep),
    Assistant(AssistantSample),
}

impl SampleView {
    pub(crate) fn named(name: &str) -> Option<Self> {
        Some(match name {
            "permission" => Self::Permission,
            "tasks" => Self::Tasks,
            "theme" => Self::ThemeEditor,
            "boost" => Self::BoostEditor,
            "split" => Self::SplitChooser,
            "glance" => Self::Glance,
            "notice" => Self::Notice,
            "icon" => Self::TabIcon,
            "quick" => Self::QuickWindow,
            "setup" => Self::Setup(OnboardingStep::Ignition),
            "setup-shape" => Self::Setup(OnboardingStep::Shape),
            "setup-color" => Self::Setup(OnboardingStep::Color),
            "setup-sync" => Self::Setup(OnboardingStep::Sync),
            "setup-search" => Self::Setup(OnboardingStep::Search),
            "setup-privacy" => Self::Setup(OnboardingStep::Privacy),
            "setup-default" => Self::Setup(OnboardingStep::DefaultBrowser),
            "setup-ready" => Self::Setup(OnboardingStep::Ready),
            _ => return AssistantSample::named(name).map(Self::Assistant),
        })
    }

    /// Opens this view once the window has a layout to place it in.
    pub(crate) fn open_when_laid_out(self, browser: Rc<FakeBrowser>, window: &Window) {
        window.on_next_frame(move |window, _| {
            window.on_next_frame(move |_, cx| {
                if let Self::Assistant(sample) = self {
                    sample.open(&browser, cx);
                    return;
                }
                browser.update_session(cx, |session, cx| {
                    if let Err(error) = self.open(session, cx) {
                        log::warn!("preview: {self:?} didn't open: {error}");
                    }
                });
            });
        });
    }

    fn open(self, session: &mut ShellSession, cx: &mut Context<ShellSession>) -> CoreResult {
        let active = active_tab(session, cx);
        match self {
            Self::Permission => session.show_permission_prompt(permission_prompt(), cx),
            Self::Tasks => {
                session.update_store(cx, |store| apply(add_tasks(store)))?;
                session.show_task_manager(cx);
                Ok(())
            }
            Self::ThemeEditor => session.show_theme_editor(SpaceId::from_raw(1), cx),
            Self::BoostEditor => session.show_boost_editor(boost_draft(active), cx),
            Self::SplitChooser => session.show_split_chooser(None, cx),
            Self::Glance => {
                let state = glance_state(active)?;
                session.update_store(cx, |store| apply(store.set_glance(state)))
            }
            Self::Notice => session.show_notification("Link copied".to_owned(), cx),
            Self::TabIcon => {
                if let Some(tab) = active {
                    session.show_tab_icon_editor(tab, "", cx);
                }
                Ok(())
            }
            Self::QuickWindow => {
                session.set_quick_window(quick_window(), cx);
                Ok(())
            }
            Self::Setup(step) => session.show_onboarding(true, step, cx),
            // These begin with the browser, which opens a tab.
            Self::Assistant(_) => Ok(()),
        }
    }
}

fn active_tab(session: &mut ShellSession, cx: &mut Context<ShellSession>) -> Option<TabId> {
    session.update_store(cx, |store| (Changes::EMPTY, store.tabs().active()))
}

fn apply(result: CoreResult<Changes>) -> (Changes, CoreResult) {
    match result {
        Ok(changes) => (changes, Ok(())),
        Err(error) => (Changes::EMPTY, Err(error)),
    }
}

fn permission_prompt() -> PermissionPrompt {
    PermissionPrompt {
        id: 1,
        origin: "https://meet.example.com".to_owned(),
        embedding_origin: String::new(),
        message: "meet.example.com wants to".to_owned(),
        requests: vec![
            PermissionRequest {
                kind: PermissionKind::Camera,
                label: "Use your camera".to_owned(),
            },
            PermissionRequest {
                kind: PermissionKind::Microphone,
                label: "Use your microphone".to_owned(),
            },
        ],
        anchor: Rect {
            x: 420.0,
            y: 12.0,
            width: 32.0,
            height: 32.0,
        },
        allow_once: true,
        allow_always: true,
    }
}

fn add_tasks(store: &mut Store) -> CoreResult<Changes> {
    let mut changes = Changes::EMPTY;
    for (raw, category, title, memory, cpu) in [
        (1, TaskCategory::Browser, "Browser", 312, Some(1.4)),
        (2, TaskCategory::Browser, "GPU process", 238, Some(3.2)),
        (3, TaskCategory::Tab, "Tab: Release notes", 184, Some(0.3)),
        (4, TaskCategory::Tab, "Tab: Issue tracker", 141, None),
        (5, TaskCategory::Extension, "Extension: Blocker", 48, None),
    ] {
        let Some(id) = TaskId::from_raw(raw) else {
            continue;
        };
        changes |= store.upsert_task(BrowserTask {
            id,
            process_id: 4_000 + u32::try_from(raw).unwrap_or_default() * 128,
            category,
            title: title.to_owned(),
            profile: "Default Profile".to_owned(),
            icon: None,
            memory_bytes: memory * 1024 * 1024,
            network_bytes_per_second: raw * 700,
            cpu_percent: cpu,
            can_end: raw > 2,
        })?;
    }
    Ok(changes)
}

fn boost_draft(tab: Option<TabId>) -> BoostDraft {
    BoostDraft {
        id: 1,
        revision: 1,
        tab,
        name: "Calm reading".to_owned(),
        pattern: "example.com".to_owned(),
        ..BoostDraft::default()
    }
}

fn glance_state(active: Option<TabId>) -> CoreResult<GlanceState> {
    let unavailable = || Error::new(ErrorCode::InvalidArgument, "a glance needs two tabs");
    let parent = active.ok_or_else(unavailable)?;
    let child = TabId::from_raw(1)
        .filter(|tab| *tab != parent)
        .or_else(|| TabId::from_raw(2))
        .ok_or_else(unavailable)?;
    let identity = GlanceIdentity {
        parent,
        child,
        generation: 1,
    };
    let mut state =
        GlanceState::from_active_phase(GlancePhase::Open(identity)).map_err(|_| unavailable())?;
    state.prompt_due = true;
    state.prompt_bounds = Rect {
        x: 520.0,
        y: 300.0,
        width: 480.0,
        height: 200.0,
    };
    Ok(state)
}

fn quick_window() -> QuickWindowInfo {
    QuickWindowInfo {
        space: SpaceId::from_raw(1),
        space_short_name: "Work".to_owned(),
        promote_shortcut: "Ctrl+O".to_owned(),
        close_shortcut: "Ctrl+W".to_owned(),
        show_intro: true,
        notices_available: true,
        profile_name: "Default Profile".to_owned(),
        profile_glyph: String::new(),
        address_only: false,
    }
}
