//! One-shot Windows Share registration on the host frame.

use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicBool, Ordering},
};

use windows::{
    ApplicationModel::DataTransfer::{DataRequestedEventArgs, DataTransferManager},
    Foundation::{TypedEventHandler, Uri},
    Win32::{Foundation::HWND, UI::Shell::IDataTransferManagerInterop},
    core::{HSTRING, factory},
};

/// Keeps an active request alive until it is used, superseded, or torn down.
pub struct PageShare {
    manager: DataTransferManager,
    token: i64,
    pending: Arc<AtomicBool>,
}

impl PageShare {
    /// Whether the current Windows session supports the Share surface.
    #[must_use]
    pub fn is_supported() -> bool {
        DataTransferManager::IsSupported().unwrap_or(false)
    }

    /// Opens Windows Share for a live top-level frame owned by this UI thread.
    pub fn show(frame: HWND, url: &str, title: &str) -> windows::core::Result<Self> {
        let interop = factory::<DataTransferManager, IDataTransferManagerInterop>()?;
        // SAFETY: The embedding owner supplies a live top-level HWND on this STA.
        let manager: DataTransferManager = unsafe { interop.GetForWindow(frame) }?;
        let url = HSTRING::from(url);
        let title = if title.is_empty() {
            url.clone()
        } else {
            HSTRING::from(title)
        };
        let uri = Uri::CreateUri(&url)?;
        let registration = Arc::new(OnceLock::new());
        let pending = Arc::new(AtomicBool::new(true));
        let requested = Arc::clone(&pending);
        let handler_registration = Arc::clone(&registration);
        let handler = TypedEventHandler::<DataTransferManager, DataRequestedEventArgs>::new(
            move |sender, event| {
                if !requested.swap(false, Ordering::AcqRel) {
                    return Ok(());
                }
                let result = if let Some(args) = event.as_ref() {
                    write_package(args, &title, &url, &uri)
                } else {
                    Ok(())
                };
                if let (Some(sender), Some(&token)) = (sender.as_ref(), handler_registration.get())
                {
                    let _revoked = sender.RemoveDataRequested(token);
                }
                result
            },
        );
        let token = manager.DataRequested(&handler)?;
        let _recorded = registration.set(token);
        let share = Self {
            manager,
            token,
            pending,
        };
        // SAFETY: Uses the same live, STA-owned top-level HWND as GetForWindow.
        unsafe { interop.ShowShareUIForWindow(frame) }?;
        Ok(share)
    }
}

impl Drop for PageShare {
    fn drop(&mut self) {
        if self.pending.swap(false, Ordering::AcqRel) {
            let _revoked = self.manager.RemoveDataRequested(self.token);
        }
    }
}

fn write_package(
    args: &DataRequestedEventArgs,
    title: &HSTRING,
    url: &HSTRING,
    uri: &Uri,
) -> windows::core::Result<()> {
    let package = args.Request()?.Data()?;
    package.Properties()?.SetTitle(title)?;
    package.SetWebLink(uri)?;
    package.SetText(url)
}
