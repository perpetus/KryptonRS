//! Outbound `KrBrowser` calls for plugins (`browser_abi.rs` submodule).

#![expect(
    unsafe_code,
    reason = "invokes size-checked C callbacks for the plugins' folder and drafts"
)]

use std::{ffi::c_void, mem::size_of, path::PathBuf, ptr::null};

use gpui::App;
use kr_abi_types::{
    self as abi, KrBrowser, KrPluginDraftReport, KrPluginDraftState, KrPluginProblem, KrStr,
};
use kr_shell::{DraftDecision, DraftResult};

use crate::{
    abi_input::{Record, field, owned},
    reentrancy::{host_call, host_call_without_app},
};

use super::{BrowserCallbacks, borrow_str};

type Folder = unsafe extern "C" fn(*mut c_void) -> KrStr;
type OpenFolder = unsafe extern "C" fn(*mut c_void);
type Report = unsafe extern "C" fn(*mut c_void, *const KrPluginDraftReport);

#[derive(Default)]
pub(super) struct PluginCalls {
    folder: Option<Folder>,
    open: Option<OpenFolder>,
    report: Option<Report>,
}

impl PluginCalls {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self {
            folder: field!(record, KrBrowser, plugins_folder).flatten(),
            open: field!(record, KrBrowser, open_plugins_folder).flatten(),
            report: field!(record, KrBrowser, report_plugin_draft).flatten(),
        }
    }
}

impl BrowserCallbacks {
    /// Where this profile's plugins are. Nothing where none may run.
    pub(crate) fn plugins_folder(&self) -> Option<PathBuf> {
        let folder = self.plugins.folder?;
        let path = host_call_without_app(|| {
            // SAFETY: The host keeps its table alive.
            let path = unsafe { folder(self.context) };
            // SAFETY: The text stays valid until the next call into the host,
            // and is copied before that.
            unsafe { owned(path) }
        })?;
        let path = PathBuf::from(path);
        path.is_absolute().then_some(path)
    }

    pub(crate) fn open_plugins_folder(&self, cx: &mut App) {
        if let Some(open) = self.plugins.open {
            // SAFETY: The host keeps its table alive.
            host_call(cx, || unsafe { open(self.context) });
        }
    }

    pub(crate) const fn takes_plugin_drafts(&self) -> bool {
        self.plugins.report.is_some()
    }

    /// Tells the browser how the checks of a draft ended.
    pub(crate) fn report_plugin_check(&self, id: u64, result: &DraftResult, cx: &mut App) {
        let (state, problems) = match result {
            DraftResult::Problems(problems) => (
                abi::KrPluginDraftState_KR_PLUGIN_DRAFT_PROBLEMS,
                problems.as_slice(),
            ),
            DraftResult::WaitingForUser => {
                (abi::KrPluginDraftState_KR_PLUGIN_DRAFT_WAITING, &[][..])
            }
            DraftResult::Unavailable => {
                (abi::KrPluginDraftState_KR_PLUGIN_DRAFT_UNAVAILABLE, &[][..])
            }
        };
        let rows: Vec<KrPluginProblem> = problems
            .iter()
            .map(|problem| KrPluginProblem {
                struct_size: size_of::<KrPluginProblem>(),
                place: borrow_str(&problem.path),
                message: borrow_str(problem.message),
                expected: borrow_str(&problem.expected),
            })
            .collect();
        self.report_plugin(id, state, &rows, cx);
    }

    /// Tells the browser what the user decided about a draft.
    pub(crate) fn report_plugin_decision(&self, id: u64, decision: DraftDecision, cx: &mut App) {
        let state = match decision {
            DraftDecision::Kept => abi::KrPluginDraftState_KR_PLUGIN_DRAFT_KEPT,
            DraftDecision::Declined => abi::KrPluginDraftState_KR_PLUGIN_DRAFT_DECLINED,
            DraftDecision::Reverted => abi::KrPluginDraftState_KR_PLUGIN_DRAFT_REVERTED,
        };
        self.report_plugin(id, state, &[], cx);
    }

    fn report_plugin(
        &self,
        id: u64,
        state: KrPluginDraftState,
        problems: &[KrPluginProblem],
        cx: &mut App,
    ) {
        let Some(report) = self.plugins.report else {
            return;
        };
        let record = KrPluginDraftReport {
            struct_size: size_of::<KrPluginDraftReport>(),
            id,
            state: state.cast_unsigned(),
            problems: if problems.is_empty() {
                null()
            } else {
                problems.as_ptr()
            },
            problem_count: problems.len(),
            problem_size: size_of::<KrPluginProblem>(),
        };
        // SAFETY: The record and its texts outlive the call, and the host
        // copies what it keeps.
        host_call(cx, || unsafe { report(self.context, &raw const record) });
    }
}
