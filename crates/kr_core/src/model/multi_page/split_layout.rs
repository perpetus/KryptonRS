use crate::core::geometry::Rect;

use super::{
    MultiPageError, finite_rect,
    split::{MAX_SPLIT_DIVIDERS, MAX_SPLIT_MEMBERS, SplitGroup, SplitLayout},
};

/// Axis along which the divider separates panes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum DividerAxis {
    #[default]
    Columns,
    Rows,
}

/// The divider bounds and the extent used to interpret a drag: the divider's
/// distance from the start of `available`, as a share of `available` without the
/// divider, is the weight of a resize.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SplitDivider {
    pub bounds: Rect,
    pub available: Rect,
    pub axis: DividerAxis,
    pub index: usize,
}

/// Allocation-free pane geometry in window DIPs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MultiPageGeometry {
    pane_count: usize,
    panes: [Rect; MAX_SPLIT_MEMBERS],
    dividers: [SplitDivider; MAX_SPLIT_DIVIDERS],
}

impl MultiPageGeometry {
    /// Pane bounds in split member order.
    #[must_use]
    pub fn panes(&self) -> &[Rect] {
        self.panes.split_at(self.pane_count).0
    }

    /// Divider bounds in the same order as the group's weights.
    #[must_use]
    pub fn dividers(&self) -> &[SplitDivider] {
        self.dividers.split_at(self.pane_count.saturating_sub(1)).0
    }
}

/// One half of a divided area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Branch {
    Divider(usize),
    Pane(usize),
}

/// An area divided in two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Node {
    pub(super) axis: DividerAxis,
    pub(super) first: Branch,
    pub(super) second: Branch,
}

impl Node {
    pub(super) const EMPTY: Self = Self {
        axis: DividerAxis::Columns,
        first: Branch::Pane(0),
        second: Branch::Pane(0),
    };
}

/// Three nodes encode every arrangement without heap allocation. Dividers are
/// numbered from the outside in, first half first.
pub(super) type Tree = [Node; MAX_SPLIT_DIVIDERS];

pub(super) fn topology(group: &SplitGroup) -> Tree {
    if group.layout == SplitLayout::Custom {
        // A valid group always decodes.
        return decode(group.topology, group.tabs().len()).unwrap_or([Node::EMPTY; _]);
    }
    preset(group.layout, group.tabs().len())
}

/// The arrangement a layout gives to this many panes.
pub(super) fn preset(layout: SplitLayout, count: usize) -> Tree {
    use Branch::{Divider, Pane};
    use DividerAxis::{Columns, Rows};
    use SplitLayout::{Grid, MainBottom, MainLeft, MainRight, MainTop};

    let node = |axis, first, second| Node {
        axis,
        first,
        second,
    };
    let pad = Node::EMPTY;
    if matches!(layout, MainLeft | MainRight | MainTop | MainBottom) {
        let horizontal = matches!(layout, MainTop | MainBottom);
        let trailing = matches!(layout, MainRight | MainBottom);
        let (axis, cross) = if horizontal {
            (Rows, Columns)
        } else {
            (Columns, Rows)
        };
        let companions = if count == 2 { Pane(1) } else { Divider(1) };
        let (first, second) = if trailing {
            (companions, Pane(0))
        } else {
            (Pane(0), companions)
        };
        return [
            node(axis, first, second),
            node(
                cross,
                Pane(1),
                if count == 3 { Pane(2) } else { Divider(2) },
            ),
            node(cross, Pane(2), Pane(3)),
        ];
    }
    let axis = if layout == SplitLayout::Rows {
        Rows
    } else {
        Columns
    };
    match (layout, count) {
        (_, 2) => [node(axis, Pane(0), Pane(1)), pad, pad],
        (Grid, 3) => [
            node(axis, Divider(1), Pane(2)),
            node(Rows, Pane(0), Pane(1)),
            pad,
        ],
        (Grid, _) => [
            node(axis, Divider(1), Divider(2)),
            node(Rows, Pane(0), Pane(1)),
            node(Rows, Pane(2), Pane(3)),
        ],
        (_, 3) => [
            node(axis, Pane(0), Divider(1)),
            node(axis, Pane(1), Pane(2)),
            pad,
        ],
        _ => [
            node(axis, Divider(1), Divider(2)),
            node(axis, Pane(0), Pane(1)),
            node(axis, Pane(2), Pane(3)),
        ],
    }
}

const NODE_BITS: usize = 7;
const BRANCH_MASK: u32 = 7;

