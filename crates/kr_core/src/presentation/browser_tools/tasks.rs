//! Filter and sort the task manager without formatting metrics in its hot path.

use std::cmp::Ordering;

use crate::core::ids::{ImageId, TaskId};
use crate::model::{
    browser_tools::{BrowserTask, TaskCategory, TaskColumn, TaskFilter},
    ui_text::browser_tools::BrowserToolsText,
};
use crate::state::browser_tools::{TasksState, task_visible};

/// Columns and filters in the source toolbar order.
pub const TASK_COLUMNS: [TaskColumn; 5] = [
    TaskColumn::Name,
    TaskColumn::Memory,
    TaskColumn::Cpu,
    TaskColumn::Network,
    TaskColumn::Process,
];

/// Category choices in the source toolbar order.
pub const TASK_FILTERS: [TaskFilter; 3] = [
    TaskFilter::TabsAndExtensions,
    TaskFilter::Browser,
    TaskFilter::All,
];

/// Units selected at the same binary thresholds for memory and network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScaledUnit {
    Kibibyte,
    Mebibyte,
}

impl ScaledUnit {
    /// The translated abbreviation used by the metric formatter.
    #[must_use]
    pub const fn text(self) -> BrowserToolsText {
        match self {
            Self::Kibibyte => BrowserToolsText::Kibibyte,
            Self::Mebibyte => BrowserToolsText::Mebibyte,
        }
    }
}

/// Sub-KiB values retain the exact byte count. Scaled values display one decimal place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ByteAmount {
    Bytes(u64),
    Scaled { amount: f64, unit: ScaledUnit },
}

impl ByteAmount {
    fn from_bytes(bytes: u64) -> Self {
        const KIB: u64 = 1024;
        const MIB: u64 = KIB * KIB;
        if bytes >= MIB {
            Self::Scaled {
                amount: bytes as f64 / MIB as f64,
                unit: ScaledUnit::Mebibyte,
            }
        } else if bytes >= KIB {
            Self::Scaled {
                amount: bytes as f64 / KIB as f64,
                unit: ScaledUnit::Kibibyte,
            }
        } else {
            Self::Bytes(bytes)
        }
    }
}

/// A browser task's display data. Numeric values are handed to the view formatter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TaskRow<'a> {
    pub id: TaskId,
    pub title: &'a str,
    pub profile: &'a str,
    pub memory: ByteAmount,
    /// The view formats a present CPU sample to one decimal place.
    pub cpu_percent: Option<f64>,
    pub network: ByteAmount,
    pub process_id: u32,
    pub icon: Option<ImageId>,
    pub category: TaskCategory,
    pub selected: bool,
}

/// Task count and an optional profile shared by every visible row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskStatus<'a> {
    pub visible: usize,
    pub total: usize,
    pub profile: Option<&'a str>,
}

impl TaskStatus<'_> {
    /// Select the status message based on whether a profile name can be shown.
    #[must_use]
    pub const fn text(self) -> BrowserToolsText {
        if self.profile.is_some() {
            BrowserToolsText::TaskStatusWithProfile
        } else {
            BrowserToolsText::TaskStatus
        }
    }
}

/// Reusable order buffer, refreshed on the task state's revision.
#[derive(Debug, Default)]
pub struct TaskRows {
    order: Vec<TaskRowData>,
    common_profile: Option<usize>,
}

#[derive(Debug)]
struct TaskRowData {
    index: usize,
    memory: ByteAmount,
    network: ByteAmount,
    cpu_percent: Option<f64>,
    selected: bool,
}

impl TaskRowData {
    fn item<'a>(&self, state: &'a TasksState) -> Option<TaskRow<'a>> {
        let task = state.entries().get(self.index)?;
        Some(TaskRow {
            id: task.id,
            title: &task.title,
            profile: &task.profile,
            memory: self.memory,
            cpu_percent: self.cpu_percent,
            network: self.network,
            process_id: task.process_id,
            icon: task.icon,
            category: task.category,
            selected: self.selected,
        })
    }
}

impl TaskRows {
    /// Refresh the snapshot when the source, filter, sort or task state changes.
    #[expect(
        clippy::indexing_slicing,
        reason = "The row order is built from this exact snapshot before the sort"
    )]
    pub fn rebuild(&mut self, state: &TasksState) {
        let tasks = state.entries();
        let search = state.search();
        let filter = state.filter();
        let (sort, ascending) = state.sort_order();
        self.order.clear();
        self.order.extend(
            tasks
                .iter()
                .enumerate()
                .filter(|(_, task)| task_visible(task, filter, search))
                .map(|(index, task)| TaskRowData {
                    index,
                    memory: ByteAmount::from_bytes(task.memory_bytes),
                    network: ByteAmount::from_bytes(task.network_bytes_per_second),
                    cpu_percent: task.cpu_percent.filter(|&value| value >= 0.0),
                    selected: state.selected().binary_search(&task.id).is_ok(),
                }),
        );
        self.order.sort_unstable_by(|a, b| {
            let (a, b) = (&tasks[a.index], &tasks[b.index]);
            let order = compare_tasks(a, b, sort);
            // Stable IDs break ties in the same direction regardless of sort order.
            if order.is_eq() {
                a.id.cmp(&b.id)
            } else if ascending {
                order
            } else {
                order.reverse()
            }
        });
        self.common_profile = self.order.first().map(|row| row.index).filter(|&first| {
            let profile = &tasks[first].profile;
            !profile.is_empty()
                && self
                    .order
                    .iter()
                    .all(|row| tasks[row.index].profile == *profile)
        });
    }

    /// The task summary for this snapshot.
    #[must_use]
    pub fn status<'a>(&self, state: &'a TasksState) -> TaskStatus<'a> {
        TaskStatus {
            visible: self.order.len(),
            total: state.entries().len(),
            profile: self
                .common_profile
                .and_then(|index| state.entries().get(index))
                .map(|task| task.profile.as_str()),
        }
    }

    /// Borrow one row by its visible position.
    #[must_use]
    pub fn row_at<'a>(&self, state: &'a TasksState, position: usize) -> Option<TaskRow<'a>> {
        self.order.get(position)?.item(state)
    }

    /// Borrow the current ordered rows.
    pub fn rows<'a>(&'a self, state: &'a TasksState) -> impl Iterator<Item = TaskRow<'a>> {
        self.order.iter().filter_map(|row| row.item(state))
    }
}

fn compare_tasks(a: &BrowserTask, b: &BrowserTask, sort: TaskColumn) -> Ordering {
    match sort {
        TaskColumn::Name => a.title.cmp(&b.title),
        TaskColumn::Memory => a.memory_bytes.cmp(&b.memory_bytes),
        TaskColumn::Cpu => a
            .cpu_percent
            .unwrap_or(-1.0)
            .partial_cmp(&b.cpu_percent.unwrap_or(-1.0))
            .unwrap_or(Ordering::Equal),
        TaskColumn::Network => a.network_bytes_per_second.cmp(&b.network_bytes_per_second),
        TaskColumn::Process => a.process_id.cmp(&b.process_id),
    }
}
