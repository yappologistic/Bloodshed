//! Small guards and conversions every other file here leans on.

use crate::{Failure, Result};
use ::windows::Win32::Foundation::{
    CloseHandle, E_ACCESSDENIED, ERROR_ACCESS_DENIED, ERROR_CANCELLED, HANDLE, RPC_E_CHANGED_MODE,
};
use ::windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use ::windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
};
use ::windows::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};
use ::windows::core::{Error, GUID, PCWSTR, PWSTR};
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;

/// UTF-16 with its terminator, alive for as long as the pointer is needed.
pub struct Wide(Vec<u16>);
impl Wide {
    pub fn new(s: impl AsRef<OsStr>) -> Result<Self> {
        let mut units: Vec<u16> = s.as_ref().encode_wide().collect();
        if units.contains(&0) {
            return Err(Failure::Failed("That name contains a character Windows does not allow.".into()));
        }
        units.push(0);
        Ok(Self(units))
    }
    pub fn ptr(&self) -> PCWSTR {
        PCWSTR(self.0.as_ptr())
    }
}

/// Text up to the first NUL.
pub fn text(units: &[u16]) -> String {
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

/// Takes ownership of a string the shell allocated.
pub fn take(p: PWSTR) -> OsString {
    if p.is_null() {
        return OsString::new();
    }
    // SAFETY: callers pass a NUL-terminated string allocated with CoTaskMemAlloc, and only once.
    unsafe {
        let s = OsString::from_wide(p.as_wide());
        CoTaskMemFree(Some(p.as_ptr().cast()));
        s
    }
}

pub fn failed(what: &str, e: &Error) -> Failure {
    let code = e.code();
    if code == E_ACCESSDENIED || code == ERROR_ACCESS_DENIED.to_hresult() {
        return Failure::Permission(format!("{what}: Windows denied access."));
    }
    if code == ERROR_CANCELLED.to_hresult() {
        return Failure::Failed(format!("{what}: cancelled."));
    }
    let reason = e.message();
    let reason = reason.trim().trim_end_matches('.');
    if reason.is_empty() {
        Failure::Failed(format!("{what}: error {:#010x}.", code.0))
    } else {
        Failure::Failed(format!("{what}: {reason}."))
    }
}

/// Closes a kernel handle.
pub struct Handle(pub HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the guard owns the handle; closing an invalid one only returns an error.
        unsafe {
            _ = CloseHandle(self.0);
        }
    }
}
// SAFETY: kernel handles belong to the process, not to a thread.
unsafe impl Send for Handle {}

/// COM for the length of a call. A thread that already chose another model keeps it.
pub struct Com {
    ours: bool,
}
impl Com {
    pub fn enter() -> Self {
        // SAFETY: balanced by `CoUninitialize` in `drop` when this call took a reference.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        Self { ours: hr != RPC_E_CHANGED_MODE && hr.is_ok() }
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: pairs with the successful call in `enter`, on the same thread.
        if self.ours {
            unsafe { CoUninitialize() }
        }
    }
}

/// Makes every coordinate on this thread a physical pixel, whatever the process declared.
pub struct Pixels(DPI_AWARENESS_CONTEXT);
impl Pixels {
    pub fn enter() -> Self {
        // SAFETY: a predefined context; the previous one is put back in `drop`.
        Self(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}
impl Drop for Pixels {
    fn drop(&mut self) {
        // SAFETY: the value came from the same function on this thread.
        if !self.0.0.is_null() {
            unsafe {
                SetThreadDpiAwarenessContext(self.0);
            }
        }
    }
}

pub fn folder(id: &GUID) -> Option<PathBuf> {
    // SAFETY: `id` is a known folder id; the returned string is freed by `take`.
    let path = take(unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }.ok()?);
    (!path.is_empty()).then(|| path.into())
}

/// Seconds since 1970, or zero when the file cannot say.
pub fn modified(path: &std::path::Path) -> u64 {
    let time = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    time.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())
}

/// Polls until `done` holds or the time is up.
pub fn wait(ms: u64, mut done: impl FnMut() -> bool) -> bool {
    let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    loop {
        if done() {
            return true;
        }
        if std::time::Instant::now() >= end {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_stops_at_the_terminator() {
        assert_eq!(text(&[0x42, 0xE9, 0xD83E, 0xDE78, 0, 0x41]), "B\u{e9}\u{1fa78}");
        assert_eq!(text(&[0x41, 0x42]), "AB");
    }

    #[test]
    fn a_nul_inside_a_name_is_refused() {
        assert!(Wide::new("a\0b").is_err());
        assert_eq!(Wide::new("ab").unwrap().0, [97, 98, 0]);
    }

    #[test]
    fn known_folders_resolve() {
        use ::windows::Win32::UI::Shell::FOLDERID_LocalAppData;
        assert!(folder(&FOLDERID_LocalAppData).unwrap().is_absolute());
    }
}
