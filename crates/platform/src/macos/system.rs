//! Lock, sleep, restart and the rest; sound; keeping the screen on; the paste shortcut.

use super::server::{Server, on_main};
use super::windows::{front_pid, need_trust};
use crate::{Failure, Result, System};
use objc2::MainThreadMarker;
use objc2_core_audio::{
    AudioObjectGetPropertyData, AudioObjectHasProperty, AudioObjectID, AudioObjectPropertyAddress,
    AudioObjectSetPropertyData, kAudioDevicePropertyMute, kAudioHardwarePropertyDefaultOutputDevice,
    kAudioObjectSystemObject,
};
use objc2_core_foundation::CFString;
use objc2_core_graphics::{CGEvent, CGEventFlags, CGEventTapLocation};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventSendOptions, NSString};
use objc2_io_kit::{
    IOObjectRelease, IOPMAssertionCreateWithName, IOPMAssertionRelease, IOPMFindPowerManagement, IOPMSleepSystem,
    kIOPMAssertionLevelOn, kIOReturnSuccess,
};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::time::{Duration, Instant};

const fn code(name: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*name)
}

/// What the login window is asked, by its class and name. It lets every app save first. These are
/// the variants without a question of their own, as the app has asked already.
fn event(what: System) -> Option<(u32, u32)> {
    let name = match what {
        System::Restart => b"rest",
        System::ShutDown => b"shut",
        System::LogOut => b"rlgo",
        _ => return None,
    };
    Some((code(b"aevt"), code(name)))
}

pub fn perform(server: Server, what: System) -> Result<()> {
    match what {
        System::Restart | System::ShutDown | System::LogOut => {
            let (class, id) = event(what).expect("listed above");
            let target =
                NSAppleEventDescriptor::descriptorWithBundleIdentifier(&NSString::from_str("com.apple.loginwindow"));
            const ANY: i16 = -1;
            let event =
                NSAppleEventDescriptor::appleEventWithEventClass_eventID_targetDescriptor_returnID_transactionID(
                    class,
                    id,
                    Some(&target),
                    ANY,
                    0,
                );
            event
                .sendEventWithOptions_timeout_error(
                    NSAppleEventSendOptions::NoReply | NSAppleEventSendOptions::NeverInteract,
                    10.0,
                )
                .map(drop)
                .map_err(|e| match e.code() {
                    -1743 => Failure::Permission(
                        "Allow Bloodshed under System Settings, Privacy & Security, Automation.".into(),
                    ),
                    _ => Failure::Failed(e.localizedDescription().to_string()),
                })
        }
        System::Sleep => {
            let port = IOPMFindPowerManagement(0);
            if port == 0 {
                return Err(Failure::Failed("The power manager did not answer.".into()));
            }
            let result = IOPMSleepSystem(port);
            IOObjectRelease(port);
            if result == kIOReturnSuccess { Ok(()) } else { Err(Failure::Failed("This Mac refused to sleep.".into())) }
        }
        System::Lock => lock(server),
        // The trash is closed to apps without full disk access. The Finder is the one that may.
        System::EmptyTrash => {
            script("tell application id \"com.apple.finder\" to if (count of items of trash) > 0 then empty trash")
        }
        System::VolumeUp => volume(Some(0.0625)),
        System::VolumeDown => volume(Some(-0.0625)),
        System::Mute => volume(None),
    }
}

fn script(text: &str) -> Result<()> {
    let out = std::process::Command::new("/usr/bin/osascript")
        .args(["-e", text])
        .output()
        .map_err(|e| Failure::Failed(e.to_string()))?;
    if out.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    if said.contains("-1743") {
        return Err(Failure::Permission(
            "Allow Bloodshed to control the Finder under System Settings, Privacy & Security, Automation.".into(),
        ));
    }
    Err(Failure::Failed(said.lines().next().unwrap_or("The Finder did not answer.").into()))
}

