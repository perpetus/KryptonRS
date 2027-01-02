//! The declarative view boundary. Layout and style reference theme roles.

use super::actions::Action;

/// The approved spacing and radius ladder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SizeToken {
    #[default]
    Small,
    Medium,
    Large,
}

/// A color role from the active theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorToken {
    #[default]
    Text,
    Muted,
    Accent,
    Surface,
}

/// A subset of Krypton's icon roles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Tabs,
    Add,
    Library,
    Reload,
    Back,
    Forward,
}

impl Icon {
    pub const NAMES: [(&str, Self); 6] = [
        ("tabs", Self::Tabs),
        ("add", Self::Add),
        ("library", Self::Library),
        ("reload", Self::Reload),
        ("back", Self::Back),
        ("forward", Self::Forward),
    ];
}

/// A text literal or one of the bounded data bindings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Text {
    Label(String),
    SpaceTabCount,
}

/// Style tokens for a node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub gap: SizeToken,
    pub radius: SizeToken,
    pub color: ColorToken,
    pub background: Option<ColorToken>,
}

/// A validated, immutable tree. The manifest caps both depth and node count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiNode {
    pub style: Style,
    pub kind: NodeKind,
}

/// Content and semantic behavior of a view node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Row(Vec<UiNode>),
    Column(Vec<UiNode>),
    Text(Text),
    Icon(Icon),
    Image { asset: String, label: String },
    Button { label: String, run: Vec<Action> },
    Toggle { label: String, run: Vec<Action> },
    Spacer,
    Divider,
    Tooltip { label: String, child: Box<UiNode> },
    Original,
}

/// View discriminants shared with the schema generator.
pub const NODE_TYPES: &[&str] = &[
    "row", "column", "text", "icon", "image", "button", "toggle", "spacer", "divider", "tooltip",
    "original",
];

impl UiNode {
    /// Visits the bounded tree in preorder.
    pub fn visit<'a>(&'a self, visit: &mut impl FnMut(&'a Self)) {
        visit(self);
        match &self.kind {
            NodeKind::Row(children) | NodeKind::Column(children) => {
                for child in children {
                    child.visit(visit);
                }
            }
            NodeKind::Tooltip { child, .. } => child.visit(visit),
            NodeKind::Text(_)
            | NodeKind::Icon(_)
            | NodeKind::Image { .. }
            | NodeKind::Button { .. }
            | NodeKind::Toggle { .. }
            | NodeKind::Spacer
            | NodeKind::Divider
            | NodeKind::Original => {}
        }
    }
}
