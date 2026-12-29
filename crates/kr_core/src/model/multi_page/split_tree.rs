//! Placing, removing and resizing pages in a split, seen as rows and columns of
//! any length instead of halves.

use crate::core::ids::TabId;

use super::{
    MultiPageError,
    split::{
        MAX_SPLIT_DIVIDERS, MAX_SPLIT_MEMBERS, MINIMUM_WEIGHT, SplitGroup, SplitLayout, SplitSide,
    },
    split_layout::{Branch, DividerAxis, Node, Row, Tree, encode, preset, topology},
};

/// The share of its row that a page keeps when a divider pushes it.
const MINIMUM_SHARE: f32 = 0.1;

type Weights = [f32; MAX_SPLIT_DIVIDERS];

/// A page, or a row or column of them.
enum Tile {
    Page(TabId),
    Row { axis: DividerAxis, parts: Vec<Part> },
}

struct Part {
    share: f32,
    tile: Tile,
}

/// The axis a page is placed along, and whether it goes first.
type Edge = (DividerAxis, bool);

impl SplitSide {
    const fn edge(self) -> Option<Edge> {
        match self {
            Self::Start => Some((DividerAxis::Columns, true)),
            Self::End => Some((DividerAxis::Columns, false)),
            Self::Top => Some((DividerAxis::Rows, true)),
            Self::Bottom => Some((DividerAxis::Rows, false)),
            Self::Center => None,
        }
    }
}

/// Puts a tab beside a target page, or beside the whole split without one. The
/// caller has checked that a tab from outside may join.
pub(super) fn place(
    group: &SplitGroup,
    tab: TabId,
    target: Option<TabId>,
    side: SplitSide,
) -> Result<SplitGroup, MultiPageError> {
    let member = group.tabs().contains(&tab);
    if target.is_some_and(|target| target == tab || !group.tabs().contains(&target)) {
        return Err(MultiPageError::InvalidTab);
    }
    let mut tree = read(group);
    let tree = match (side.edge(), target) {
        (None, Some(target)) if member => {
            if !reorder(&mut tree, tab, target, None) {
                swap(&mut tree, tab, target);
            }
            tree
        }
        (None, _) => return Err(MultiPageError::InvalidTab),
        (Some(edge), Some(target)) => {
            if reorder(&mut tree, tab, target, Some(edge)) {
                tree
            } else {
                let rest = without(tree, tab).ok_or(MultiPageError::InvalidGroup)?;
                beside(rest, tab, target, edge)
            }
        }
        (Some(edge), None) => {
            let rest = without(tree, tab).ok_or(MultiPageError::InvalidGroup)?;
            around(rest, tab, edge)
        }
    };
    Ok(write(group, &tree))
}

/// The split without a member, whose neighbours share its place.
pub(super) fn remove(group: &SplitGroup, tab: TabId) -> Option<SplitGroup> {
    Some(write(group, &without(read(group), tab)?))
}

/// Moves a divider to a share of its row. Pages it reaches give way down to their
/// minimum, and the others keep their size.
pub(super) fn resize(group: &SplitGroup, divider: usize, position: f32) -> SplitGroup {
    fn find(tree: &Tree, weights: &Weights, root: usize, divider: usize) -> Option<(usize, Row)> {
        let row = Row::new(tree, weights, root);
        if row.dividers().contains(&divider) {
            return Some((root, row));
        }
        row.parts().iter().find_map(|&(branch, _)| match branch {
            Branch::Divider(index) => find(tree, weights, index, divider),
            Branch::Pane(_) => None,
        })
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "The tree only names dividers inside the weights"
    )]
    fn weigh(
        tree: &Tree,
        weights: &mut Weights,
        branch: Branch,
        axis: DividerAxis,
        shares: &mut impl Iterator<Item = f32>,
    ) -> f32 {
        match branch {
            Branch::Divider(index) if tree[index].axis == axis => {
                let first = weigh(tree, weights, tree[index].first, axis, shares);
                let sum = first + weigh(tree, weights, tree[index].second, axis, shares);
                weights[index] = weight(first, sum);
                sum
            }
            Branch::Divider(_) | Branch::Pane(_) => shares.next().unwrap_or_default(),
        }
    }

    let mut next = *group;
    let tree = topology(group);
    let Some((root, row)) = find(&tree, &group.weights, 0, divider) else {
        return next;
    };
    let mut shares: Vec<f32> = row.parts().iter().map(|&(_, share)| share).collect();
    let after = row.dividers().iter().take_while(|&&at| at != divider);
    push(&mut shares, after.count() + 1, position);
    weigh(
        &tree,
        &mut next.weights,
        Branch::Divider(root),
        row.axis,
        &mut shares.into_iter(),
    );
    next
}