/// The login framework locks at once, whatever the screen saver settings are. It is not a public
/// one, so the documented shortcut stands behind it.
fn lock(server: Server) -> Result<()> {
    // SAFETY: the function takes nothing and returns a status; absent means null.
    unsafe {
        let library = libc::dlopen(
            c"/System/Library/PrivateFrameworks/login.framework/Versions/Current/login".as_ptr(),
            libc::RTLD_LAZY,
        );
        if !library.is_null() {
            let address = libc::dlsym(library, c"SACLockScreenImmediate".as_ptr());
            if !address.is_null() {
                let lock = std::mem::transmute::<*mut libc::c_void, unsafe extern "C" fn() -> i32>(address);
                if lock() == 0 {
                    return Ok(());
                }
            }
        }
    }
    need_trust()?;
    const Q: u16 = 12;
    press(server, key_for('q').unwrap_or(Q), CGEventFlags::MaskCommand | CGEventFlags::MaskControl)
}

const DEVICE_VOLUME: u32 = code(b"vmvc");
const OUTPUT: u32 = code(b"outp");
const GLOBAL: u32 = code(b"glob");

fn address(selector: u32, scope: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress { mSelector: selector, mScope: scope, mElement: 0 }
}

fn read<T: Default>(object: AudioObjectID, mut at: AudioObjectPropertyAddress) -> Option<T> {
    let (mut value, mut size) = (T::default(), size_of::<T>() as u32);
    // SAFETY: the size given is the size of what is pointed to.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&mut at),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut value).cast(),
        )
    };
    (status == 0).then_some(value)
}

fn write<T>(object: AudioObjectID, mut at: AudioObjectPropertyAddress, mut value: T) -> Result<()> {
    // SAFETY: as above.
    let status = unsafe {
        AudioObjectSetPropertyData(
            object,
            NonNull::from(&mut at),
            0,
            std::ptr::null(),
            size_of::<T>() as u32,
            NonNull::from(&mut value).cast(),
        )
    };
    if status == 0 { Ok(()) } else { Err(Failure::Failed(format!("The sound output refused ({status})."))) }
}

/// Changes the volume by a sixteenth, like the keys do, or toggles mute.
fn volume(step: Option<f32>) -> Result<()> {
    let device: AudioObjectID =
        read(kAudioObjectSystemObject as AudioObjectID, address(kAudioHardwarePropertyDefaultOutputDevice, GLOBAL))
            .filter(|d| *d != 0)
            .ok_or_else(|| Failure::Unsupported("There is no sound output.".into()))?;
    let (level, mute) = (address(DEVICE_VOLUME, OUTPUT), address(kAudioDevicePropertyMute, OUTPUT));
    // SAFETY: a live device and a valid address.
    let has = |mut at: AudioObjectPropertyAddress| unsafe { AudioObjectHasProperty(device, NonNull::from(&mut at)) };
    let fixed = || Failure::Unsupported("This sound output has no volume of its own. Change it on the device.".into());
    let Some(step) = step else {
        if !has(mute) {
            return Err(fixed());
        }
        return write(device, mute, u32::from(read::<u32>(device, mute) == Some(0)));
    };
    if !has(level) {
        return Err(fixed());
    }
    let now: f32 = read(device, level).ok_or_else(fixed)?;
    // Turning it up means wanting to hear something.
    if step > 0.0 && has(mute) && read::<u32>(device, mute) == Some(1) {
        write(device, mute, 0u32)?;
    }
    write(device, level, (now + step).clamp(0.0, 1.0))
}

pub struct Awake(u32);
impl Awake {
    pub fn start() -> Result<Self> {
        let (kind, name) = (
            CFString::from_static_str("PreventUserIdleDisplaySleep"),
            CFString::from_static_str("Kept awake from Bloodshed"),
        );
        let mut id = 0;
        // SAFETY: writes one number.
        let result = unsafe { IOPMAssertionCreateWithName(Some(&kind), kIOPMAssertionLevelOn, Some(&name), &mut id) };
        if result == kIOReturnSuccess {
            Ok(Self(id))
        } else {
            Err(Failure::Failed("This Mac refused to be kept awake.".into()))
        }
    }
}
impl Drop for Awake {
    fn drop(&mut self) {
        IOPMAssertionRelease(self.0);
    }
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn TISCopyCurrentKeyboardLayoutInputSource() -> *const c_void;
    fn TISGetInputSourceProperty(source: *const c_void, name: *const c_void) -> *const c_void;
    static kTISPropertyUnicodeKeyLayoutData: *const c_void;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(
        layout: *const c_void,
        key: u16,
        action: u16,
        modifiers: u32,
        keyboard: u32,
        options: u32,
        dead: *mut u32,
        room: usize,
        length: *mut usize,
        text: *mut u16,
    ) -> i32;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFDataGetBytePtr(data: *const c_void) -> *const c_void;
    fn CFRelease(value: *const c_void);
}

