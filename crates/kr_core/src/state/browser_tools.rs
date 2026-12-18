use std::collections::HashMap;

use crate::core::{
    ids::{PermissionId, TaskId},
    result::{Error, ErrorCode, Result},
};
use crate::model::browser_tools::{
    BrowserTask, PermissionPrompt, PermissionSetting, SitePermission, TaskCategory, TaskColumn,
    TaskFilter,
};

/// Preserves the browser's ASCII-insensitive substring matching.
#[must_use]
pub fn tool_search_matches(text: &str, query: &str) -> bool {
    query.is_empty()
        || text
            .as_bytes()
            .windows(query.len())
            .any(|part| part.eq_ignore_ascii_case(query.as_bytes()))
}

/// Checks the filter and both searchable columns.
#[must_use]
pub fn task_visible(task: &BrowserTask, filter: TaskFilter, search: &str) -> bool {
    let category_matches = match filter {
        TaskFilter::TabsAndExtensions => task.category != TaskCategory::Browser,
        TaskFilter::Browser => task.category == TaskCategory::Browser,
        TaskFilter::All => true,
    };
    category_matches
        && (tool_search_matches(&task.title, search) || tool_search_matches(&task.profile, search))
}

/// Permission edits must be one of the host-advertised settings.
#[must_use]
pub fn permission_setting_allowed(item: &SitePermission, setting: PermissionSetting) -> bool {
    item.allowed_settings.has(setting)
}

/// Browser tasks with a separately revisioned selection and filter.
#[derive(Debug)]
pub struct TasksState {
    entries: Vec<BrowserTask>,
    index: HashMap<TaskId, usize>,
    selected: Vec<TaskId>,
    search: String,
    filter: TaskFilter,
    sort: TaskColumn,
    ascending: bool,
    pub open: bool,
    pub can_end: bool,
    pub can_activate: bool,
    pub error: String,
    pub revision: u64,
    pub serial: u32,
}

impl Default for TasksState {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            index: HashMap::new(),
            selected: Vec::new(),
            search: String::new(),
            filter: TaskFilter::default(),
            sort: TaskColumn::default(),
            ascending: true,
            open: false,
            can_end: false,
            can_activate: false,
            error: String::new(),
            revision: 0,
            serial: 0,
        }
    }
}

impl TasksState {
    /// Browser tasks in publication order.
    #[must_use]
    pub fn entries(&self) -> &[BrowserTask] {
        &self.entries
    }

    /// Current selection in stable ID order.
    #[must_use]
    pub fn selected(&self) -> &[TaskId] {
        &self.selected
    }

    /// Current task search query.
    #[must_use]
    pub fn search(&self) -> &str {
        &self.search
    }

    /// Current category filter.
    #[must_use]
    pub const fn filter(&self) -> TaskFilter {
        self.filter
    }

    /// Requested sort column and whether it is ascending.
    #[must_use]
    pub const fn sort_order(&self) -> (TaskColumn, bool) {
        (self.sort, self.ascending)
    }

    /// Reads a task through its index.
    #[must_use]
    pub fn find(&self, id: TaskId) -> Option<&BrowserTask> {
        self.index
            .get(&id)
            .and_then(|&index| self.entries.get(index))
    }

    /// Applies a browser update and removes any selection it invalidates.
    #[expect(
        clippy::indexing_slicing,
        reason = "The ID index and entries are maintained together and refer to the same snapshot"
    )]
    pub fn upsert(&mut self, task: BrowserTask) -> Result {
        if task
            .cpu_percent
            .is_some_and(|cpu| !cpu.is_finite() || cpu < -1.0)
        {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Invalid browser task",
            ));
        }
        let id = task.id;
        if !task_visible(&task, self.filter, &self.search) {
            self.selected.retain(|&selected| selected != id);
        }
        if let Some(&index) = self.index.get(&id) {
            self.entries[index] = task;
        } else {
            self.index.insert(id, self.entries.len());
            self.entries.push(task);
        }
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    /// Removes an entry and repairs the order-preserving index.
    pub fn remove(&mut self, id: TaskId) -> Result {
        let index = self
            .index
            .remove(&id)
            .ok_or_else(|| Error::new(ErrorCode::NotFound, "Unknown task"))?;
        self.entries.remove(index);
        for (position, entry) in self.entries.iter().enumerate().skip(index) {
            self.index.insert(entry.id, position);
        }
        self.selected.retain(|&selected| selected != id);
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    /// Opens a new task panel interaction.
    pub fn open(&mut self) {
        self.open = true;
        self.serial = self.serial.wrapping_add(1);
        self.revision = self.revision.wrapping_add(1);
        self.error.clear();
    }

    /// Closes the task panel and clears its selection.
    pub fn close(&mut self) {
        self.open = false;
        self.selected.clear();
        self.revision = self.revision.wrapping_add(1);
    }

    /// Selects only matching tasks, deduplicated by ID.
    #[expect(
        clippy::indexing_slicing,
        reason = "The ID index and entries are maintained together and refer to the same snapshot"
    )]
    pub fn select(&mut self, ids: &[TaskId]) {
        self.selected.clear();
        let entries = &self.entries;
        let index = &self.index;
        self.selected.extend(ids.iter().copied().filter(|id| {
            index.get(id).is_some_and(|&position| {
                task_visible(&entries[position], self.filter, &self.search)
            })
        }));
        self.selected.sort_unstable();
        self.selected.dedup();
        self.revision = self.revision.wrapping_add(1);
    }

    /// Whether the entire selection is still visible and eligible for ending.
    #[must_use]
    pub fn can_end_selection(&self) -> bool {
        self.can_end
            && !self.selected.is_empty()
            && self.selected.iter().all(|&id| {
                self.find(id).is_some_and(|task| {
                    task.can_end && task_visible(task, self.filter, &self.search)
                })
            })
    }

    /// Changes the search and clears the current selection.
    pub fn set_search(&mut self, search: String) {
        self.search = search;
        self.selected.clear();
        self.revision = self.revision.wrapping_add(1);
    }

    /// Changes the category filter and clears the current selection.
    pub fn set_filter(&mut self, filter: TaskFilter) {
        self.filter = filter;
        self.selected.clear();
        self.revision = self.revision.wrapping_add(1);
    }

    /// Repeated sorting on the same column reverses the direction.
    pub fn sort_by(&mut self, column: TaskColumn) {
        self.ascending = if self.sort == column {
            !self.ascending
        } else {
            column == TaskColumn::Name
        };
        self.sort = column;
        self.revision = self.revision.wrapping_add(1);
    }
}

