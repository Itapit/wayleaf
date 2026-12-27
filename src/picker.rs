//! Native folder picker for Windows File Explorer.
//!
//! Opens a single `IFileOpenDialog` (`FOS_PICKFOLDERS`) on a dedicated STA
//! thread owned by an invisible topmost window so it appears in front of the
//! browser. Cancelling changes nothing, and a second request while one is
//! already open returns `Picked::Busy` rather than opening a second window.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Result;

static OPEN: AtomicBool = AtomicBool::new(false);

/// Whether this computer has a native folder window.
pub fn supported() -> bool {
    cfg!(windows)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Picked {
    Folder(PathBuf),
    Cancelled,
    Busy,
    Unsupported,
}

/// Ensures at most one folder window is open at a time, even on panic.
struct OpenGuard(&'static AtomicBool);

impl OpenGuard {
    fn try_acquire(flag: &'static AtomicBool) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| Self(flag))
    }
}

impl Drop for OpenGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Open the native folder window, starting at `start` when given.
pub fn choose_folder(start: Option<&Path>) -> Result<Picked> {
    if !supported() {
        return Ok(Picked::Unsupported);
    }
    let Some(_guard) = OpenGuard::try_acquire(&OPEN) else {
        return Ok(Picked::Busy);
    };
    pick_os(start)
}

#[cfg(not(windows))]
fn pick_os(_start: Option<&Path>) -> Result<Picked> {
    Ok(Picked::Unsupported)
}

#[cfg(windows)]
fn pick_os(start: Option<&Path>) -> Result<Picked> {
    let start = start.map(Path::to_path_buf);
    // IFileOpenDialog requires a single-threaded COM apartment (STA).
    // Running on a dedicated thread avoids conflicting with Tokio's worker pool.
    let handle = std::thread::Builder::new()
        .name("folder-picker".into())
        .spawn(move || pick_windows(start.as_deref()))?;
    match handle.join() {
        Ok(res) => res,
        Err(_) => anyhow::bail!("The folder window closed unexpectedly"),
    }
}

#[cfg(windows)]
fn pick_windows(start: Option<&Path>) -> Result<Picked> {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};

    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows::Win32::UI::Shell::{
        FileOpenDialog, IFileDialog, IShellItem, SHCreateItemFromParsingName, FOS_FORCEFILESYSTEM,
        FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    };

    struct ComGuard;
    impl Drop for ComGuard {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }

    struct WindowGuard(HWND);
    impl Drop for WindowGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = DestroyWindow(self.0);
            }
        }
    }

    struct CoMem(PWSTR);
    impl Drop for CoMem {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CoTaskMemFree(Some(self.0 .0.cast())) };
            }
        }
    }

    fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    }

    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
        let _com = ComGuard;

        // A hidden topmost owner window brings the dialog cleanly in front of
        // the browser without attaching to the browser's window thread.
        let class = wide(std::ffi::OsStr::new("STATIC"));
        let owner = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            PCWSTR(class.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )
        .ok()
        .map(WindowGuard);

        let dialog: IFileDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let options = dialog.GetOptions()?;
        dialog.SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST)?;

        let title = wide(std::ffi::OsStr::new("Choose your photo folder"));
        let _ = dialog.SetTitle(PCWSTR(title.as_ptr()));

        if let Some(dir) = start.filter(|d| d.is_dir()) {
            let path = wide(dir.as_os_str());
            if let Ok(item) =
                SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(path.as_ptr()), None)
            {
                let _ = dialog.SetFolder(&item);
            }
        }

        match dialog.Show(owner.as_ref().map(|w| w.0)) {
            Ok(()) => {}
            Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => return Ok(Picked::Cancelled),
            Err(e) => return Err(e.into()),
        }

        let item = dialog.GetResult()?;
        let raw = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let raw = CoMem(raw);
        let path = PathBuf::from(OsString::from_wide(raw.0.as_wide()));
        Ok(Picked::Folder(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_picker_opens_at_a_time() {
        static TEST_OPEN: AtomicBool = AtomicBool::new(false);
        let first = OpenGuard::try_acquire(&TEST_OPEN);
        assert!(first.is_some());
        assert!(OpenGuard::try_acquire(&TEST_OPEN).is_none());
        drop(first);
        assert!(OpenGuard::try_acquire(&TEST_OPEN).is_some());
    }
}