/// Finds a key on the current layout, which may only be read on the main thread.
fn on_layout(letter: char, _: MainThreadMarker) -> Option<u16> {
    // With Command held, Cyrillic layouts give Latin letters and some Dvorak ones turn to QWERTY.
    const COMMAND: u32 = 1;
    const DISPLAY: u16 = 3;
    const NO_DEAD_KEYS: u32 = 1;
    // SAFETY: on the main thread; the layout is used only while its source is held, and the text has
    // the room it is said to have.
    unsafe {
        let source = TISCopyCurrentKeyboardLayoutInputSource();
        if source.is_null() {
            return None;
        }
        let data = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData);
        let layout = if data.is_null() { data } else { CFDataGetBytePtr(data) };
        let types = |key: u16| {
            let (mut dead, mut length, mut text) = (0, 0, [0u16; 4]);
            let keyboard = LMGetKbdType().into();
            let code = UCKeyTranslate(
                layout,
                key,
                DISPLAY,
                COMMAND,
                keyboard,
                NO_DEAD_KEYS,
                &mut dead,
                text.len(),
                &mut length,
                text.as_mut_ptr(),
            );
            code == 0 && length == 1 && char::from_u32(text[0].into()) == Some(letter)
        };
        let found = if layout.is_null() { None } else { (0..64).find(|&key| types(key)) };
        CFRelease(source);
        found
    }
}

/// The key for a shortcut with `letter` on the user's layout: V is elsewhere on Dvorak.
fn key_for(letter: char) -> Option<u16> {
    on_main(Duration::from_millis(300), move |main| on_layout(letter, main)).flatten()
}

fn press(_: Server, key: u16, flags: CGEventFlags) -> Result<()> {
    for down in [true, false] {
        let event = CGEvent::new_keyboard_event(None, key, down)
            .ok_or_else(|| Failure::Failed("The key press could not be made.".into()))?;
        // Set outright, so keys the user still holds do not join in.
        CGEvent::set_flags(Some(&event), flags);
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
    }
    Ok(())
}

pub fn paste(server: Server, back: u32) -> Result<()> {
    need_trust()?;
    let me = std::process::id() as i32;
    let began = Instant::now();
    while front_pid(server) == Some(me) {
        if began.elapsed() > Duration::from_millis(600) {
            return Err(Failure::Failed("No other app is in front, so there is nowhere to paste.".into()));
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    const V: u16 = 9;
    press(server, key_for('v').unwrap_or(V), CGEventFlags::MaskCommand)?;
    // What a real arrow key carries.
    let arrow = CGEventFlags::MaskNumericPad | CGEventFlags::MaskSecondaryFn;
    const LEFT: u16 = 123;
    (0..back).try_for_each(|_| press(server, LEFT, arrow))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The real thing must never run in a test, so check what would be sent.
    #[test]
    fn requests_name_the_right_events() {
        let sent = [System::Restart, System::ShutDown, System::LogOut].map(|w| event(w).unwrap());
        assert_eq!(sent, [(0x6165_7674, 0x7265_7374), (0x6165_7674, 0x7368_7574), (0x6165_7674, 0x726c_676f)]);
        assert_eq!(event(System::Lock), None);
    }

    #[test]
    fn staying_awake_is_visible_to_the_system_and_ends() {
        let listed = || {
            String::from_utf8_lossy(
                &std::process::Command::new("pmset").args(["-g", "assertions"]).output().unwrap().stdout,
            )
            .contains("Kept awake from Bloodshed")
        };
        let awake = Awake::start().unwrap();
        assert!(listed());
        drop(awake);
        assert!(!listed());
    }
}
