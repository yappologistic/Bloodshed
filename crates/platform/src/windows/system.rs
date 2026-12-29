//! Power, session, recycle bin, sound and staying awake.

use super::util::{Com, Handle, failed};
use crate::{Failure, Result, System};
use ::windows::Win32::Foundation::{ERROR_NOT_ALL_ASSIGNED, GetLastError, HWND, LPARAM, LUID, WPARAM};
use ::windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use ::windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia, eRender};
use ::windows::Win32::Security::{
    AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, SE_SHUTDOWN_NAME,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use ::windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use ::windows::Win32::System::Power::{
    GetPwrCapabilities, PowerClearRequest, PowerCreateRequest, PowerRequestDisplayRequired, PowerRequestSystemRequired,
    PowerSetRequest, SYSTEM_POWER_CAPABILITIES, SetSuspendState,
};
use ::windows::Win32::System::Shutdown::{
    EWX_HYBRID_SHUTDOWN, EWX_LOGOFF, EWX_POWEROFF, EWX_REBOOT, EWX_RESTARTAPPS, EWX_SHUTDOWN, EXIT_WINDOWS_FLAGS,
    ExitWindowsEx, LockWorkStation, SHTDN_REASON_FLAG_PLANNED, SHTDN_REASON_MAJOR_OTHER, SHTDN_REASON_MINOR_OTHER,
};
use ::windows::Win32::System::SystemServices::POWER_REQUEST_CONTEXT_VERSION;
use ::windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcessToken, POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
};
use ::windows::Win32::UI::Shell::{
    SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHEmptyRecycleBinW, SHQUERYRBINFO, SHQueryRecycleBinW,
};
use ::windows::Win32::UI::WindowsAndMessaging::{HWND_BROADCAST, PostMessageW, SC_MONITORPOWER, WM_SYSCOMMAND};
use ::windows::core::{Error, IUnknown, PCWSTR, PWSTR, w};
use std::sync::Mutex;

/// One press of a volume key.
const STEP: f32 = 0.02;

pub fn run(what: System) -> Result<()> {
    match what {
        System::Lock => {
            // SAFETY: takes nothing.
            unsafe { LockWorkStation() }.map_err(|e| failed("Windows did not lock", &e))
        }
        System::Sleep => sleep(),
        System::Restart => leave(EWX_REBOOT | EWX_RESTARTAPPS, "Windows did not restart"),
        // EWX_SHUTDOWN alone stops where it is safe to switch off by hand.
        System::ShutDown => leave(EWX_SHUTDOWN | EWX_POWEROFF | EWX_HYBRID_SHUTDOWN, "Windows did not shut down"),
        System::LogOut => leave(EWX_LOGOFF, "Windows did not log out"),
        System::EmptyTrash => empty_bin(),
        System::VolumeUp => volume(|now| (now + STEP).min(1.0)),
        System::VolumeDown => volume(|now| (now - STEP).max(0.0)),
        System::Mute => {
            let _com = Com::enter();
            let sound = speaker()?;
            // SAFETY: plain COM calls on a live interface.
            unsafe { sound.GetMute().and_then(|on| sound.SetMute(!on.as_bool(), std::ptr::null())) }
                .map_err(|e| failed("The sound did not change", &e))
        }
    }
}

/// Every user holds the right to shut down, but it is switched off until a program asks for it.
fn allow_shutdown() -> Result<()> {
    let refused = |e: &Error| failed("Windows did not allow it", e);
    let mut token = Default::default();
    // SAFETY: one privilege is described by one entry; the guard closes the token.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token)
            .map_err(|e| refused(&e))?;
        let token = Handle(token);
        let mut id = LUID::default();
        LookupPrivilegeValueW(PCWSTR::null(), SE_SHUTDOWN_NAME, &mut id).map_err(|e| refused(&e))?;
        let wanted = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES { Luid: id, Attributes: SE_PRIVILEGE_ENABLED }],
        };
        AdjustTokenPrivileges(token.0, false, Some(&wanted), 0, None, None).map_err(|e| refused(&e))?;
        // Success with this code means the account does not have the right at all.
        if GetLastError() == ERROR_NOT_ALL_ASSIGNED {
            return Err(Failure::Permission("Your account is not allowed to shut down this computer.".into()));
        }
    }
    Ok(())
}

fn leave(how: EXIT_WINDOWS_FLAGS, what: &str) -> Result<()> {
    // Logging out needs no privilege, so a refusal there is not a reason to stop.
    allow_shutdown().or_else(|e| if how == EWX_LOGOFF { Ok(()) } else { Err(e) })?;
    let reason = SHTDN_REASON_MAJOR_OTHER | SHTDN_REASON_MINOR_OTHER | SHTDN_REASON_FLAG_PLANNED;
    // No force flag: an app with unsaved work may still stop this and ask.
    // SAFETY: plain integers.
    unsafe { ExitWindowsEx(how, reason) }.map_err(|e| failed(what, &e))
}

