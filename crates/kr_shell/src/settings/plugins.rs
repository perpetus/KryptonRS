//! Settings rows and the sealed draft consent card.

use gpui::{AnyElement, App, ElementId, Entity, SharedString, div, prelude::*};
use kr_core::plugin::manifest::{Manifest, Permission, Problem};
use kr_i18n::t;
use kr_ui::{ActiveTheme as _, SettingsCard, SettingsRow, ToggleSwitch};

use super::{
    browser_rows::{RowButton, focusable_button},
    style::SettingsStyle,
};
use crate::{
    ShellSession,
    plugins::{DraftDecision, catalog::Source, profile::Profile},
};

pub(super) fn render(session: &ShellSession, style: SettingsStyle, cx: &App) -> Vec<AnyElement> {
    let Some(entity) = session.plugin_profile() else {
        return vec![div().child(t!("plugins-unavailable")).into_any_element()];
    };
    let profile = entity.read(cx);
    let mut sections = Vec::new();
    if profile.recovering {
        sections.push(div().child(t!("plugins-paused")).into_any_element());
    }
    if profile.failed {
        sections.push(div().child(t!("plugins-io-error")).into_any_element());
    }
    if let Some(review) = &profile.review {
        let manifest = &review.plugin.manifest;
        let banner = if review.trial {
            t!("plugins-keep-question")
        } else {
            t!("plugins-review", name = manifest.name.as_str())
        };
        let mut review_rows = vec![row(banner, &manifest.description, style).into_any_element()];
        if let Some(previous) = &review.previous {
            review_rows.push(
                row(
                    t!("plugins-update"),
                    t!(
                        "plugins-versions",
                        old = previous.manifest.version.as_str(),
                        new = manifest.version.as_str()
                    ),
                    style,
                )
                .into_any_element(),
            );
            review_rows.extend(update_summary(&previous.manifest, manifest));
            let previous_slots = previous
                .manifest
                .slots
                .iter()
                .map(|slot| slot.slot)
                .collect::<Vec<_>>();
            let requested_slots = manifest
                .slots
                .iter()
                .map(|slot| slot.slot)
                .collect::<Vec<_>>();
            review_rows.extend(
                previous_slots
                    .iter()
                    .filter(|slot| !requested_slots.contains(slot))
                    .map(|slot| {
                        div()
                            .child(t!("plugins-removed-slot", slot = slot.spec().name))
                            .into_any_element()
                    }),
            );
        }
        review_rows.push(details(manifest, cx));
        if review.trial {
            review_rows.push(div().child(t!("plugins-trial-help")).into_any_element());
        }
        let primary = if review.trial {
            t!("plugins-keep")
        } else {
            t!("plugins-try")
        };
        let secondary = if review.trial {
            t!("plugins-undo")
        } else {
            t!("plugins-decline")
        };
        let trial = review.trial;
        let actions = div()
            .flex()
            .gap(cx.theme().spacing.field_padding)
            .child(button(
                "plugins-review-secondary",
                secondary,
                !review.saving,
                style,
                entity,
                move |profile, cx| {
                    profile.discard_review(
                        if trial {
                            DraftDecision::Reverted
                        } else {
                            DraftDecision::Declined
                        },
                        cx,
                    );
                },
                cx,
            ))
            .child(button(
                "plugins-review-primary",
                primary,
                !review.saving,
                style,
                entity,
                move |profile, cx| {
                    if trial {
                        profile.keep_review(cx);
                    } else {
                        profile.try_review(cx);
                    }
                },
                cx,
            ));
        review_rows.push(actions.into_any_element());
        sections.push(
            SettingsCard::new(style.surface, style.border)
                .rows(review_rows)
                .into_any_element(),
        );
    }
    let editable = !profile.loading && profile.review.is_none();
    let owner = entity.downgrade();
    let switch = ToggleSwitch::new("plugins-use", t!("plugins-use"), profile.prefs.enabled)
        .tab_stop()
        .enabled(editable)
        .on_toggle(move |enabled, _, cx| {
            drop(owner.update(cx, |profile, cx| profile.set_enabled(enabled, cx)));
        });
    sections.push(
        SettingsCard::new(style.surface, style.border)
            .row(row(t!("plugins-use"), t!("plugins-use-help"), style).control(switch))
            .into_any_element(),
    );
    for plugin in profile.catalog.plugins.values() {
        let manifest = &plugin.manifest;
        let name = SharedString::from(manifest.name.clone());
        let id = manifest.id.clone();
        let owner = entity.downgrade();
        let enabled = profile.prefs.allows(plugin);
        let granted = profile.prefs.grants.contains_key(&id);
        let needs_review = !granted && !manifest.permissions.is_empty();
        let toggle_id = id.clone();
        let control = ToggleSwitch::new(
            ElementId::from(format!("{id}-toggle")),
            name.clone(),
            enabled,
        )
        .tab_stop()
        .enabled(editable && profile.prefs.enabled && manifest.entry.is_none() && !needs_review)
        .on_toggle(move |enabled, _, cx| {
            drop(owner.update(cx, |profile, cx| {
                profile.set_plugin(&toggle_id, enabled, cx);
            }));
        });
        let origin = match plugin.source {
            Source::Folder => t!("plugins-from-computer"),
            Source::Ai => t!("plugins-made-with-ai"),
        };
        let mut rows = vec![
            row(name, &manifest.description, style)
                .extra_description(origin)
                .control(control)
                .into_any_element(),
        ];
        if manifest.entry.is_some() {
            rows.push(div().child(t!("plugins-needs-newer")).into_any_element());
        }
        rows.push(details(manifest, cx));
        if needs_review && manifest.entry.is_none() {
            rows.push(button(
                format!("{id}-allow"),
                t!("plugins-enable"),
                editable && profile.prefs.enabled,
                style,
                entity,
                move |profile, cx| profile.set_plugin(&id, true, cx),
                cx,
            ));
        }
        sections.push(
            SettingsCard::new(style.surface, style.border)
                .rows(rows)
                .into_any_element(),
        );
    }
    for fault in &profile.catalog.faults {
        sections.push(
            SettingsCard::new(style.surface, style.border)
                .row(row(&fault.name, t!("plugins-invalid"), style))
                .rows(fault.problems.iter().map(problem_line))
                .into_any_element(),
        );
    }
    let host = std::rc::Rc::clone(session.host());
    let folder = profile.folder.clone();
    let open = focusable_button(
        RowButton {
            id: "plugins-open-folder".into(),
            name: t!("plugins-open-folder"),
            label: t!("plugins-open-folder"),
            enabled: !profile.loading,
        },
        style,
        move |_, cx| host.open_plugin_folder(&folder, cx),
        cx,
    );
    let reload = button(
        "plugins-reload",
        t!("plugins-reload"),
        editable,
        style,
        entity,
        Profile::reload,
        cx,
    );
    sections.push(
        SettingsCard::new(style.surface, style.border)
            .row(row(t!("plugins-folder"), t!("plugins-folder-help"), style).control(open))
            .row(row(t!("plugins-reload"), t!("plugins-reload-help"), style).control(reload))
            .into_any_element(),
    );
    sections
}

