//! Processes: who they are, what they may do to each other, and ending them.

use super::icons;
use super::util::{Com, Handle, failed, modified, text, wait};
use super::window;
use crate::{Failure, Record, Result, flag};
use ::windows::Win32::Foundation::{HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use ::windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
    TokenIntegrityLevel,
};
use ::windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use ::windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use ::windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use ::windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, IsProcessCritical, OpenProcess, OpenProcessToken, PROCESS_ACCESS_RIGHTS,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
};
use ::windows::Win32::UI::WindowsAndMessaging::{GW_OWNER, GetWindow, IsWindowVisible, PostMessageW, WM_CLOSE};
use ::windows::core::{BOOL, PWSTR};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex};

/// Ending any of these ends the session or the system with it.
const VITAL: [&str; 11] = [
    "system",
    "registry",
    "secure system",
    "memory compression",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "winlogon.exe",
    "services.exe",
    "lsass.exe",
    "dwm.exe",
];

fn open(pid: u32, rights: PROCESS_ACCESS_RIGHTS) -> ::windows::core::Result<Handle> {
    // SAFETY: the guard closes what this opens.
    unsafe { OpenProcess(rights, false, pid) }.map(Handle)
}

fn snapshot() -> Result<Vec<(u32, String)>> {
    let what = "The process list could not be read";
    let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut all = Vec::new();
    // SAFETY: `entry` announces its own size, and the guard closes the snapshot.
    unsafe {
        let snap = Handle(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).map_err(|e| failed(what, &e))?);
        let mut more = Process32FirstW(snap.0, &mut entry);
        while more.is_ok() {
            all.push((entry.th32ProcessID, text(&entry.szExeFile)));
            more = Process32NextW(snap.0, &mut entry);
        }
    }
    Ok(all)
}

pub fn list(cache: &Path) -> Result<Vec<Record>> {
    let _com = Com::enter();
    let own = std::process::id();
    let mut pictures: HashMap<String, String> = HashMap::new();
    let all = snapshot()?.into_iter().filter(|(pid, _)| *pid != 0).map(|(pid, name)| {
        let may_end = open(pid, PROCESS_TERMINATE).is_ok() && pid != own && !is_vital(&name);
        let handle = open(pid, PROCESS_QUERY_LIMITED_INFORMATION).ok();
        let path = handle.as_ref().and_then(image).unwrap_or_default();
        let icon = pictures.entry(path.clone()).or_insert_with(|| {
            if path.is_empty() { String::new() } else { icons::icon(cache, &path, modified(Path::new(&path))) }
        });
        Record {
            key: pid.to_string(),
            icon: icon.clone(),
            stamp: handle.as_ref().map_or(0, memory),
            flags: if may_end { 0 } else { flag::FOREIGN },
            keywords: describe(&path),
            subtitle: path,
            title: name,
        }
    });
    Ok(all.collect())
}

fn is_vital(name: &str) -> bool {
    VITAL.iter().any(|v| name.eq_ignore_ascii_case(v))
}

fn image(process: &Handle) -> Option<String> {
    let mut buffer = vec![0u16; 32_768];
    let mut len = buffer.len() as u32;
    // SAFETY: `len` is the buffer's capacity and is replaced by the length written.
    unsafe { QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut len) }.ok()?;
    Some(text(&buffer))
}

fn memory(process: &Handle) -> u64 {
    let mut m = PROCESS_MEMORY_COUNTERS::default();
    // SAFETY: the size passed is the size of the structure.
    let ok = unsafe { K32GetProcessMemoryInfo(process.0, &mut m, size_of::<PROCESS_MEMORY_COUNTERS>() as u32) };
    if ok.as_bool() { m.WorkingSetSize as u64 } else { 0 }
}

pub fn path_of(pid: u32) -> String {
    open(pid, PROCESS_QUERY_LIMITED_INFORMATION).ok().as_ref().and_then(image).unwrap_or_default()
}

/// The product name the program's author wrote into the file, or the file's own name.
pub fn describe(path: &str) -> String {
    static KNOWN: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Mutex::default);
    if path.is_empty() {
        return String::new();
    }
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(name) = known.get(path) {
        return name.clone();
    }
    let stem = Path::new(path).file_stem().and_then(|s| s.to_str()).unwrap_or(path);
    let name = version_text(path).filter(|n| !n.is_empty()).unwrap_or_else(|| stem.to_owned());
    known.insert(path.to_owned(), name.clone());
    name
}

fn version_text(path: &str) -> Option<String> {
    let file = super::util::Wide::new(path).ok()?;
    // SAFETY: the block is as long as Windows asked for, and both queries point inside it.
    unsafe {
        let len = GetFileVersionInfoSizeW(file.ptr(), None);
        if len == 0 {
            return None;
        }
        // Words, because the block starts with aligned structures.
        let mut block = vec![0u32; len.div_ceil(4) as usize];
        GetFileVersionInfoW(file.ptr(), None, len, block.as_mut_ptr().cast()).ok()?;
        let query = |key: &str| {
            let key = super::util::Wide::new(key).ok()?;
            let (mut at, mut units) = (std::ptr::null_mut(), 0u32);
            let found = VerQueryValueW(block.as_ptr().cast(), key.ptr(), &mut at, &mut units).as_bool();
            (found && !at.is_null() && units > 0).then_some((at.cast::<u16>().cast_const(), units as usize))
        };
        let (pair, _) = query(r"\VarFileInfo\Translation")?;
        let (language, page) = (*pair, *pair.add(1));
        let (at, units) = query(&format!(r"\StringFileInfo\{language:04x}{page:04x}\FileDescription"))?;
        Some(text(std::slice::from_raw_parts(at, units)).trim().to_owned())
    }
}

