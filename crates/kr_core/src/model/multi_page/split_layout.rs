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

/// The divider bounds and the parent extent used to interpret a drag.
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

#[derive(Clone, Copy)]
enum Branch {
    Divider(usize),
    Pane(usize),
}

#[derive(Clone, Copy)]
struct Node {
    axis: DividerAxis,
    first: Branch,
    second: Branch,
}

type Tree = [Node; MAX_SPLIT_DIVIDERS];

/// Three nodes encode every arrangement without heap allocation.
fn topology(group: &SplitGroup) -> Tree {
    use Branch::{Divider, Pane};
    use DividerAxis::{Columns, Rows};
    use SplitLayout::{Grid, MainBottom, MainLeft, MainRight, MainTop};

    let count = group.tabs().len();
    let node = |axis, first, second| Node {
        axis,
        first,
        second,
    };
    let pad = node(Columns, Pane(0), Pane(0));
    if matches!(group.layout, MainLeft | MainRight | MainTop | MainBottom) {
        let horizontal = matches!(group.layout, MainTop | MainBottom);
        let trailing = matches!(group.layout, MainRight | MainBottom);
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
    let axis = if group.layout == SplitLayout::Rows {
        Rows
    } else {
        Columns
    };
    match (group.layout, count) {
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
        SplitLayout::Columns | SplitLayout::Rows | Grid => {}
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
        weights: &[f32],
        branch: Branch,
        bounds: Rect,
        width: f32,
        result: &mut MultiPageGeometry,
    ) {
        let index = match branch {
            Branch::Pane(index) => {
                result.panes[index] = bounds;
                return;
            }
            Branch::Divider(index) => index,
        };
        let Node {
            axis,
            first,
            second,
        } = tree[index];
        let extent = match axis {
            DividerAxis::Columns => bounds.width,
            DividerAxis::Rows => bounds.height,
        };
        let gap = width.min(extent);
        let size = (extent - gap) * weights[index];
        let rest = extent - size - gap;
        let (first_bounds, divider, second_bounds) = match axis {
            DividerAxis::Columns => (
                Rect {
                    width: size,
                    ..bounds
                },
                Rect {
                    x: bounds.x + size,
                    width: gap,
                    ..bounds
                },
                Rect {
                    x: bounds.x + (size + gap),
                    width: rest,
                    ..bounds
                },
            ),
            DividerAxis::Rows => (
                Rect {
                    height: size,
                    ..bounds
                },
                Rect {
                    y: bounds.y + size,
                    height: gap,
                    ..bounds
                },
                Rect {
                    y: bounds.y + (size + gap),
                    height: rest,
                    ..bounds
                },
            ),
        };
        result.dividers[index] = SplitDivider {
            bounds: divider,
            available: bounds,
            axis,
            index,
        };
        place(tree, weights, first, first_bounds, width, result);
        place(tree, weights, second, second_bounds, width, result);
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