/// Moves the boundary before `split` to `position`.
fn push(shares: &mut [f32], split: usize, position: f32) {
    fn take<'a>(mut wanted: f32, from: impl Iterator<Item = &'a mut f32>) -> f32 {
        let mut taken = 0.0;
        for share in from {
            let part = (*share - MINIMUM_SHARE).clamp(0.0, wanted);
            *share -= part;
            wanted -= part;
            taken += part;
        }
        taken
    }

    let (before, behind) = shares.split_at_mut(split);
    let distance = position.clamp(0.0, 1.0) - before.iter().sum::<f32>();
    let (grown, taken) = if distance > 0.0 {
        (before.last_mut(), take(distance, behind.iter_mut()))
    } else {
        let taken = take(-distance, before.iter_mut().rev());
        (behind.first_mut(), taken)
    };
    if let Some(share) = grown {
        *share += taken;
    }
}

/// The part of `sum` that the first half has.
fn weight(first: f32, sum: f32) -> f32 {
    (first / sum).clamp(MINIMUM_WEIGHT, 1.0 - MINIMUM_WEIGHT)
}

fn read(group: &SplitGroup) -> Tile {
    #[expect(
        clippy::indexing_slicing,
        reason = "A validated tree only names panes of the group"
    )]
    fn tile(tree: &Tree, group: &SplitGroup, branch: Branch) -> Tile {
        match branch {
            Branch::Pane(index) => Tile::Page(group.tabs()[index]),
            Branch::Divider(index) => {
                let row = Row::new(tree, &group.weights, index);
                Tile::Row {
                    axis: row.axis,
                    parts: row
                        .parts()
                        .iter()
                        .map(|&(branch, share)| Part {
                            share,
                            tile: tile(tree, group, branch),
                        })
                        .collect(),
                }
            }
        }
    }
    tile(&topology(group), group, Branch::Divider(0))
}

/// Adds a tile to a row. A row along the same axis becomes part of it.
fn append(parts: &mut Vec<Part>, axis: DividerAxis, part: Part) {
    match part.tile {
        Tile::Row {
            axis: inner,
            parts: nested,
        } if inner == axis => parts.extend(nested.into_iter().map(|nested| Part {
            share: nested.share * part.share,
            tile: nested.tile,
        })),
        tile @ (Tile::Page(_) | Tile::Row { .. }) => parts.push(Part { tile, ..part }),
    }
}

fn without(tile: Tile, tab: TabId) -> Option<Tile> {
    match tile {
        Tile::Page(page) => (page != tab).then_some(tile),
        Tile::Row { axis, parts } => {
            let mut kept = Vec::with_capacity(parts.len());
            for Part { share, tile } in parts {
                if let Some(tile) = without(tile, tab) {
                    append(&mut kept, axis, Part { share, tile });
                }
            }
            if kept.len() < 2 {
                return kept.pop().map(|part| part.tile);
            }
            let sum: f32 = kept.iter().map(|part| part.share).sum();
            for part in &mut kept {
                part.share /= sum;
            }
            Some(Tile::Row { axis, parts: kept })
        }
    }
}

/// The target shares its place with the tab.
fn beside(tile: Tile, tab: TabId, target: TabId, edge: Edge) -> Tile {
    match tile {
        Tile::Page(page) if page == target => pair(tab, tile, edge),
        Tile::Page(_) => tile,
        Tile::Row { axis, parts } => {
            let mut next = Vec::with_capacity(parts.len() + 1);
            for Part { share, tile } in parts {
                let tile = beside(tile, tab, target, edge);
                append(&mut next, axis, Part { share, tile });
            }
            Tile::Row { axis, parts: next }
        }
    }
}

/// The tab gets a side of the whole split, as wide as the others are on average.
fn around(tile: Tile, tab: TabId, edge: Edge) -> Tile {
    match tile {
        Tile::Row { axis, mut parts } if axis == edge.0 => {
            let share = 1.0 / (parts.len() + 1) as f32;
            for part in &mut parts {
                part.share *= 1.0 - share;
            }
            let at = if edge.1 { 0 } else { parts.len() };
            parts.insert(
                at,
                Part {
                    share,
                    tile: Tile::Page(tab),
                },
            );
            Tile::Row { axis, parts }
        }
        tile @ (Tile::Page(_) | Tile::Row { .. }) => pair(tab, tile, edge),
    }
}

fn pair(tab: TabId, tile: Tile, (axis, first): Edge) -> Tile {
    let mut parts = vec![
        Part {
            share: 0.5,
            tile: Tile::Page(tab),
        },
        Part { share: 0.5, tile },
    ];
    if !first {
        parts.reverse();
    }
    Tile::Row { axis, parts }
}

/// Moves a page within the row it shares with the target: to one of its sides, or
/// to its place. The places keep their sizes. Returns false if they don't share a
/// row along that side.
fn reorder(tile: &mut Tile, tab: TabId, target: TabId, edge: Option<Edge>) -> bool {
    let Tile::Row { axis, parts } = tile else {
        return false;
    };
    let find = |page| {
        parts
            .iter()
            .position(|part| matches!(part.tile, Tile::Page(id) if id == page))
    };
    if let (Some(from), Some(target)) = (find(tab), find(target)) {
        // Taking the page out moves the places after it.
        let to = match edge {
            Some((along, _)) if along != *axis => return false,
            Some((_, true)) if from < target => target - 1,
            Some((_, false)) if from > target => target + 1,
            _ => target,
        };
        let shares: Vec<f32> = parts.iter().map(|part| part.share).collect();
        let moved = parts.remove(from);
        parts.insert(to, moved);
        for (part, share) in parts.iter_mut().zip(shares) {
            part.share = share;
        }
        return true;
    }
    parts
        .iter_mut()
        .any(|part| reorder(&mut part.tile, tab, target, edge))
}

