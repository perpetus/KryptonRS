//! Strict v1 manifest validation over a neutral, ordered value tree.

mod fields;
mod rules;
mod tree;

use std::collections::BTreeSet;

use super::{
    actions::{Rule, When},
    slots::{SLOTS, SlotId, SlotMode},
    view::{NodeKind, Text, UiNode},
};
use fields::{Fields, at};
use rules::{parse_commands, parse_rule, parse_shortcut};
use tree::parse_node;

pub const MAX_BYTES: usize = 64 * 1024;
pub const MAX_DEPTH: usize = 24;
pub const MAX_ASSET_BYTES: usize = 128 * 1024;
pub const MAX_NODES: usize = 96;
pub const MAX_ITEMS: usize = 16;

/// Neutral data from the host's JSON reader. Object order and duplicate keys are preserved.
#[derive(Debug, PartialEq, Eq)]
pub enum Value {
    Object(Vec<(String, Self)>),
    List(Vec<Self>),
    String(String),
    Integer(i64),
    Bool(bool),
    Null,
    Number,
}

/// A diagnostic that can be presented or returned through a host contract.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub path: String,
    pub message: &'static str,
    pub expected: String,
}

impl Problem {
    pub fn push(
        problems: &mut Vec<Self>,
        path: &str,
        message: &'static str,
        expected: impl Into<String>,
    ) {
        problems.push(Self {
            path: path.into(),
            message,
            expected: expected.into(),
        });
    }
}

/// Capabilities must be listed explicitly before installation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Permission {
    Slots,
    Override,
    ReadTabs,
    RunCommands,
    Observe,
    Hook(&'static str),
    Look,
}

/// Capabilities without arguments.
pub const PERMISSIONS: &[(&str, Permission)] = &[
    ("ui.slots", Permission::Slots),
    ("ui.override", Permission::Override),
    ("tabs.read", Permission::ReadTabs),
    ("commands.run", Permission::RunCommands),
    ("events.observe", Permission::Observe),
    ("appearance.look", Permission::Look),
];

/// A single view inserted at a named mount.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contribution {
    pub slot: SlotId,
    pub mode: SlotMode,
    pub priority: i16,
    pub view: UiNode,
}

/// A user-selectable look preset for Theme Studio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LookPreset {
    pub name: String,
    pub style: LookStyle,
}

/// A keyboard chord mapped to a manifest command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub key: String,
    pub command: String,
}

/// Reversible overrides layered over the browser's saved appearance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LookStyle {
    pub base: crate::model::look::InterfaceLook,
    pub scheme: Option<crate::model::appearance::ColorScheme>,
    pub accent: Option<crate::core::color::Color>,
}

/// Validated local or in-memory plugin description.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub entry: Option<String>,
    pub api_version: Option<u32>,
    pub permissions: BTreeSet<Permission>,
    pub slots: Vec<Contribution>,
    pub rules: Vec<Rule>,
    pub commands: Vec<(String, Vec<super::actions::Action>)>,
    pub shortcuts: Vec<Shortcut>,
    pub look: Option<LookPreset>,
}

impl Manifest {
    /// Commands declared in any executable contribution, including rules.
    pub fn command_names(&self) -> BTreeSet<&'static str> {
        use super::actions::{Action, RuleEffect};
        let mut names = BTreeSet::new();
        for (_, actions) in &self.commands {
            names.extend(actions.iter().copied().map(Action::name));
        }
        for rule in &self.rules {
            match &rule.effect {
                RuleEffect::Run(actions) => names.extend(actions.iter().copied().map(Action::name)),
                RuleEffect::Change(action) => {
                    names.insert(action.name());
                }
                RuleEffect::Cancel => {}
            }
        }
        for slot in &self.slots {
            slot.view.visit(&mut |node| {
                if let NodeKind::Button { run, .. } | NodeKind::Toggle { run, .. } = &node.kind {
                    names.extend(run.iter().copied().map(Action::name));
                }
            });
        }
        names
    }
}

