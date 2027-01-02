//! How far connecting a provider is, in words.

use gpui::SharedString;
use kr_core::model::agent::{AgentProvider, AgentProviderFlag, AgentSetup, SetupProblem};
use kr_i18n::t;

use crate::byte_size::format_bytes;

/// What connecting `provider` is at, or why it failed. Nothing before that.
pub(crate) fn setup_text(provider: &AgentProvider) -> Option<SharedString> {
    let name = provider.name.as_str();
    Some(match provider.setup {
        AgentSetup::None => return None,
        AgentSetup::Downloading(Some(progress)) => {
            t!(
                "assistant-setup-downloading-percent",
                name = name,
                progress = progress
            )
        }
        AgentSetup::Downloading(None) => t!("assistant-setup-downloading", name = name),
        AgentSetup::Unpacking => t!("assistant-setup-unpacking", name = name),
        AgentSetup::SigningIn => t!("assistant-setup-signing-in", name = name),
        AgentSetup::Failed(problem) => match problem {
            SetupProblem::Other if provider.status.is_empty() => {
                t!("assistant-problem-other", name = name)
            }
            SetupProblem::Other => t!(
                "assistant-problem-reason",
                name = name,
                reason = provider.status.as_str()
            ),
            SetupProblem::Offline => t!("assistant-problem-offline", name = name),
            SetupProblem::NoSpace => t!("assistant-problem-no-space", name = name),
            SetupProblem::NotVerified => t!("assistant-problem-not-verified", name = name),
            SetupProblem::TimedOut => t!("assistant-problem-timed-out", name = name),
            SetupProblem::NotEligible => t!("assistant-problem-not-eligible", name = name),
        },
    })
}

/// Whether the provider's program is installed and runs outside Krypton's
/// sandbox, so the user has to know about it.
pub(crate) fn runs_open(provider: &AgentProvider) -> bool {
    provider.flags.has(AgentProviderFlag::Installed)
        && !provider.flags.has(AgentProviderFlag::Sandboxed)
}

/// What to know before connecting `provider`: a download, or what the browser
/// says about it.
pub(crate) fn provider_note(provider: &AgentProvider) -> SharedString {
    let download = provider.download_bytes;
    if download > 0 && !provider.flags.has(AgentProviderFlag::Installed) {
        let size = format_bytes(download);
        t!("assistant-download-size", size = size.as_str())
    } else if runs_open(provider) && provider.flags.has(AgentProviderFlag::SignedIn) {
        t!("assistant-provider-open")
    } else if provider.status.is_empty() {
        provider.detail.clone().into()
    } else {
        provider.status.clone().into()
    }
}
