//! Generates the author-facing manifest schema and short drafting guide.

use std::{fmt::Write as _, fs, path::Path};

use kr_core::plugin::{
    actions::{ACTIONS, CONDITIONS, TARGETS, observable_names},
    events::EVENTS,
    manifest::{MAX_ASSET_BYTES, MAX_BYTES, MAX_DEPTH, MAX_NODES, PERMISSIONS},
    slots::{SLOTS, SlotMode},
    view::{Icon, NODE_TYPES},
};

use crate::{Result, fail};

const TEMPLATE: &str = include_str!("plugin-schema.template.json");

pub(super) fn generate(root: &Path, check: bool) -> Result<()> {
    let output = root.join("assets/plugin-sdk");
    if !check {
        fs::create_dir_all(&output)?;
    }
    for (name, contents) in [("plugin.schema.json", schema()), ("guide.md", guide())] {
        let path = output.join(name);
        if check {
            if fs::read_to_string(&path).map_or(true, |text| text.replace("\r\n", "\n") != contents)
            {
                return fail(format!(
                    "{name} is out of date. Run cargo xtask plugin-schema."
                ));
            }
        } else {
            fs::write(path, contents)?;
        }
    }
    Ok(())
}

fn quoted(values: impl IntoIterator<Item = impl AsRef<str>>) -> String {
    values
        .into_iter()
        .map(|value| format!("\"{}\"", value.as_ref()))
        .collect::<Vec<_>>()
        .join(", ")
}

fn schema() -> String {
    let action_names = ACTIONS.iter().map(|action| action.command.name);
    let permissions = PERMISSIONS
        .iter()
        .map(|(name, _)| (*name).to_owned())
        .chain(action_names.clone().map(|name| format!("hook:{name}")));
    let nodes = NODE_TYPES
        .iter()
        .map(|name| node(name))
        .collect::<Vec<_>>()
        .join(",\n");
    TEMPLATE
        .replace("\"$PERMISSIONS\"", &quoted(permissions))
        .replace("\"$SLOTS\"", &quoted(SLOTS.iter().map(|slot| slot.name)))
        .replace("\"$MODES\"", &quoted(SlotMode::NAMES.map(|(name, _)| name)))
        .replace("\"$ACTIONS\"", &quoted(action_names))
        .replace("\"$OBSERVED\"", &quoted(observable_names()))
        .replace(
            "\"$TARGET_ACTIONS\"",
            &quoted(
                ACTIONS
                    .iter()
                    .filter(|action| action.target)
                    .map(|action| action.command.name),
            ),
        )
        .replace("\"$CONDITIONS\"", &quoted(CONDITIONS.map(|(name, _)| name)))
        .replace("\"$TARGETS\"", &quoted(TARGETS.map(|(name, _)| name)))
        .replace("\"$EVENTS\"", &quoted(EVENTS.map(|(name, _, _)| name)))
        .replace("\"$NODE_VARIANTS\"", &nodes)
}

fn node(name: &str) -> String {
    let mut extras = String::new();
    let required = match name {
        "row" | "column" => {
            extras.push_str(
                r##", "children":{"type":"array","maxItems":16,"items":{"$ref":"#/$defs/node"}}"##,
            );
            String::new()
        }
        "text" => {
            extras.push_str(r#", "label":{"type":"string","minLength":1,"maxLength":160}, "bind":{"const":"space.tab_count"}"#);
            String::new()
        }
        "icon" => {
            let _written = write!(
                extras,
                ", \"icon\":{{\"enum\":[{}]}}",
                quoted(Icon::NAMES.map(|(name, _)| name))
            );
            ", \"icon\"".to_owned()
        }
        "image" => {
            extras.push_str(r##", "asset":{"type":"string","pattern":"^[a-zA-Z0-9_-]+\\.png$","maxLength":80}, "label":{"$ref":"#/$defs/label"}"##);
            ", \"asset\", \"label\"".to_owned()
        }
        "button" | "toggle" => {
            extras
                .push_str(r##", "label":{"$ref":"#/$defs/label"}, "run":{"$ref":"#/$defs/run"}"##);
            ", \"label\", \"run\"".to_owned()
        }
        "tooltip" => {
            extras.push_str(r##", "label":{"type":"string","minLength":1,"maxLength":100}, "child":{"$ref":"#/$defs/node"}"##);
            ", \"label\", \"child\"".to_owned()
        }
        _ => String::new(),
    };
    let constraint = if name == "text" {
        r#", "oneOf":[{"required":["label"]},{"required":["bind"]}]"#
    } else {
        ""
    };
    format!(
        r##"        {{"type":"object","additionalProperties":false,"required":["type"{required}],"properties":{{"type":{{"const":"{name}"}},"style":{{"$ref":"#/$defs/style"}}{extras}}}{constraint}}}"##
    )
}

fn guide() -> String {
    let mut guide = format!(
        "# Krypton plugin drafting guide\n\nRequired manifest keys: `manifestVersion: 1`, reverse-domain `id`, `name`, `version`, `description`. Add `permissions` and `contributes`. The user approves a draft and can undo a 15-second trial. No scripts.\n\nLimits: {MAX_BYTES} manifest bytes, {MAX_DEPTH} JSON levels, {MAX_NODES} total nodes, eight view levels, eight PNGs of at most {MAX_ASSET_BYTES} bytes and 256 × 256 pixels. Maximum 16 entries per list and priority −100 to 100.\n\n## Slots\n\n"
    );
    for slot in SLOTS {
        let modes = SlotMode::NAMES
            .iter()
            .filter_map(|(name, mode)| slot.modes.contains(mode).then_some(*name))
            .collect::<Vec<_>>()
            .join(", ");
        let _written = writeln!(guide, "- `{}` ({modes}) — {}.", slot.name, slot.purpose);
    }
    guide.push_str("\nNodes: ");
    guide.push_str(&NODE_TYPES.join(", "));
    guide.push_str(". A wrap contains exactly one `original`; other modes contain none. Text uses `label` or `bind: space.tab_count`. Images use a referenced PNG filename. Row/column use `children`; buttons/toggles use `label` and `run`; tooltip uses `label` and `child`. Style has gap/radius (small/medium/large) and color/background (text/muted/accent/surface).\n\n## Actions and rules\n\n");
    for action in ACTIONS {
        let argument = if action.target {
            " with optional target: active (default) or menu"
        } else {
            ""
        };
        let _written = writeln!(guide, "- `{}`{argument}.", action.command.name);
    }
    guide.push_str("\nDeclare `ui.slots` for panels, `ui.override` for wrap/replace, `tabs.read` for the count or pinned condition, `commands.run` for action lists, `events.observe` for finished/store triggers, and `hook:<command>` for each before trigger. Use one trigger (`before`, `finished`, `event`) and one effect (`run`, or for before rules `change` / `decision: cancel`). Store events: ");
    guide.push_str(&EVENTS.map(|(name, _, _)| name).join(", "));
    guide.push_str(". Optional `condition: pinned_without_shift` is for before rules with tab targets. Shortcuts reference names from `contributes.commands` and use ctrl-alt or ctrl-shift-alt plus a letter or digit. Ctrl+Alt+Shift+R is reserved.\n\n## Examples\n\n");
    guide.push_str(r#"`{"before":"tabs.close","condition":"pinned_without_shift","decision":"cancel"}`

`{"slot":"toolbar.trailing","mode":"before","view":{"type":"button","label":"New tab","run":[{"command":"tabs.new"}]}}`
"#);
    guide
}
