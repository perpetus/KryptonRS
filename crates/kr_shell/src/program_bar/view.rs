//! What the bar shows: the question of a program, and the program itself with
//! what it does now.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, BoxShadow, Context, Div, Entity, FontWeight,
    Role, SharedString, WeakEntity, Window, div, point, px,
};
use kr_core::{
    core::ids::AgentRecordId,
    model::{
        agent::ProviderMark,
        agent_programs::{ProgramAction, ProgramConnection},
        agent_requests::AgentRequest,
    },
    presentation::program_bar::present_program_bar,
    state::agent::AgentState,
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, HoverFill, Icon, IconSurface, IconView,
    color::with_opacity,
    tokens::{chat_panel::CHAT_PANEL, motion::curves, program_bar as tokens, search::OVERLAY},
};

use crate::{
    ShellSession,
    assistant::provider_tile::ProviderTile,
    chat_panel::{RequestShield, render_request},
    chrome::tooltip::{hover_tooltip, tooltip_dismiss},
};

/// What the bar last drew, so that an unrelated change doesn't repaint it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct BarContent {
    request: Option<AgentRequest>,
    requests: usize,
    program: Option<ProgramConnection>,
    others: usize,
}

impl BarContent {
    pub(super) fn read(agent: &AgentState, hidden: &[AgentRecordId]) -> Option<Self> {
        let bar = present_program_bar(agent, hidden)?;
        Some(Self {
            request: bar.request.cloned(),
            requests: bar.requests,
            program: bar.program.cloned(),
            others: bar.others,
        })
    }
}

type PutAway = Rc<dyn Fn(AgentRecordId, &mut App)>;

pub(super) struct BarView {
    session: WeakEntity<ShellSession>,
    content: BarContent,
    shield: RequestShield,
    put_away: PutAway,
    /// Counts how often the bar came up, for its motion.
    arrivals: u64,
}

impl BarView {
    pub(super) fn new(
        session: WeakEntity<ShellSession>,
        content: BarContent,
        put_away: impl Fn(AgentRecordId, &mut App) + 'static,
    ) -> Self {
        Self {
            session,
            content,
            shield: RequestShield::default(),
            put_away: Rc::new(put_away),
            arrivals: 0,
        }
    }

    /// Takes what the bar shows now, and says whether that is new.
    pub(super) fn update(&mut self, content: BarContent, cx: &mut Context<Self>) -> bool {
        let changed = self.content != content;
        if changed {
            self.content = content;
            cx.notify();
        }
        changed
    }

    /// The bar is about to come up. A click that was on its way to the page
    /// must not answer anything.
    pub(super) fn arrived(&mut self) {
        self.arrivals = self.arrivals.wrapping_add(1);
    }

    pub(super) fn left(&mut self) {
        self.shield.follow(None);
    }

    /// The bar itself, without the room around it.
    pub(super) fn card(&self, cx: &App) -> Div {
        let theme = cx.theme();
        let question = self
            .content
            .request
            .as_ref()
            .zip(self.session.upgrade())
            .map(|(request, session)| {
                let ground = div().w_full();
                render_request(
                    ground,
                    request,
                    self.content.requests,
                    &self.shield,
                    &session,
                    cx,
                )
            });
        let between = question.is_some() && self.content.program.is_some();
        let program = self
            .content
            .program
            .as_ref()
            .zip(self.session.upgrade())
            .map(|(program, session)| self.program(program, &session, cx));
        let card = div()
            .relative()
            .overflow_hidden()
            .rounded(theme.resolve_radius(theme.radii.overlay))
            .bg(theme.search.background)
            .border(OVERLAY.border_width)
            .border_color(theme.search.border)
            .font_family(theme.typography.family.clone())
            .text_size(theme.scale_font(theme.typography.size))
            .text_color(theme.search.input)
            .children(question)
            .when(between, |card| {
                card.child(div().w_full().h(px(1.0)).bg(theme.palette.separator))
            })
            .children(program);
        if theme.system.high_contrast || !theme.customization.show_shadows {
            return card;
        }
        card.shadow(vec![BoxShadow {
            color: with_opacity(gpui::black().into(), tokens::SHADOW_OPACITY).into(),
            offset: point(px(0.0), tokens::SHADOW_OFFSET),
            blur_radius: tokens::SHADOW_BLUR,
            spread_radius: px(0.0),
            inset: false,
        }])
    }

