use crate::{
    core::{
        ids::{PermissionId, TaskId},
        result::Result,
    },
    model::browser_tools::{BrowserTask, PermissionPrompt, SitePermission},
    state::store::{Changes, Dirty, MenuUpdate, Store, change},
};

impl Store {
    /// Publishes an individual browser task and its last resource sample.
    pub fn upsert_task(&mut self, task: BrowserTask) -> Result<Changes> {
        self.tasks.upsert(task)?;
        Ok(Dirty::BrowserTools.into())
    }

    /// Removes an individual browser task and any selection of it.
    pub fn remove_task(&mut self, id: TaskId) -> Result<Changes> {
        self.tasks.remove(id)?;
        Ok(Dirty::BrowserTools.into())
    }

    /// Publishes one site's permission.
    pub fn upsert_site_permission(&mut self, item: SitePermission) -> Result<Changes> {
        let fill_origin = self.permissions.open && self.permissions.origin.is_empty();
        if fill_origin {
            self.permissions.origin.clone_from(&item.origin);
        }
        self.permissions.upsert(item)?;
        Ok(Dirty::BrowserTools.into())
    }

    /// Removes one site permission.
    pub fn remove_site_permission(&mut self, id: PermissionId) -> Result<Changes> {
        self.permissions.remove(id)?;
        Ok(Dirty::BrowserTools.into())
    }

    /// Publishes an active site permission prompt and dismisses menus/address state
    /// (`browser_tools_controller.cpp:217-236`).
    pub fn show_permission_prompt(&mut self, prompt: PermissionPrompt) -> Result<MenuUpdate> {
        self.permissions.set_prompt(prompt)?;
        let closed = self.menus.retire();
        let changes = Changes::from(Dirty::BrowserTools)
            | self.close_address()
            | self.dismiss_switcher()
            | self.dismiss_preview();
        Ok(MenuUpdate {
            changes,
            closed,
            ..MenuUpdate::default()
        })
    }

    /// Dismisses one matching browser permission prompt.
    #[must_use]
    pub fn dismiss_permission_prompt(&mut self, id: u64) -> Changes {
        let revision = self.permissions.prompt_revision;
        self.permissions.dismiss_prompt(id);
        change(
            Dirty::BrowserTools,
            self.permissions.prompt_revision != revision,
        )
    }

    /// Opens the Task Manager tool window.
    #[must_use]
    pub fn open_task_manager(&mut self) -> Changes {
        self.tasks.open();
        Dirty::BrowserTools.into()
    }

    /// Closes the Task Manager tool window and clears its selection.
    #[must_use]
    pub fn close_task_manager(&mut self) -> Changes {
        let was_open = self.tasks.open;
        self.tasks.close();
        change(Dirty::BrowserTools, was_open)
    }

    /// Updates the Task Manager search query.
    #[must_use]
    pub fn set_task_search(&mut self, query: String) -> Changes {
        if self.tasks.search() == query {
            return Changes::EMPTY;
        }
        self.tasks.set_search(query);
        Dirty::BrowserTools.into()
    }

    /// Updates the Task Manager category filter.
    #[must_use]
    pub fn set_task_filter(&mut self, filter: crate::model::browser_tools::TaskFilter) -> Changes {
        if self.tasks.filter() == filter {
            return Changes::EMPTY;
        }
        self.tasks.set_filter(filter);
        Dirty::BrowserTools.into()
    }

    /// Sorts Task Manager rows by `column` (toggles ascending/descending on repeat).
    #[must_use]
    pub fn sort_tasks(&mut self, column: crate::model::browser_tools::TaskColumn) -> Changes {
        self.tasks.sort_by(column);
        Dirty::BrowserTools.into()
    }

    /// Replaces the Task Manager selected IDs (filtering to visible entries).
    #[must_use]
    pub fn select_tasks(&mut self, ids: &[TaskId]) -> Changes {
        self.tasks.select(ids);
        Dirty::BrowserTools.into()
    }

    /// Stores a Task Manager error message (empty clears it).
    #[must_use]
    pub fn set_task_error(&mut self, error: String) -> Changes {
        if self.tasks.error == error {
            return Changes::EMPTY;
        }
        self.tasks.error = error;
        self.tasks.revision = self.tasks.revision.wrapping_add(1);
        Dirty::BrowserTools.into()
    }

    /// Opens the Site Permissions tool window for `origin` (empty shows all).
    #[must_use]
    pub fn open_site_permissions(&mut self, origin: String) -> Changes {
        self.permissions.open(origin);
        Dirty::BrowserTools.into()
    }

    /// Closes the Site Permissions tool window.
    #[must_use]
    pub fn close_site_permissions(&mut self) -> Changes {
        let was_open = self.permissions.open;
        self.permissions.close();
        change(Dirty::BrowserTools, was_open)
    }

    /// Updates the Site Permissions search query.
    #[must_use]
    pub fn set_permission_search(&mut self, query: String) -> Changes {
        if self.permissions.search == query {
            return Changes::EMPTY;
        }
        self.permissions.set_search(query);
        Dirty::BrowserTools.into()
    }

    /// Stores a Site Permissions error message (empty clears it).
    #[must_use]
    pub fn set_permission_error(&mut self, error: String) -> Changes {
        if self.permissions.error == error {
            return Changes::EMPTY;
        }
        self.permissions.error = error;
        self.permissions.revision = self.permissions.revision.wrapping_add(1);
        Dirty::BrowserTools.into()
    }
}