/// Validates every independently readable field and reports each problem.
pub fn validate(value: &Value) -> Result<Manifest, Vec<Problem>> {
    let mut errors = Vec::new();
    let mut root = Fields::new(value, "", &mut errors);
    let version = root.integer("manifestVersion", true);
    if version.is_some_and(|v| v != 1) {
        root.problem("manifestVersion", "Unsupported manifest version", "1");
    }
    let id = root.text("id", true, 120).unwrap_or_default();
    if !id.is_empty() && !valid_id(&id) {
        root.problem(
            "id",
            "Invalid plugin ID",
            "a lower-case reverse-domain name with at least three labels",
        );
    }
    let name = root.text("name", true, 80).unwrap_or_default();
    let version = root.text("version", true, 32).unwrap_or_default();
    let description = root.text("description", true, 200).unwrap_or_default();
    let entry = root.text("entry", false, 160);
    let api_version = root.integer("apiVersion", false).and_then(|value| {
        let result = u32::try_from(value).ok().filter(|version| *version > 0);
        if result.is_none() {
            root.problem("apiVersion", "Invalid API version", "a positive integer");
        }
        result
    });
    let permissions = root
        .items("permissions", MAX_ITEMS, parse_permission)
        .into_iter()
        .collect();
    let (slots, rules, commands, shortcuts, look) = root
        .object("contributes", |value, path, errors| {
            let mut contribution = Fields::new(value, path, errors);
            let slots = contribution.items("slots", MAX_ITEMS, parse_slot);
            let rules = contribution.items("rules", MAX_ITEMS, parse_rule);
            let commands = contribution.items("commands", MAX_ITEMS, parse_commands);
            let shortcuts = contribution.items("shortcuts", MAX_ITEMS, parse_shortcut);
            let look = contribution.object("look", parse_look);
            contribution.finish();
            (slots, rules, commands, shortcuts, look)
        })
        .unwrap_or_default();
    root.finish();
    let manifest = Manifest {
        id,
        name,
        version,
        description,
        entry,
        api_version,
        permissions,
        slots,
        rules,
        commands,
        shortcuts,
        look,
    };
    check_capabilities(&manifest, &mut errors);
    if errors.is_empty() {
        Ok(manifest)
    } else {
        Err(errors)
    }
}

fn valid_id(id: &str) -> bool {
    id.split('.').count() >= 3
        && id.split('.').all(|part| {
            part.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
                && !part.ends_with('-')
        })
}

/// Asset names are simple filenames. Named streams and all path components are excluded.
pub fn valid_asset(name: &str) -> bool {
    let Some((stem, extension)) = name.split_once('.') else {
        return false;
    };
    !stem.is_empty()
        && stem
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        && extension == "png"
        && name.len() <= 80
}

fn parse_permission(value: &Value, path: &str, errors: &mut Vec<Problem>) -> Option<Permission> {
    if let Value::String(value) = value {
        if let Some((_, permission)) = PERMISSIONS.iter().find(|(name, _)| *name == value) {
            return Some(*permission);
        }
        if let Some(command) = value.strip_prefix("hook:")
            && let Some(action) = rules::find_action(command)
        {
            return Some(Permission::Hook(action.command.name));
        }
    }
    let permitted = PERMISSIONS
        .iter()
        .map(|(name, _)| *name)
        .collect::<Vec<_>>()
        .join(", ");
    Problem::push(
        errors,
        path,
        "Unknown permission",
        format!("{permitted}, or hook:<interceptable command>"),
    );
    None
}

fn parse_slot(value: &Value, path: &str, errors: &mut Vec<Problem>) -> Option<Contribution> {
    let mut fields = Fields::new(value, path, errors);
    let slot = fields
        .text("slot", true, 48)
        .and_then(|name| SLOTS.iter().find(|slot| slot.name == name));
    if slot.is_none() {
        fields.problem(
            "slot",
            "Unknown slot",
            SLOTS
                .iter()
                .map(|slot| slot.name)
                .collect::<Vec<_>>()
                .join(", "),
        );
    }
    let mode = fields.choice("mode", true, &SlotMode::NAMES);
    let priority = fields.integer("priority", false).unwrap_or(0);
    if !(-100..=100).contains(&priority) {
        fields.problem("priority", "Priority is out of range", "-100 to 100");
    }
    let view = fields.required("view", |value, path, errors| {
        parse_node(value, path, errors, 0)
    });
    fields.finish();
    let (slot, mode, view) = (slot?, mode?, view?);
    if !slot.modes.contains(&mode) {
        Problem::push(
            errors,
            &at(path, "mode"),
            "Mode unavailable for this slot",
            SlotMode::NAMES
                .iter()
                .filter_map(|(name, mode)| slot.modes.contains(mode).then_some(*name))
                .collect::<Vec<_>>()
                .join(", "),
        );
    }
    let mut count = 0;
    let mut originals = 0;
    view.visit(&mut |node| {
        count += 1;
        originals += usize::from(node.kind == NodeKind::Original);
    });
    if count > slot.max_nodes {
        Problem::push(
            errors,
            &at(path, "view"),
            "Too many nodes for this slot",
            slot.max_nodes.to_string(),
        );
    }
    if originals != usize::from(mode == SlotMode::Wrap) {
        Problem::push(
            errors,
            &at(path, "view"),
            "Wrong number of original nodes",
            "one for wrap and zero for other modes",
        );
    }
    Some(Contribution {
        slot: slot.id,
        mode,
        priority: i16::try_from(priority).unwrap_or_default(),
        view,
    })
}