/// How trusted Windows considers a process. `None` when even asking is refused.
fn integrity(process: &Handle) -> Option<u32> {
    let mut token = Default::default();
    // SAFETY: the label is variable-sized; the buffer is far larger than any label and is aligned,
    // and the pointers read from it point into it.
    unsafe {
        OpenProcessToken(process.0, TOKEN_QUERY, &mut token).ok()?;
        let token = Handle(token);
        let mut buffer = [0u64; 32];
        let mut len = 0;
        let size = size_of_val(&buffer) as u32;
        GetTokenInformation(token.0, TokenIntegrityLevel, Some(buffer.as_mut_ptr().cast()), size, &mut len).ok()?;
        let sid = (*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        let count = *GetSidSubAuthorityCount(sid);
        (count > 0).then(|| *GetSidSubAuthority(sid, u32::from(count) - 1))
    }
}

/// Windows drops input and window changes sent to a process that is more trusted than this one.
pub fn is_above_us(pid: u32) -> bool {
    // SAFETY: the pseudo handle needs no closing, so it must not sit in a guard that closes it.
    let own = integrity(&std::mem::ManuallyDrop::new(Handle(unsafe { GetCurrentProcess() })));
    let theirs = open(pid, PROCESS_QUERY_LIMITED_INFORMATION).ok().as_ref().and_then(integrity);
    match (own, theirs) {
        (Some(own), Some(theirs)) => theirs > own,
        (Some(_), None) => true,
        (None, _) => false,
    }
}

pub fn kill(pid: i64, force: bool) -> Result<()> {
    let id = u32::try_from(pid).ok().filter(|p| *p > 4);
    let Some(id) = id else { return Err(Failure::Failed("Windows itself cannot be ended.".into())) };
    // SAFETY: takes nothing, returns a plain integer.
    if id == unsafe { GetCurrentProcessId() } {
        return Err(Failure::Failed("Bloodshed does not end itself. Use Quit instead.".into()));
    }
    let name = snapshot()?.into_iter().find(|(p, _)| *p == id).map(|(_, name)| name);
    let Some(name) = name else { return Err(Failure::Failed("That process has already ended.".into())) };
    let vital = || Failure::Failed(format!("Windows needs {name}. Ending it would end your session."));
    if is_vital(&name) {
        return Err(vital());
    }
    let denied = || Failure::Permission(format!("{name} runs as administrator or as another user."));
    let process =
        open(id, PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE).map_err(|_| denied())?;
    let mut critical = BOOL::default();
    // SAFETY: the handle is open for queries.
    if unsafe { IsProcessCritical(process.0, &mut critical) }.is_ok() && critical.as_bool() {
        return Err(vital());
    }
    if !force {
        return close_windows(id, &name);
    }
    // SAFETY: the handle was opened with the right to do both.
    unsafe {
        TerminateProcess(process.0, 1).map_err(|e| failed(&format!("{name} did not end"), &e))?;
        if WaitForSingleObject(process.0, 3000) == WAIT_OBJECT_0 {
            return Ok(());
        }
    }
    Err(Failure::Failed(format!("{name} has not ended yet. A driver may be holding it.")))
}

/// The polite way: the same message the close button sends, so an app can still offer to save.
fn close_windows(pid: u32, name: &str) -> Result<()> {
    let has_owner = |w: HWND| unsafe { GetWindow(w, GW_OWNER) }.is_ok_and(|o| !o.is_invalid());
    // SAFETY: a stale window handle only makes these calls fail.
    let mine: Vec<HWND> = unsafe {
        window::top_level()
            .into_iter()
            .filter(|w| window::pid(*w) == pid && IsWindowVisible(*w).as_bool() && !has_owner(*w))
            .collect()
    };
    if mine.is_empty() {
        return Err(Failure::Failed(format!("{name} has no window to close. It can only be forced.")));
    }
    if is_above_us(pid) {
        return Err(Failure::Permission(format!("{name} runs as administrator, so it does not listen to Bloodshed.")));
    }
    for w in mine {
        // SAFETY: posting copies plain integers.
        unsafe { PostMessageW(Some(w), WM_CLOSE, WPARAM(0), LPARAM(0)) }
            .map_err(|e| failed(&format!("{name} could not be asked to close"), &e))?;
    }
    // Most apps are gone in a moment. One that shows a save prompt is still doing as asked.
    wait(500, || open(pid, PROCESS_QUERY_LIMITED_INFORMATION).is_err());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guards_hold() {
        for pid in [-1, 0, 4, i64::from(std::process::id()), i64::MAX] {
            assert!(matches!(kill(pid, true), Err(Failure::Failed(_))), "{pid}");
        }
        assert!(is_vital("CSRSS.exe") && !is_vital("notepad.exe"));
    }

    #[test]
    fn a_vital_process_survives() {
        if let Some((pid, _)) = snapshot().unwrap().into_iter().find(|(_, n)| n.eq_ignore_ascii_case("services.exe")) {
            let refused = kill(i64::from(pid), true).unwrap_err();
            assert!(refused.to_string().contains("needs"), "{refused}");
        }
    }

    #[test]
    fn we_are_not_above_ourselves() {
        assert!(!is_above_us(std::process::id()));
    }
}
