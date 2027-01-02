//! Validation for individual view nodes.

use crate::plugin::view::{ColorToken, Icon, NODE_TYPES, NodeKind, SizeToken, Style, Text, UiNode};

use super::{MAX_ITEMS, Problem, Value, fields::Fields, rules::parse_action, valid_asset};

const SIZES: [(&str, SizeToken); 3] = [
    ("small", SizeToken::Small),
    ("medium", SizeToken::Medium),
    ("large", SizeToken::Large),
];
const COLORS: [(&str, ColorToken); 4] = [
    ("text", ColorToken::Text),
    ("muted", ColorToken::Muted),
    ("accent", ColorToken::Accent),
    ("surface", ColorToken::Surface),
];

pub(super) fn parse_node(
    value: &Value,
    path: &str,
    errors: &mut Vec<Problem>,
    depth: usize,
) -> Option<UiNode> {
    if depth >= 8 {
        Problem::push(errors, path, "View is too deep", "at most 8 levels");
        return None;
    }
    let mut fields = Fields::new(value, path, errors);
    let style = fields.object("style", parse_style).unwrap_or_default();
    let kind = match fields.text("type", true, 16).as_deref() {
        Some(kind @ ("row" | "column")) => {
            let children = fields.items("children", MAX_ITEMS, |value, path, errors| {
                parse_node(value, path, errors, depth + 1)
            });
            Some(if kind == "row" {
                NodeKind::Row(children)
            } else {
                NodeKind::Column(children)
            })
        }
        Some("text") => parse_text(&mut fields),
        Some("icon") => fields
            .choice("icon", true, &Icon::NAMES)
            .map(NodeKind::Icon),
        Some("image") => parse_image(&mut fields),
        Some(kind @ ("button" | "toggle")) => {
            let label = fields.text("label", true, 80);
            let run = fields.items("run", MAX_ITEMS, parse_action);
            if run.is_empty() {
                fields.problem(
                    "run",
                    "Control has no actions",
                    "one or more allowed commands",
                );
            }
            label.map(|label| {
                if kind == "button" {
                    NodeKind::Button { label, run }
                } else {
                    NodeKind::Toggle { label, run }
                }
            })
        }
        Some("spacer") => Some(NodeKind::Spacer),
        Some("divider") => Some(NodeKind::Divider),
        Some("tooltip") => {
            let label = fields.text("label", true, 100);
            let child = fields.required("child", |value, path, errors| {
                parse_node(value, path, errors, depth + 1)
            });
            label.zip(child).map(|(label, child)| NodeKind::Tooltip {
                label,
                child: Box::new(child),
            })
        }
        Some("original") => Some(NodeKind::Original),
        Some(_) => {
            fields.problem("type", "Unknown view type", NODE_TYPES.join(", "));
            None
        }
        None => None,
    };
    fields.finish();
    kind.map(|kind| UiNode { style, kind })
}

fn parse_text(fields: &mut Fields<'_, '_>) -> Option<NodeKind> {
    let label = fields.text("label", false, 160);
    let binding = fields.choice("bind", false, &[("space.tab_count", ())]);
    match (label, binding) {
        (Some(label), None) => Some(NodeKind::Text(Text::Label(label))),
        (None, Some(())) => Some(NodeKind::Text(Text::SpaceTabCount)),
        _ => {
            fields.problem(
                "label",
                "Text needs one source",
                "label or bind: space.tab_count",
            );
            None
        }
    }
}

fn parse_image(fields: &mut Fields<'_, '_>) -> Option<NodeKind> {
    let asset = fields.text("asset", true, 80).and_then(|asset| {
        if valid_asset(&asset) {
            Some(asset)
        } else {
            fields.problem("asset", "Invalid asset filename", "a local PNG filename");
            None
        }
    });
    let label = fields.text("label", true, 80);
    asset
        .zip(label)
        .map(|(asset, label)| NodeKind::Image { asset, label })
}

fn parse_style(value: &Value, path: &str, errors: &mut Vec<Problem>) -> Style {
    let mut fields = Fields::new(value, path, errors);
    let gap = fields.choice("gap", false, &SIZES).unwrap_or_default();
    let radius = fields.choice("radius", false, &SIZES).unwrap_or_default();
    let color = fields.choice("color", false, &COLORS).unwrap_or_default();
    let background = fields.choice("background", false, &COLORS);
    fields.finish();
    Style {
        gap,
        radius,
        color,
        background,
    }
}