fn row(
    label: impl Into<SharedString>,
    help: impl Into<SharedString>,
    style: SettingsStyle,
) -> SettingsRow {
    SettingsRow::new(label, style.foreground, style.secondary).description(help)
}

fn problem_line(problem: &Problem) -> AnyElement {
    div()
        .child(t!(
            "plugins-problem-line",
            path = problem.path.as_str(),
            message = problem.message,
            expected = problem.expected.as_str()
        ))
        .into_any_element()
}

fn details(manifest: &Manifest, cx: &App) -> AnyElement {
    let theme = cx.theme();
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing.tab_gap)
        .p(theme.spacing.field_padding)
        .text_color(theme.settings.secondary)
        .child(t!("plugins-permissions"))
        .children(manifest.permissions.iter().copied().map(permission_text))
        .children(
            manifest
                .command_names()
                .into_iter()
                .map(|command| t!("plugins-action-detail", command = command)),
        )
        .children(
            manifest
                .slots
                .iter()
                .map(|slot| t!("plugins-slot-detail", slot = slot.slot.spec().name)),
        )
        .into_any_element()
}

fn update_summary(previous: &Manifest, current: &Manifest) -> impl Iterator<Item = AnyElement> {
    [
        (previous.slots != current.slots, "plugins-changes-controls"),
        (previous.rules != current.rules, "plugins-changes-rules"),
        (
            previous.shortcuts != current.shortcuts || previous.commands != current.commands,
            "plugins-changes-shortcuts",
        ),
        (previous.look != current.look, "plugins-changes-look"),
        (
            previous.permissions != current.permissions
                || previous.command_names() != current.command_names(),
            "plugins-changes-permissions",
        ),
    ]
    .into_iter()
    .filter(|(changed, _)| *changed)
    .map(|(_, key)| div().child(kr_i18n::text(key)).into_any_element())
}

fn permission_text(permission: Permission) -> SharedString {
    match permission {
        Permission::Slots => t!("plugins-permission-slots"),
        Permission::Override => t!("plugins-permission-override"),
        Permission::ReadTabs => t!("plugins-permission-read-tabs"),
        Permission::RunCommands => t!("plugins-permission-commands"),
        Permission::Observe => t!("plugins-permission-observe"),
        Permission::Hook(command) => t!("plugins-permission-hook", command = command),
        Permission::Look => t!("plugins-permission-look"),
    }
}

fn button(
    id: impl Into<SharedString>,
    label: SharedString,
    enabled: bool,
    style: SettingsStyle,
    profile: &Entity<Profile>,
    invoke: impl Fn(&mut Profile, &mut Context<Profile>) + 'static,
    cx: &App,
) -> AnyElement {
    let owner = profile.downgrade();
    focusable_button(
        RowButton {
            id: id.into(),
            name: label.clone(),
            label,
            enabled,
        },
        style,
        move |_, cx| drop(owner.update(cx, |profile, cx| invoke(profile, cx))),
        cx,
    )
}

pub(super) fn look_rows(
    session: &Entity<ShellSession>,
    style: SettingsStyle,
    cx: &App,
) -> Vec<AnyElement> {
    let Some(entity) = session.read(cx).plugin_profile() else {
        return Vec::new();
    };
    let profile = entity.read(cx);
    profile
        .catalog
        .plugins
        .values()
        .filter(|plugin| !profile.recovering && profile.prefs.allows(plugin))
        .filter_map(|plugin| {
            let look = plugin.manifest.look.as_ref()?;
            let name = SharedString::from(look.name.clone());
            let id = plugin.manifest.id.clone();
            let selected = profile.prefs.selected_look.as_deref() == Some(&id);
            let label = if selected {
                t!("plugins-look-selected")
            } else {
                t!("plugins-use-look")
            };
            let control = button(
                format!("{id}-look"),
                label,
                !selected,
                style,
                entity,
                move |profile, cx| profile.set_selected_look(Some(&id), cx),
                cx,
            );
            Some(
                row(
                    name,
                    t!("plugins-look-help", plugin = plugin.manifest.name.as_str()),
                    style,
                )
                .control(control)
                .into_any_element(),
            )
        })
        .collect()
}