/// Packs a tree into the number a host keeps for a custom arrangement: for each
/// divider its axis and its two halves. It is never 0.
pub(super) fn encode(tree: &Tree) -> u32 {
    // Panes come first, then the dividers.
    let code = |branch| {
        u32::try_from(match branch {
            Branch::Pane(index) => index,
            Branch::Divider(index) => MAX_SPLIT_MEMBERS + index,
        })
        .unwrap_or(BRANCH_MASK)
    };
    tree.iter().rev().fold(0, |bits, node| {
        (bits << NODE_BITS) | node.axis as u32 | code(node.first) << 1 | code(node.second) << 4
    })
}

/// Reads a packed tree of `count` panes. Anything that isn't exactly one tree
/// over all of them is refused.
pub(super) fn decode(bits: u32, count: usize) -> Option<Tree> {
    let branch = |code: u32| {
        let code = (code & BRANCH_MASK) as usize;
        code.checked_sub(MAX_SPLIT_MEMBERS)
            .map_or(Branch::Pane(code), Branch::Divider)
    };
    let mut tree = [Node::EMPTY; MAX_SPLIT_DIVIDERS];
    for (index, node) in tree.iter_mut().enumerate() {
        let bits = bits >> (index * NODE_BITS);
        *node = Node {
            axis: if bits & 1 == 0 {
                DividerAxis::Columns
            } else {
                DividerAxis::Rows
            },
            first: branch(bits >> 1),
            second: branch(bits >> 4),
        };
    }

    /// Visits every pane once, and the dividers in their order.
    fn visit(tree: &Tree, branch: Branch, panes: &mut u32, dividers: &mut usize) -> Option<()> {
        match branch {
            Branch::Pane(index) => {
                let seen = 1 << index;
                (*panes & seen == 0).then_some(())?;
                *panes |= seen;
            }
            Branch::Divider(index) => {
                (index == *dividers).then_some(())?;
                *dividers += 1;
                let node = tree.get(index)?;
                visit(tree, node.first, panes, dividers)?;
                visit(tree, node.second, panes, dividers)?;
            }
        }
        Some(())
    }
    let (mut panes, mut dividers) = (0, 0);
    visit(&tree, Branch::Divider(0), &mut panes, &mut dividers)?;
    (panes == (1 << count) - 1 && encode(&tree) == bits).then_some(tree)
}

/// Neighbours along one axis: nested halves that divide the same way are one row
/// or one column.
#[derive(Clone, Copy)]
pub(super) struct Row {
    pub(super) axis: DividerAxis,
    count: usize,
    parts: [(Branch, f32); MAX_SPLIT_MEMBERS],
    dividers: [usize; MAX_SPLIT_DIVIDERS],
}

impl Row {
    /// The row that starts at a divider no wider row contains.
    #[expect(
        clippy::indexing_slicing,
        reason = "A validated tree has at most four panes, so a row has at most four parts"
    )]
    pub(super) fn new(tree: &Tree, weights: &[f32; MAX_SPLIT_DIVIDERS], divider: usize) -> Self {
        fn collect(
            tree: &Tree,
            weights: &[f32; MAX_SPLIT_DIVIDERS],
            branch: Branch,
            share: f32,
            row: &mut Row,
        ) {
            if let Branch::Divider(index) = branch
                && tree[index].axis == row.axis
            {
                let node = tree[index];
                collect(tree, weights, node.first, share * weights[index], row);
                row.dividers[row.count - 1] = index;
                collect(
                    tree,
                    weights,
                    node.second,
                    share * (1.0 - weights[index]),
                    row,
                );
            } else {
                row.parts[row.count] = (branch, share);
                row.count += 1;
            }
        }
        let mut row = Self {
            axis: tree[divider].axis,
            count: 0,
            parts: [(Branch::Pane(0), 0.0); MAX_SPLIT_MEMBERS],
            dividers: [0; MAX_SPLIT_DIVIDERS],
        };
        collect(tree, weights, Branch::Divider(divider), 1.0, &mut row);
        row
    }

    /// The parts in reading order, with their shares of the row.
    pub(super) fn parts(&self) -> &[(Branch, f32)] {
        self.parts.split_at(self.count).0
    }

    /// The divider after each part but the last.
    pub(super) fn dividers(&self) -> &[usize] {
        self.dividers.split_at(self.count - 1).0
    }
}

