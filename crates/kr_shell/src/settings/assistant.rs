//! The AI page: its switch, what answers, how answers look, which programs may
//! use the browser, and the saved chats.

use std::{collections::HashSet, rc::Rc};

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, SharedString, Window, div};
use kr_core::{
    core::ids::PrivacyFeatureId,
    model::{
        agent::{
            AgentCommand, AgentOption, AgentProvider, AgentProviderFlag, AgentSetup,
            CHAT_LIFETIMES, VisualAnswers,
        },
        agent_permissions::PermissionLevel,
        ui_text::assistant::AssistantText,
    },
    state::{agent::AgentState, privacy_features::PrivacyFeaturesState},
};
use kr_i18n::t;
use kr_ui::{
    ComboBox, ComboBoxItem, SettingsCard, SettingsRow, SettingsSectionView, ToggleSwitch,
    focus_stop::request_focus,
    tokens::{model_picker::PROVIDER_ROW_TILE, settings::SETTINGS},
};

use super::{
    SettingsView,
    browser_rows::{RowButton, error_banner, focusable_button},
    general::DropdownToggleHandler,
    privacy::{PrivacyCallbacks, render_feature_card},
    style::SettingsStyle,
};
use crate::assistant::{
    permission_text::{level_help, level_name},
    provider_tile::ProviderTile,
    setup_text::{provider_note, runs_open, setup_text},
};

const DELETE_ID: &str = "assistant-delete-chats";
const CANCEL_ID: &str = "assistant-delete-cancel";

pub(super) type CommandHandler = Rc<dyn Fn(AgentCommand, &mut Window, &mut App)>;
/// Opens the question about deleting every chat, or takes it back.
type QuestionHandler = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// What the page needs besides the browser's records.
pub(super) struct AssistantPage<'a> {
    pub agent: &'a AgentState,
    pub features: &'a PrivacyFeaturesState,
    pub expanded: &'a HashSet<PrivacyFeatureId>,
    pub privacy: &'a PrivacyCallbacks,
    pub open_dropdown: Option<&'a SharedString>,
    pub on_toggle_dropdown: &'a DropdownToggleHandler,
    pub callbacks: AssistantCallbacks,
    pub style: SettingsStyle,
}

pub(super) struct AssistantCallbacks {
    on_command: CommandHandler,
    on_question: QuestionHandler,
    /// The user is asked whether every chat should go.
    deleting: bool,
}

impl SettingsView {
    pub(super) fn assistant_callbacks(&self, cx: &Context<Self>) -> AssistantCallbacks {
        let session = self.session.clone();
        let view = cx.weak_entity();
        AssistantCallbacks {
            on_command: Rc::new(move |command, _, cx| {
                drop(session.update(cx, |session, cx| session.assistant_command(command, cx)));
            }),
            on_question: Rc::new(move |open, window, cx| {
                drop(view.update(cx, |view, cx| view.ask_about_chats(open, window, cx)));
            }),
            deleting: self.deleting_chats,
        }
    }

    /// Returns whether the question changed.
    pub(super) fn ask_about_chats(
        &mut self,
        open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if std::mem::replace(&mut self.deleting_chats, open) == open {
            return false;
        }
        if window.last_input_was_keyboard() {
            // The safe answer is the default one.
            request_focus(if open { CANCEL_ID } else { DELETE_ID }, window, cx);
        }
        cx.notify();
        true
    }
}

pub(super) fn render_assistant(page: &AssistantPage<'_>, cx: &App) -> Vec<AnyElement> {
    let mut sections = Vec::new();
    if page.features.failed {
        sections.push(error_banner(page.style, cx));
    }
    sections.extend(page.switch(cx));
    if page.agent.enabled() {
        sections.extend(page.providers(cx));
        sections.extend(page.permissions());
        sections.push(page.answers());
        sections.push(page.programs(cx));
        sections.push(page.chats(cx));
    }
    sections
}