fn parse_look(value: &Value, path: &str, errors: &mut Vec<Problem>) -> LookPreset {
    use crate::model::look::InterfaceLook;
    let mut fields = Fields::new(value, path, errors);
    let name = fields.text("name", true, 80).unwrap_or_default();
    let base = fields
        .choice(
            "base",
            true,
            &[
                ("system", InterfaceLook::System),
                ("windows", InterfaceLook::Windows),
                ("macos", InterfaceLook::MacOs),
                ("gnome", InterfaceLook::Gnome),
                ("plasma", InterfaceLook::Plasma),
            ],
        )
        .unwrap_or_default();
    use crate::model::appearance::ColorScheme;
    let scheme = fields.choice(
        "scheme",
        false,
        &[
            ("system", ColorScheme::System),
            ("light", ColorScheme::Light),
            ("dark", ColorScheme::Dark),
        ],
    );
    let accent = fields.text("accent", false, 7).and_then(|value| {
        let color = value
            .strip_prefix('#')
            .filter(|hex| hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .and_then(|hex| u32::from_str_radix(hex, 16).ok());
        if color.is_none() {
            fields.problem("accent", "Invalid accent colour", "#RRGGBB");
        }
        color.map(|color| crate::core::color::Color(color | 0xff00_0000))
    });
    fields.finish();
    LookPreset {
        name,
        style: LookStyle {
            base,
            scheme,
            accent,
        },
    }
}

fn check_capabilities(manifest: &Manifest, errors: &mut Vec<Problem>) {
    let mut nodes = 0;
    for (index, contribution) in manifest.slots.iter().enumerate() {
        let path = format!("contributes.slots[{index}]");
        require(manifest, Permission::Slots, &path, errors);
        if matches!(contribution.mode, SlotMode::Wrap | SlotMode::Replace) {
            require(manifest, Permission::Override, &path, errors);
        }
        contribution.view.visit(&mut |node| {
            nodes += 1;
            match &node.kind {
                NodeKind::Text(Text::SpaceTabCount) => {
                    require(manifest, Permission::ReadTabs, &path, errors);
                }
                NodeKind::Button { .. } | NodeKind::Toggle { .. } => {
                    require(manifest, Permission::RunCommands, &path, errors);
                }
                NodeKind::Row(_)
                | NodeKind::Column(_)
                | NodeKind::Text(_)
                | NodeKind::Icon(_)
                | NodeKind::Image { .. }
                | NodeKind::Spacer
                | NodeKind::Divider
                | NodeKind::Tooltip { .. }
                | NodeKind::Original => {}
            }
        });
    }
    if nodes > MAX_NODES {
        Problem::push(
            errors,
            "contributes.slots",
            "Too many view nodes",
            MAX_NODES.to_string(),
        );
    }
    for (index, rule) in manifest.rules.iter().enumerate() {
        let path = format!("contributes.rules[{index}]");
        match rule.when {
            When::Before(command) => require(manifest, Permission::Hook(command), &path, errors),
            When::Finished(_) | When::Changed(_) => {
                require(manifest, Permission::Observe, &path, errors);
            }
        }
        if rule.condition == super::actions::Condition::PinnedWithoutShift {
            require(manifest, Permission::ReadTabs, &path, errors);
            if !matches!(
                rule.when,
                When::Before("tabs.close" | "tabs.activate" | "tabs.sleep")
            ) {
                Problem::push(
                    errors,
                    &path,
                    "Pinned condition needs a tab target",
                    "before tabs.close, tabs.activate or tabs.sleep",
                );
            }
        }
        if !matches!(rule.effect, super::actions::RuleEffect::Cancel) {
            require(manifest, Permission::RunCommands, &path, errors);
        }
    }
    let mut commands = BTreeSet::new();
    for (index, (name, _)) in manifest.commands.iter().enumerate() {
        let path = format!("contributes.commands[{index}]");
        require(manifest, Permission::RunCommands, &path, errors);
        if !commands.insert(name) {
            Problem::push(
                errors,
                &path,
                "Duplicate command name",
                "a unique local command name",
            );
        }
    }
    let mut keys = BTreeSet::new();
    for (index, shortcut) in manifest.shortcuts.iter().enumerate() {
        let path = format!("contributes.shortcuts[{index}]");
        if !commands.contains(&shortcut.command) {
            Problem::push(
                errors,
                &path,
                "Unknown local command",
                "a name from contributes.commands",
            );
        }
        if !keys.insert(&shortcut.key) {
            Problem::push(errors, &path, "Duplicate shortcut", "a unique chord");
        }
    }
    if manifest.look.is_some() {
        require(manifest, Permission::Look, "contributes.look", errors);
    }
}

fn require(manifest: &Manifest, permission: Permission, path: &str, errors: &mut Vec<Problem>) {
    if manifest.permissions.contains(&permission) {
        return;
    }
    let expected = if let Permission::Hook(command) = permission {
        format!("hook:{command}")
    } else {
        PERMISSIONS
            .iter()
            .find_map(|(name, candidate)| (*candidate == permission).then_some((*name).into()))
            .unwrap_or_default()
    };
    if !errors
        .iter()
        .any(|error| error.path == path && error.expected == expected)
    {
        Problem::push(errors, path, "Missing permission", expected);
    }
}