    /// The program, what it does, and the buttons that stop it and put the bar
    /// away.
    fn program(
        &self,
        program: &ProgramConnection,
        session: &Entity<ShellSession>,
        cx: &App,
    ) -> AnyElement {
        let theme = cx.theme();
        let name = program.name.as_str();
        let title = match self.content.others {
            0 => t!("assistant-program-uses", name = name),
            others => t!("assistant-programs-use", name = name, count = others),
        };
        let mark = ProviderMark {
            icon: program.icon.clone(),
            name: program.name.clone(),
            order: 0,
        };
        let text = div()
            .id("program-bar-text")
            .role(Role::Status)
            .aria_label(title.clone())
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .when(!program.activity.is_empty(), |text| {
                text.child(
                    div()
                        .truncate()
                        .text_size(theme.scale_font(theme.typography.size_small))
                        .text_color(theme.search.description)
                        .child(SharedString::from(program.activity.clone())),
                )
            });
        let hide = self
            .content
            .request
            .is_none()
            .then(|| self.hide(program.id, cx));
        div()
            .w_full()
            .p(tokens::PADDING)
            .pl(CHAT_PANEL.card_padding)
            .flex()
            .items_center()
            .gap(tokens::GAP)
            .child(ProviderTile::of_mark(&mark).render(tokens::TILE, cx))
            .child(text)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(tokens::BUTTON_GAP)
                    .child(stop(program, session, cx))
                    .children(hide),
            )
            .into_any_element()
    }

    fn hide(&self, program: AgentRecordId, cx: &App) -> AnyElement {
        const ID: &str = "program-bar-hide";
        let theme = cx.theme();
        let radius = theme.resolve_radius(theme.radii.button);
        let label = t!("assistant-program-hide");
        let put_away = Rc::clone(&self.put_away);
        div()
            .id(ID)
            .role(Role::Button)
            .aria_label(label.clone())
            .relative()
            .size(tokens::HIDE_SIZE)
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius)
            .child(
                HoverFill::button(theme.palette.button_hover, radius)
                    .pressed(theme.palette.button_pressed),
            )
            .on_hover(hover_tooltip(&self.session, ID, label))
            .child(
                IconView::new(Icon::Close)
                    .size(tokens::HIDE_ICON)
                    .color(theme.search.description)
                    .surface(IconSurface::Menu),
            )
            .on_click(move |_, _, cx| {
                tooltip_dismiss(cx);
                let put_away = Rc::clone(&put_away);
                cx.defer(move |cx| put_away(program, cx));
                cx.stop_propagation();
            })
            .into_any_element()
    }
}

/// Ends the program's connection for good.
fn stop(program: &ProgramConnection, session: &Entity<ShellSession>, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let radius = theme.resolve_radius(theme.radii.button);
    let session = session.clone();
    let id = program.id;
    div()
        .id("program-bar-stop")
        .role(Role::Button)
        .aria_label(t!(
            "assistant-program-stop-name",
            name = program.name.as_str()
        ))
        .relative()
        .h(tokens::STOP_HEIGHT)
        .px(tokens::STOP_PADDING)
        .flex()
        .items_center()
        .rounded(radius)
        .border_1()
        .border_color(theme.search.border)
        .child(
            HoverFill::button(theme.palette.button_hover, radius)
                .pressed(theme.palette.button_pressed),
        )
        .child(div().relative().child(t!("assistant-program-stop")))
        .on_click(move |_, _, cx| {
            session.update(cx, |session, cx| {
                session.program_action(ProgramAction::Disconnect(id), cx);
            });
            cx.stop_propagation();
        })
        .into_any_element()
}

impl Render for BarView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let request = self.content.request.as_ref().map(|request| request.id);
        self.shield.follow(request);
        let root = div()
            .id("program-bar")
            // The page keeps the keyboard.
            .capture_any_mouse_down(|_, window, _| window.prevent_default())
            .relative()
            .size_full()
            .p(tokens::SHADOW_ROOM)
            .child(self.card(cx).size_full());
        let theme = cx.theme();
        if !theme.animations_enabled(cx) {
            return root.into_any_element();
        }
        root.with_animation(
            ("program-bar-rise", self.arrivals),
            Animation::new(theme.duration(tokens::RISE_MS))
                .with_easing(|t| curves::ONBOARDING_EASE_OUT.evaluate(t)),
            |bar, t| bar.opacity(t).top(tokens::RISE * (1.0 - t)),
        )
        .into_any_element()
    }
}
