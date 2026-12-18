//! Visible context-menu rows and compact separator normalization.

use crate::model::menu::{MenuItem, MenuItemType};

/// Append the retained rows in their original order and report whether more
/// actions were collapsed. Preserve fully expanded separator order when no
/// explicit filter was applied.
#[must_use]
pub fn append_context_menu_rows<'a>(
    items: &'a [MenuItem],
    full: bool,
    mut append: impl FnMut(&'a MenuItem),
    skip: impl Fn(&MenuItem) -> bool,
) -> bool {
    let compact = !full
        && items
            .iter()
            .any(|item| item.more && item.is_visible() && !skip(item));
    let normalize = compact || items.iter().any(&skip);
    let mut separator = None;
    let mut has_action = false;
    for item in items {
        if !item.is_visible() || skip(item) || (compact && item.more) {
            continue;
        }
        if normalize && item.kind == MenuItemType::Separator {
            if has_action && separator.is_none() {
                separator = Some(item);
            }
            continue;
        }
        if let Some(separator) = separator.take() {
            append(separator);
        }
        append(item);
        has_action = true;
    }
    compact
}
