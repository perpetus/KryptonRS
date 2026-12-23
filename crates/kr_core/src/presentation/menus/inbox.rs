//! The options menu of the inbox preview, built from the open preview.

use crate::model::{
    inbox::{InboxCommand, InboxPreview},
    menu::{IconRole, MenuIcon, MenuItem, MenuItemType, MenuTree},
};

// The browser never sees these rows; they count down from -1.
const REFRESH: i32 = -1;
const OPEN: i32 = -2;
const TURN_OFF: i32 = -3;
const ACCOUNTS: i32 = -4;
const UPDATED: i32 = -5;
const FIRST_ACCOUNT: i32 = -100;

const ACCOUNTS_LEVEL: usize = 1;

/// Localized row labels.
#[derive(Clone, Debug, Default)]
pub struct InboxMenuLabels {
    /// When the mail was last read, if it was.
    pub updated: Option<String>,
    pub refresh: String,
    pub open: String,
    pub account: String,
    pub turn_off: String,
}

/// Builds the menu. Accounts appear when there is a choice.
#[must_use]
pub fn inbox_menu(preview: &InboxPreview, labels: InboxMenuLabels) -> MenuTree {
    let mut root = Vec::new();
    if let Some(updated) = labels.updated {
        root.push(MenuItem {
            enabled: false,
            ..row(UPDATED, updated, None)
        });
        root.push(MenuItem {
            kind: MenuItemType::Separator,
            ..MenuItem::default()
        });
    }
    root.push(row(REFRESH, labels.refresh, Some("reload")));
    root.push(row(OPEN, labels.open, Some("mail")));
    let mut menus = Vec::new();
    if preview.accounts.len() > 1 {
        root.push(MenuItem {
            kind: MenuItemType::Submenu,
            submenu: Some(ACCOUNTS_LEVEL),
            ..row(ACCOUNTS, labels.account, Some("person"))
        });
        let mut command_id = FIRST_ACCOUNT;
        menus.push(
            preview
                .accounts
                .iter()
                .map(|account| {
                    let item = MenuItem {
                        kind: MenuItemType::Radio,
                        checked: account.selected,
                        ..row(command_id, account.email.clone(), None)
                    };
                    command_id -= 1;
                    item
                })
                .collect(),
        );
    }
    root.push(MenuItem {
        kind: MenuItemType::Separator,
        ..MenuItem::default()
    });
    root.push(row(TURN_OFF, labels.turn_off, Some("dismiss")));
    menus.insert(0, root);
    MenuTree {
        menus,
        ..MenuTree::default()
    }
}

/// Resolves a chosen row against the preview the menu was built from.
#[must_use]
pub fn inbox_menu_command(command_id: i32, preview: &InboxPreview) -> Option<InboxCommand> {
    match command_id {
        REFRESH => Some(InboxCommand::Refresh),
        OPEN => Some(InboxCommand::OpenInbox),
        TURN_OFF => Some(InboxCommand::Disable),
        _ => {
            let index = usize::try_from(FIRST_ACCOUNT.checked_sub(command_id)?).ok()?;
            let account = preview.accounts.get(index)?;
            Some(InboxCommand::UseAccount(account.id.clone()))
        }
    }
}

fn row(command_id: i32, label: String, icon: Option<&'static str>) -> MenuItem {
    MenuItem {
        command_id,
        label,
        role_icon: icon.map(|role| MenuIcon {
            role: IconRole(role),
            mirror: false,
        }),
        ..MenuItem::default()
    }
}
