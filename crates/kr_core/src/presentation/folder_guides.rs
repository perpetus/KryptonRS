//! The lines that tie an open folder to its rows in the sidebar.

use crate::model::folder::MAX_FOLDER_DEPTH;
use crate::presentation::folders::folder_row_inset;

/// A tab sits one step inside the deepest folder.
const LEVELS: usize = MAX_FOLDER_DEPTH + 1;

/// One folder's line, as it crosses a row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FolderGuide {
    /// Where the folder's own row starts.
    pub inset: f32,
    /// The folder's last row, which the line turns to instead of passing it.
    pub ends: bool,
}

/// The lines of every folder around one row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FolderGuides {
    depth: usize,
    /// Whether the folder at each depth has more rows of its own below.
    passing: [bool; LEVELS],
}

impl FolderGuides {
    /// The lines from the outermost folder in.
    pub fn lines(self) -> impl Iterator<Item = FolderGuide> {
        self.passing
            .into_iter()
            .enumerate()
            .take(self.depth)
            .filter(move |&(folder, passing)| passing || folder + 1 == self.depth)
            .map(|(folder, passing)| FolderGuide {
                inset: folder_row_inset(folder),
                ends: !passing,
            })
    }
}

/// Finds the lines of the rows at `depths`, listed from top to bottom. A row
/// outside every folder has the depth 0.
pub fn fill_folder_guides(
    guides: &mut Vec<FolderGuides>,
    depths: impl DoubleEndedIterator<Item = usize>,
) {
    guides.clear();
    let mut below = [false; LEVELS];
    guides.extend(depths.rev().map(|depth| {
        for passing in below.iter_mut().skip(depth) {
            *passing = false;
        }
        let row = FolderGuides {
            depth,
            passing: below,
        };
        if let Some(own) = depth
            .checked_sub(1)
            .and_then(|folder| below.get_mut(folder))
        {
            *own = true;
        }
        row
    }));
    guides.reverse();
}