impl AssistantPage<'_> {
    /// The browser lists it with its other optional features, and says what it
    /// shares.
    fn switch(&self, cx: &App) -> Option<AnyElement> {
        let feature = self.features.find(self.agent.switch?)?;
        Some(render_feature_card(
            feature,
            self.features.editable(feature.id),
            self.expanded.contains(&feature.id),
            self.style,
            self.privacy,
            cx,
        ))
    }

    pub(super) fn row(&self, label: SharedString) -> SettingsRow {
        SettingsRow::new(label, self.style.foreground, self.style.secondary)
    }

    fn text_row(&self, label: AssistantText, help: AssistantText) -> SettingsRow {
        self.row(kr_i18n::text(label.fluent_id()))
            .description(kr_i18n::text(help.fluent_id()))
    }

    pub(super) fn section(&self, heading: SharedString, rows: Vec<AnyElement>) -> AnyElement {
        SettingsSectionView::new(heading, self.style.foreground)
            .child(SettingsCard::new(self.style.surface, self.style.border).rows(rows))
            .into_any_element()
    }

    pub(super) const fn on_command(&self) -> &CommandHandler {
        &self.callbacks.on_command
    }

    /// A button that asks the browser for one thing.
    pub(super) fn command_button(
        &self,
        id: SharedString,
        [name, label]: [SharedString; 2],
        command: AgentCommand,
        cx: &App,
    ) -> AnyElement {
        let on_command = Rc::clone(&self.callbacks.on_command);
        focusable_button(
            RowButton {
                id,
                name,
                label,
                enabled: true,
            },
            self.style,
            move |window, cx| on_command(command.clone(), window, cx),
            cx,
        )
    }

    pub(super) fn toggle_row(
        &self,
        [label, help]: [AssistantText; 2],
        option: AgentOption,
        command: fn(bool) -> AgentCommand,
    ) -> AnyElement {
        let on_command = Rc::clone(&self.callbacks.on_command);
        let toggle = ToggleSwitch::new(
            label.fluent_id(),
            kr_i18n::text(label.fluent_id()),
            self.agent.options.has(option),
        )
        .fill_on(self.style.accent)
        .thumb_on(self.style.accent_ink)
        .border_off(self.style.secondary)
        .thumb_off(self.style.secondary)
        .tab_stop()
        .on_toggle(move |on, window, cx| on_command(command(on), window, cx));
        self.text_row(label, help)
            .control(toggle)
            .into_any_element()
    }

    /// A row that chooses one of `choices`.
    fn choice_row<T: Copy + PartialEq + 'static>(
        &self,
        label: AssistantText,
        help: SharedString,
        choices: Vec<(T, SharedString)>,
        current: T,
        command: fn(T) -> AgentCommand,
    ) -> AnyElement {
        let id = SharedString::new_static(label.fluent_id());
        let (values, items): (Vec<T>, Vec<ComboBoxItem>) = choices
            .into_iter()
            .map(|(value, text)| (value, ComboBoxItem::option(text)))
            .unzip();
        let on_toggle = Rc::clone(self.on_toggle_dropdown);
        let on_command = Rc::clone(&self.callbacks.on_command);
        let toggled = id.clone();
        let choice = ComboBox::new(id.clone(), kr_i18n::text(label.fluent_id()), items)
            .selected(values.iter().position(|value| *value == current))
            .open(self.open_dropdown == Some(&id))
            .surface_color(self.style.surface)
            .border_color(self.style.border)
            .text_color(self.style.foreground)
            .secondary_color(self.style.secondary)
            .on_toggle_open(move |next, window, cx| {
                on_toggle(next.then(|| toggled.clone()), window, cx);
            })
            .on_select(move |index, window, cx| {
                if let Some(value) = values.get(index) {
                    on_command(command(*value), window, cx);
                }
            });
        self.row(kr_i18n::text(label.fluent_id()))
            .description(help)
            .control(choice)
            .into_any_element()
    }

    /// What can answer, in the browser's order.
    fn providers(&self, cx: &App) -> Option<AnyElement> {
        let problem = (!self.agent.error.is_empty()).then(|| {
            let label = t!("assistant-provider-retry");
            let retry = self.command_button(
                "assistant-providers-retry".into(),
                [t!("assistant-providers-retry"), label],
                AgentCommand::RefreshProviders,
                cx,
            );
            self.row(t!("assistant-problem"))
                .description(self.agent.error.clone())
                .control(retry)
                .into_any_element()
        });
        let providers = self.agent.providers().iter();
        let rows = problem
            .into_iter()
            .chain(providers.map(|provider| self.provider(provider, cx)))
            .collect::<Vec<_>>();
        (!rows.is_empty())
            .then(|| self.section(kr_i18n::text(AssistantText::Providers.fluent_id()), rows))
    }

    fn provider(&self, provider: &AgentProvider, cx: &App) -> AnyElement {
        let id = provider.id;
        let name = provider.name.as_str();
        let installed = provider.flags.has(AgentProviderFlag::Installed);
        let (label, spoken, command) = if provider.setup.running() {
            (
                t!("assistant-setup-cancel"),
                t!("assistant-setup-stop", name = name),
                AgentCommand::CancelConnect(id),
            )
        } else if provider.connected() {
            (
                t!("assistant-provider-disconnect"),
                t!("assistant-provider-disconnect-name", name = name),
                AgentCommand::Disconnect(id),
            )
        } else if matches!(provider.setup, AgentSetup::Failed(_)) {
            (
                t!("assistant-provider-retry"),
                t!("assistant-connect-sign-in", name = name),
                AgentCommand::Connect(id),
            )
        } else if installed {
            (
                t!("assistant-provider-use"),
                t!("assistant-connect-installed", name = name),
                AgentCommand::Connect(id),
            )
        } else {
            (
                t!("assistant-provider-sign-in"),
                t!("assistant-connect-sign-in", name = name),
                AgentCommand::Connect(id),
            )
        };
        let note = match setup_text(provider) {
            Some(text) => text,
            None if provider.connected() && runs_open(provider) => {
                t!("assistant-provider-connected-open")
            }
            None if provider.connected() => t!("assistant-provider-connected"),
            None => provider_note(provider),
        };
        let button = self.command_button(
            format!("assistant-provider-{}", id.get()).into(),
            [spoken, label],
            command,
            cx,
        );
        self.row(provider.name.clone().into())
            .leading(ProviderTile::of(provider).render(PROVIDER_ROW_TILE, cx))
            .when(!note.is_empty(), |row| row.description(note))
            .control(button)
            .into_any_element()
    }

    /// What every chat may do by itself. The row says what the chosen level
    /// means.
    fn permissions(&self) -> Option<AnyElement> {
        let level = self.agent.permission?;
        let levels = PermissionLevel::ALL.map(|level| (level, level_name(level)));
        let row = self.choice_row(
            AssistantText::Permissions,
            level_help(level),
            levels.into(),
            level,
            AgentCommand::SetPermissionLevel,
        );
        Some(self.section(t!("assistant-permissions-section"), vec![row]))
    }

    fn answers(&self) -> AnyElement {
        use AssistantText as Text;
        let visuals = vec![
            (VisualAnswers::Automatic, t!("assistant-visuals-automatic")),
            (VisualAnswers::OnRequest, t!("assistant-visuals-on-request")),
            (VisualAnswers::Off, t!("assistant-visuals-off")),
        ];
        self.section(
            t!("assistant-answers"),
            vec![
                self.choice_row(
                    Text::VisualAnswers,
                    kr_i18n::text(Text::VisualAnswersHelp.fluent_id()),
                    visuals,
                    self.agent.visual_answers,
                    AgentCommand::SetVisualAnswers,
                ),
                self.toggle_row(
                    [Text::SuggestPrompts, Text::SuggestPromptsHelp],
                    AgentOption::SuggestsPrompts,
                    AgentCommand::SetPromptSuggestions,
                ),
            ],
        )
    }

    fn chats(&self, cx: &App) -> AnyElement {
        use AssistantText as Text;
        let mut rows = vec![self.toggle_row(
            [Text::KeepChats, Text::KeepChatsHelp],
            AgentOption::History,
            AgentCommand::SetHistory,
        )];
        if self.agent.options.has(AgentOption::History) {
            let lifetimes = CHAT_LIFETIMES
                .into_iter()
                .map(|days| {
                    let text = if days == 0 {
                        t!("assistant-delete-never")
                    } else {
                        t!("assistant-delete-days", days = days)
                    };
                    (days, text)
                })
                .collect();
            rows.push(self.choice_row(
                Text::DeleteAfter,
                kr_i18n::text(Text::DeleteAfterHelp.fluent_id()),
                lifetimes,
                self.agent.delete_after,
                AgentCommand::SetDeleteAfter,
            ));
        }
        if !self.agent.chats().is_empty() {
            rows.push(self.delete_chats(cx));
        }
        self.section(t!("assistant-chats"), rows)
    }

    fn delete_chats(&self, cx: &App) -> AnyElement {
        let ask = |open: bool| {
            let on_question = Rc::clone(&self.callbacks.on_question);
            move |window: &mut Window, cx: &mut App| on_question(open, window, cx)
        };
        let button = |id: &'static str, label: SharedString| RowButton {
            id: id.into(),
            name: label.clone(),
            label,
            enabled: true,
        };
        if !self.callbacks.deleting {
            let delete = button(DELETE_ID, t!("assistant-delete"));
            return self
                .text_row(AssistantText::DeleteChats, AssistantText::DeleteChatsHelp)
                .control(focusable_button(delete, self.style, ask(true), cx))
                .into_any_element();
        }
        let close = ask(false);
        let on_command = Rc::clone(&self.callbacks.on_command);
        let cancel = focusable_button(
            button(CANCEL_ID, t!("assistant-setup-cancel")),
            self.style,
            ask(false),
            cx,
        );
        let confirm = focusable_button(
            button("assistant-delete-confirm", t!("assistant-delete")),
            self.style,
            move |window, cx| {
                close(window, cx);
                on_command(AgentCommand::DeleteChats, window, cx);
            },
            cx,
        );
        let answers = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(SETTINGS.row_gap)
            .child(cancel)
            .child(confirm);
        self.row(t!("assistant-delete-question"))
            .description(t!("assistant-delete-warning"))
            .control(answers)
            .into_any_element()
    }
}