fn swap(tile: &mut Tile, tab: TabId, target: TabId) {
    match tile {
        Tile::Page(page) if *page == tab => *page = target,
        Tile::Page(page) if *page == target => *page = tab,
        Tile::Page(_) => {}
        Tile::Row { parts, .. } => {
            for part in parts {
                swap(&mut part.tile, tab, target);
            }
        }
    }
}

/// A tree in halves, with its pages and weights in the order it names them.
struct Shape {
    nodes: Tree,
    dividers: usize,
    weights: Weights,
    pages: [TabId; MAX_SPLIT_MEMBERS],
    count: usize,
}

impl Shape {
    #[expect(
        clippy::indexing_slicing,
        reason = "Edits keep the tree at two to four pages, which need at most three dividers"
    )]
    fn add(&mut self, tile: &Tile) -> Branch {
        match tile {
            Tile::Page(tab) => {
                self.pages[self.count] = *tab;
                self.count += 1;
                Branch::Pane(self.count - 1)
            }
            Tile::Row { axis, parts } => self.halve(*axis, parts),
        }
    }

    /// Divides a row the way the presets do: four parts in the middle, and three
    /// after the first.
    #[expect(
        clippy::indexing_slicing,
        reason = "Edits keep the tree at two to four pages, which need at most three dividers"
    )]
    fn halve(&mut self, axis: DividerAxis, parts: &[Part]) -> Branch {
        if let [part] = parts {
            return self.add(&part.tile);
        }
        let index = self.dividers;
        self.dividers += 1;
        let sum = |parts: &[Part]| parts.iter().map(|part| part.share).sum::<f32>();
        let (first, second) = parts.split_at(if parts.len() == 4 { 2 } else { 1 });
        self.weights[index] = weight(sum(first), sum(parts));
        self.nodes[index] = Node {
            axis,
            first: self.halve(axis, first),
            second: self.halve(axis, second),
        };
        Branch::Divider(index)
    }

    /// Whether a preset divides the area the same way. Notes which of these pages
    /// and weights each of its own is.
    #[expect(
        clippy::indexing_slicing,
        reason = "Both trees only name panes and dividers inside the arrays"
    )]
    fn matches(&self, preset: &Tree, theirs: Branch, ours: Branch, found: &mut Match) -> bool {
        match (theirs, ours) {
            (Branch::Pane(their), Branch::Pane(our)) => {
                found.pages[their] = self.pages[our];
                true
            }
            (Branch::Divider(their), Branch::Divider(our)) => {
                found.weights[their] = self.weights[our];
                let (their, our) = (preset[their], self.nodes[our]);
                their.axis == our.axis
                    && self.matches(preset, their.first, our.first, found)
                    && self.matches(preset, their.second, our.second, found)
            }
            _ => false,
        }
    }
}

struct Match {
    pages: [TabId; MAX_SPLIT_MEMBERS],
    weights: Weights,
}

/// Writes the arrangement back as the layout that describes it, or as a custom
/// one. A layout that still fits stays.
fn write(group: &SplitGroup, tree: &Tile) -> SplitGroup {
    let mut shape = Shape {
        nodes: [Node::EMPTY; MAX_SPLIT_DIVIDERS],
        dividers: 0,
        weights: [0.5; MAX_SPLIT_DIVIDERS],
        pages: [group.active; MAX_SPLIT_MEMBERS],
        count: 0,
    };
    let root = shape.add(tree);
    let mut next = *group;
    next.count = shape.count;

    // The wide layouts are columns with other sizes. They name a number of
    // columns that a page more or less changes.
    let wide = matches!(
        group.layout,
        SplitLayout::WideLeft | SplitLayout::WideRight | SplitLayout::WideCenter
    );
    let kept = if group.layout == SplitLayout::Custom || (wide && shape.count != group.count) {
        SplitLayout::Columns
    } else {
        group.layout
    };
    for layout in [
        kept,
        SplitLayout::Columns,
        SplitLayout::Rows,
        SplitLayout::Grid,
        SplitLayout::MainLeft,
        SplitLayout::MainRight,
        SplitLayout::MainTop,
        SplitLayout::MainBottom,
    ] {
        let mut found = Match {
            pages: shape.pages,
            weights: [0.5; MAX_SPLIT_DIVIDERS],
        };
        let preset = preset(layout, shape.count);
        if shape.matches(&preset, Branch::Divider(0), root, &mut found) {
            next.layout = layout;
            next.topology = 0;
            next.members = found.pages;
            next.weights = found.weights;
            return next;
        }
    }
    next.layout = SplitLayout::Custom;
    next.topology = encode(&shape.nodes);
    next.members = shape.pages;
    next.weights = shape.weights;
    next
}