/// Site permission data, local panel state and browser prompt state.
#[derive(Debug, Default)]
pub struct PermissionsState {
    entries: Vec<SitePermission>,
    index: HashMap<PermissionId, usize>,
    prompt: Option<PermissionPrompt>,
    pub open: bool,
    pub search: String,
    pub origin: String,
    pub error: String,
    pub can_edit: bool,
    pub can_reset: bool,
    pub revision: u64,
    pub prompt_revision: u64,
    pub serial: u32,
}

impl PermissionsState {
    /// Site permissions in publication order.
    #[must_use]
    pub fn entries(&self) -> &[SitePermission] {
        &self.entries
    }

    /// Current browser prompt awaiting a response.
    #[must_use]
    pub const fn prompt(&self) -> Option<&PermissionPrompt> {
        self.prompt.as_ref()
    }

    /// Finds the authoritative record for a permission.
    #[must_use]
    pub fn find(&self, id: PermissionId) -> Option<&SitePermission> {
        self.index
            .get(&id)
            .and_then(|&index| self.entries.get(index))
    }

    /// Updates a permission after validating its origin and editable choices.
    #[expect(
        clippy::indexing_slicing,
        reason = "The ID index and entries are maintained together and refer to the same snapshot"
    )]
    pub fn upsert(&mut self, item: SitePermission) -> Result {
        if item.origin.is_empty()
            || (!item.managed && item.allowed_settings.bits().trailing_zeros() >= 5)
        {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Invalid site permission",
            ));
        }
        if let Some(&index) = self.index.get(&item.id) {
            self.entries[index] = item;
        } else {
            self.index.insert(item.id, self.entries.len());
            self.entries.push(item);
        }
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    /// Removes a permission and repairs the order-preserving index.
    pub fn remove(&mut self, id: PermissionId) -> Result {
        let index = self
            .index
            .remove(&id)
            .ok_or_else(|| Error::new(ErrorCode::NotFound, "Unknown permission"))?;
        self.entries.remove(index);
        for (position, entry) in self.entries.iter().enumerate().skip(index) {
            self.index.insert(entry.id, position);
        }
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    /// Stores a prompt only when all requests and its anchor are valid.
    pub fn set_prompt(&mut self, prompt: PermissionPrompt) -> Result {
        let rect = prompt.anchor;
        if prompt.id == 0
            || prompt.origin.is_empty()
            || !(1..=16).contains(&prompt.requests.len())
            || !(prompt.allow_once || prompt.allow_always)
            || ![rect.x, rect.y, rect.width, rect.height]
                .into_iter()
                .all(f32::is_finite)
            || rect.width < 0.0
            || rect.height < 0.0
        {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Invalid permission prompt",
            ));
        }
        if prompt
            .requests
            .iter()
            .any(|request| request.label.is_empty())
        {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Invalid permission request",
            ));
        }
        self.prompt = Some(prompt);
        self.prompt_revision = self.prompt_revision.wrapping_add(1);
        Ok(())
    }

    /// Ignores dismissals for prompts that have already been replaced.
    pub fn dismiss_prompt(&mut self, id: u64) {
        if self.prompt.as_ref().is_some_and(|prompt| prompt.id == id) {
            self.prompt = None;
            self.prompt_revision = self.prompt_revision.wrapping_add(1);
        }
    }

    /// Opens the permissions panel for the requested origin.
    pub fn open(&mut self, origin: String) {
        self.open = true;
        self.origin = origin;
        self.error.clear();
        self.serial = self.serial.wrapping_add(1);
        self.revision = self.revision.wrapping_add(1);
    }

    /// Closes the permissions panel.
    pub fn close(&mut self) {
        self.open = false;
        self.revision = self.revision.wrapping_add(1);
    }

    /// Updates the permission search query.
    pub fn set_search(&mut self, search: String) {
        self.search = search;
        self.revision = self.revision.wrapping_add(1);
    }
}