#[expect(
    clippy::indexing_slicing,
    reason = "Split creation and edits keep the member count between two and the share array length"
)]
pub(super) fn reset_weights(group: &mut SplitGroup) {
    use SplitLayout::{Grid, MainBottom, MainLeft, MainRight, MainTop};

    #[expect(
        clippy::indexing_slicing,
        reason = "The fixed split topology generates indices within the validated pane and divider counts"
    )]
    fn reset(tree: &Tree, branch: Branch, weights: &mut [f32], shares: &[f32]) -> f32 {
        match branch {
            Branch::Pane(index) => shares[index],
            Branch::Divider(index) => {
                let node = tree[index];
                let first = reset(tree, node.first, weights, shares);
                let sum = first + reset(tree, node.second, weights, shares);
                weights[index] = first / sum;
                sum
            }
        }
    }

    let count = group.tabs().len();
    let mut shares = [1.0; MAX_SPLIT_MEMBERS];
    use SplitLayout::{WideCenter, WideLeft, WideRight};
    match group.layout {
        MainLeft | MainRight | MainTop | MainBottom => shares[0] = (count - 1) as f32,
        Grid if count == 3 => shares[2] = 2.0,
        WideLeft => shares[0] = 2.0,
        WideRight => shares[count - 1] = 2.0,
        WideCenter => shares[count / 2] = 2.0,
        SplitLayout::Columns | SplitLayout::Rows | Grid | SplitLayout::Custom => {}
    }
    group.weights.fill(0.5);
    reset(
        &topology(group),
        Branch::Divider(0),
        &mut group.weights,
        &shares,
    );
}

/// Lays out the panes and dividers synchronously in DIPs.
pub fn layout_split(
    group: &SplitGroup,
    page: Rect,
    divider_width: f32,
    right_to_left: bool,
) -> Result<MultiPageGeometry, MultiPageError> {
    if !group.is_valid() {
        return Err(MultiPageError::InvalidGroup);
    }
    if !finite_rect(page) || !divider_width.is_finite() || divider_width < 0.0 {
        return Err(MultiPageError::InvalidGeometry);
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "The fixed split topology generates indices within the validated pane and divider counts"
    )]
    fn place(
        tree: &Tree,
        weights: &[f32; MAX_SPLIT_DIVIDERS],
        branch: Branch,
        bounds: Rect,
        width: f32,
        result: &mut MultiPageGeometry,
    ) {
        let row = match branch {
            Branch::Pane(index) => {
                result.panes[index] = bounds;
                return;
            }
            Branch::Divider(index) => Row::new(tree, weights, index),
        };
        let along = |start: f32, size: f32| match row.axis {
            DividerAxis::Columns => Rect {
                x: bounds.x + start,
                width: size,
                ..bounds
            },
            DividerAxis::Rows => Rect {
                y: bounds.y + start,
                height: size,
                ..bounds
            },
        };
        let extent = match row.axis {
            DividerAxis::Columns => bounds.width,
            DividerAxis::Rows => bounds.height,
        };
        let gaps = row.dividers().len() as f32;
        let gap = width.min(extent / gaps);
        let usable = extent - gap * gaps;
        let mut start = 0.0;
        for (part, &(branch, share)) in row.parts().iter().enumerate() {
            let divider = row.dividers().get(part);
            let size = match divider {
                Some(_) => usable * share,
                None => (extent - start).max(0.0),
            };
            place(tree, weights, branch, along(start, size), width, result);
            start += size;
            if let Some(&index) = divider {
                // Leaving out the other gaps makes the divider's distance in here
                // exactly the share before it.
                result.dividers[index] = SplitDivider {
                    bounds: along(start, gap),
                    available: along(gap * part as f32, usable + gap),
                    axis: row.axis,
                    index,
                };
                start += gap;
            }
        }
    }

    let count = group.tabs().len();
    let mut result = MultiPageGeometry {
        pane_count: count,
        ..Default::default()
    };
    place(
        &topology(group),
        &group.weights,
        Branch::Divider(0),
        page,
        divider_width,
        &mut result,
    );
    if right_to_left {
        let mirror = |rect: &mut Rect| {
            rect.x = (page.x + (page.width - (rect.x - page.x) - rect.width))
                .clamp(page.x, page.x.max(page.right() - rect.width));
        };
        for pane in result.panes.split_at_mut(count).0 {
            mirror(pane);
        }
        for divider in result.dividers.split_at_mut(count - 1).0 {
            mirror(&mut divider.bounds);
            mirror(&mut divider.available);
        }
    }
    Ok(result)
}
