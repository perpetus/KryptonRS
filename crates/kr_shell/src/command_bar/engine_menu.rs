//! The menu of search engines under the address field's leading icon. It shows
//! icons only; their names are in tooltips and for assistive technology.

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Pixels, Role, SharedString, Size, div, size};
use kr_core::core::ids::SearchEngineId;
use kr_ui::{ActiveTheme as _, tokens::engine_menu::ENGINE_MENU};

use super::{
    bar_menu::{BarChoice, BarMenuView, MenuBody},
    engine_icon::EngineIcon,
};
use crate::ShellSession;

struct Choice {
    id: SearchEngineId,
    name: SharedString,
    icon: EngineIcon,
}

pub(super) struct EngineMenu {
    choices: Vec<Choice>,
    current: SearchEngineId,
}

impl EngineMenu {
    /// Nothing while the browser doesn't let the user change the engine.
    pub(super) fn new(session: &ShellSession) -> Option<Self> {
        let engines = session.store().address_engines()?;
        if !engines.can_change {
            return None;
        }
        Some(Self {
            choices: engines
                .choices()
                .map(|engine| Choice {
                    id: engine.id,
                    name: SharedString::from(engine.name.clone()),
                    icon: EngineIcon::of(engine, session),
                })
                .collect(),
            current: engines.current.id,
        })
    }

    fn render_choice(
        &self,
        index: usize,
        choice: &Choice,
        lit: bool,
        cx: &Context<BarMenuView>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let highlight = theme.menu_highlight();
        let current = choice.id == self.current;
        let outline = if current {
            Some(theme.accent)
        } else {
            highlight.outline.filter(|_| lit)
        };
        div()
            .id(("search-engine", index))
            .role(Role::MenuItemRadio)
            .aria_label(choice.name.clone())
            .aria_toggled(if current {
                gpui::Toggled::True
            } else {
                gpui::Toggled::False
            })
            .flex_none()
            .size(ENGINE_MENU.cell_size)
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme.corner(|corners| corners.menu_item, theme.sizes.app_menu.row_radius))
            .border(ENGINE_MENU.mark_width)
            .border_color(outline.unwrap_or_else(|| gpui::transparent_black().into()))
            .when(lit, |cell| cell.bg(highlight.hover))
            .active(move |cell| cell.bg(highlight.pressed))
            .on_hover(cx.listener(move |menu, hovered, window, cx| {
                menu.hover(index, *hovered, window, cx);
            }))
            .on_click(cx.listener(move |menu, _, window, cx| {
                menu.choose(index, window, cx);
            }))
            .child(choice.icon.clone().render(ENGINE_MENU.icon_size, cx))
    }
}

/// The cell that `key` moves to from `from`. Cells run down each column.
fn step(from: usize, key: &str, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let rows = ENGINE_MENU.rows;
    Some(match key {
        "down" if from < last => from + 1,
        "up" => from.checked_sub(1).unwrap_or(last),
        "right" if from + rows <= last => from + rows,
        // The last column can be shorter than the one before it.
        "right" if from / rows < last / rows => last,
        "left" => from.checked_sub(rows).unwrap_or(from),
        "right" => from,
        "down" | "home" => 0,
        "end" => last,
        _ => return None,
    })
}

impl MenuBody for EngineMenu {
    fn label(&self) -> SharedString {
        kr_i18n::t!("address-search-engine")
    }

    fn extent(&self, _: &App) -> Size<Pixels> {
        let count = self.choices.len();
        let rows = count.clamp(1, ENGINE_MENU.rows);
        let columns = count.div_ceil(ENGINE_MENU.rows).max(1);
        let length = |cells: usize| {
            #[expect(
                clippy::cast_precision_loss,
                reason = "a browser lists far fewer engines than an f32 counts"
            )]
            let cells = cells as f32;
            (ENGINE_MENU.cell_size + ENGINE_MENU.cell_gap) * cells - ENGINE_MENU.cell_gap
        };
        size(length(columns), length(rows))
    }

    fn count(&self) -> usize {
        self.choices.len()
    }

    fn current(&self) -> Option<usize> {
        self.choices
            .iter()
            .position(|choice| choice.id == self.current)
    }

    fn step(&self, from: usize, key: &str) -> Option<usize> {
        step(from, key, self.choices.len())
    }

    fn choice(&self, index: usize) -> Option<BarChoice> {
        let choice = self.choices.get(index)?;
        Some(BarChoice::Engine(choice.id))
    }

    fn tooltip(&self, index: usize) -> Option<SharedString> {
        Some(self.choices.get(index)?.name.clone())
    }

    fn render(&self, cursor: Option<usize>, cx: &Context<BarMenuView>) -> AnyElement {
        let columns = self
            .choices
            .chunks(ENGINE_MENU.rows)
            .enumerate()
            .map(|(column, choices)| {
                let first = column * ENGINE_MENU.rows;
                let cells = choices.iter().enumerate().map(|(row, choice)| {
                    let index = first + row;
                    self.render_choice(index, choice, cursor == Some(index), cx)
                });
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(ENGINE_MENU.cell_gap)
                    .children(cells)
            });
        div()
            .size_full()
            .flex()
            .gap(ENGINE_MENU.cell_gap)
            .children(columns)
            .into_any_element()
    }
}