fn sleep() -> Result<()> {
    let mut can = SYSTEM_POWER_CAPABILITIES::default();
    // SAFETY: fills one structure.
    unsafe {
        GetPwrCapabilities(&mut can);
    }
    if can.SystemS1 | can.SystemS2 | can.SystemS3 != 0 {
        allow_shutdown()?;
        // SAFETY: plain integers.
        if unsafe { SetSuspendState(0, 0, 0) } != 0 {
            return Ok(());
        }
        return Err(failed("Windows did not go to sleep", &Error::from_thread()));
    }
    if can.AoAc != 0 {
        // Newer laptops have no classic sleep. They go to standby when the screen turns off.
        // SAFETY: posting copies plain integers.
        return unsafe {
            PostMessageW(Some(HWND_BROADCAST), WM_SYSCOMMAND, WPARAM(SC_MONITORPOWER as usize), LPARAM(2))
        }
        .map_err(|e| failed("Windows did not go to sleep", &e));
    }
    Err(Failure::Unsupported("This computer's firmware offers no sleep state.".into()))
}

fn empty_bin() -> Result<()> {
    let _com = Com::enter();
    let what = "The Recycle Bin was not emptied";
    let mut bin = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    // SAFETY: the structure announces its size; a null root means every drive.
    unsafe {
        SHQueryRecycleBinW(PCWSTR::null(), &mut bin).map_err(|e| failed(what, &e))?;
        // Emptying an empty bin is reported as an error.
        if bin.i64NumItems == 0 {
            return Ok(());
        }
        SHEmptyRecycleBinW(None::<HWND>, PCWSTR::null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI)
            .map_err(|e| failed(what, &e))
    }
}

fn speaker() -> Result<IAudioEndpointVolume> {
    // SAFETY: COM is entered by the caller.
    unsafe {
        CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None::<&IUnknown>, CLSCTX_ALL)
            .and_then(|all| all.GetDefaultAudioEndpoint(eRender, eMultimedia))
            .and_then(|device| device.Activate(CLSCTX_ALL, None))
    }
    .map_err(|_| Failure::Unsupported("There is no sound output to change.".into()))
}

fn volume(next: impl Fn(f32) -> f32) -> Result<()> {
    let _com = Com::enter();
    let sound = speaker()?;
    // SAFETY: plain COM calls on a live interface.
    let change = || unsafe {
        let now = sound.GetMasterVolumeLevelScalar()?;
        sound.SetMasterVolumeLevelScalar(next(now), std::ptr::null())?;
        // Turning it up while muted means the user wants to hear something.
        if next(now) > now {
            sound.SetMute(false, std::ptr::null())?;
        }
        Ok(())
    };
    change().map_err(|e: Error| failed("The volume did not change", &e))
}

/// Holds a power request while the user wants the computer awake. Windows drops it if we exit.
#[derive(Default)]
pub struct Awake(Mutex<Option<Handle>>);
impl Awake {
    pub fn set(&self, on: bool) -> Result<()> {
        let what = "Windows did not agree to stay awake";
        let mut held = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if on == held.is_some() {
            return Ok(());
        }
        if let Some(request) = held.take() {
            // SAFETY: the guard still owns the request and closes it afterwards.
            unsafe {
                _ = PowerClearRequest(request.0, PowerRequestDisplayRequired);
                _ = PowerClearRequest(request.0, PowerRequestSystemRequired);
            }
            return Ok(());
        }
        let why = REASON_CONTEXT {
            Version: POWER_REQUEST_CONTEXT_VERSION,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            // Windows copies the text and never writes to it.
            Reason: REASON_CONTEXT_0 {
                SimpleReasonString: PWSTR(w!("Keep awake is on in Bloodshed").as_ptr().cast_mut()),
            },
        };
        // SAFETY: the context outlives the call and the guard closes the request.
        unsafe {
            let request = Handle(PowerCreateRequest(&why).map_err(|e| failed(what, &e))?);
            PowerSetRequest(request.0, PowerRequestSystemRequired).map_err(|e| failed(what, &e))?;
            PowerSetRequest(request.0, PowerRequestDisplayRequired).map_err(|e| failed(what, &e))?;
            *held = Some(request);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shutdown_right_can_be_switched_on() {
        allow_shutdown().unwrap();
    }

    #[test]
    fn staying_awake_can_be_repeated_and_ended() {
        if crate::windows::is_wine() {
            return;
        } // It has no power requests.
        let awake = Awake::default();
        for on in [false, true, true, false, false, true] {
            awake.set(on).unwrap();
            assert_eq!(awake.0.lock().unwrap().is_some(), on);
        }
    }

    #[test]
    fn volume_moves_one_step_and_back() {
        let _com = Com::enter();
        let Ok(sound) = speaker() else {
            assert!(matches!(run(System::VolumeUp), Err(Failure::Unsupported(_))));
            return;
        };
        let level = || unsafe { sound.GetMasterVolumeLevelScalar() }.unwrap();
        let (before, muted) = (level(), unsafe { sound.GetMute() }.unwrap());
        unsafe { sound.SetMasterVolumeLevelScalar(0.5, std::ptr::null()) }.unwrap();
        run(System::VolumeUp).unwrap();
        assert!((level() - 0.52).abs() < 0.011, "{}", level());
        run(System::VolumeDown).unwrap();
        assert!((level() - 0.5).abs() < 0.011, "{}", level());
        run(System::Mute).unwrap();
        run(System::Mute).unwrap();
        unsafe {
            sound.SetMasterVolumeLevelScalar(before, std::ptr::null()).unwrap();
            sound.SetMute(muted.as_bool(), std::ptr::null()).unwrap();
        }
    }
}
