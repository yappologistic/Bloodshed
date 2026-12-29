//! Drives the Windows platform against real windows of another process: this same test program,
//! started again as a small app. Nothing here locks, sleeps, restarts or logs out.
#![cfg(windows)]

use bloodshed_engine::{Record, Rect};
use bloodshed_platform::{Failure, Platform, current, flag};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, PCWSTR, w};

const ROLE: &str = "BLOODSHED_TEST_WINDOW";
/// Arterial, #C4122B, as a COLORREF.
const RED: u32 = 0x002B_12C4;
const EDIT_HEIGHT: i32 = 40;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Only one test at a time may own the foreground.
fn desk() -> MutexGuard<'static, ()> {
    static DESK: Mutex<()> = Mutex::new(());
    DESK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Some behaviour belongs to the real shell and is not there when the suite runs on Wine.
fn is_wine() -> bool {
    Path::new(r"C:\windows\system32\winecfg.exe").exists()
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(8);
    while !done() {
        assert!(Instant::now() < end, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

// ---- the small app ----------------------------------------------------------------------------

unsafe extern "system" fn procedure(window: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let edit = GetDlgItem(Some(window), 1).unwrap_or_default();
        match message {
            WM_SIZE if !edit.is_invalid() => {
                _ = MoveWindow(edit, 0, 0, (lp.0 & 0xFFFF) as i32, EDIT_HEIGHT, true);
            }
            WM_SETFOCUS if !edit.is_invalid() => {
                _ = SetFocus(Some(edit));
            }
            // What comes before the field has the focus belongs in it all the same.
            WM_CHAR => _ = SendMessageW(edit, message, Some(wp), Some(lp)),
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(window, message, wp, lp),
        }
        LRESULT(0)
    }
}

/// Not a test. `App::open` runs it in a process of its own.
#[test]
#[ignore = "the window the other tests look at"]
fn the_small_app() {
    let Ok(role) = std::env::var(ROLE) else { return };
    let (kind, title) = role.split_once(':').unwrap();
    let (style, ex) = match kind {
        "fixed" => (WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU, WINDOW_EX_STYLE(0)),
        "tool" => (WS_OVERLAPPEDWINDOW, WS_EX_TOOLWINDOW),
        _ => (WS_OVERLAPPEDWINDOW, WINDOW_EX_STYLE(0)),
    };
    let title = wide(title);
    unsafe {
        _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let class = w!("BloodshedTest");
        let brush = CreateSolidBrush(COLORREF(RED));
        let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(procedure),
            lpszClassName: class,
            hbrBackground: brush,
            hCursor: cursor,
            ..Default::default()
        });
        let window =
            CreateWindowExW(ex, class, PCWSTR(title.as_ptr()), style, 120, 90, 420, 320, None, None, None, None)
                .unwrap();
        let edit = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32);
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("EDIT"),
            None,
            edit,
            0,
            0,
            400,
            EDIT_HEIGHT,
            Some(window),
            Some(HMENU(1 as _)),
            None,
            None,
        )
        .unwrap();
        if kind == "slow" {
            RegisterHotKey(None, 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_F9.0.into()).unwrap();
        } else {
            _ = ShowWindow(window, SW_SHOW);
            _ = UpdateWindow(window);
        }
        println!("\nready {:x}", window.0 as usize);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            if m.message == WM_HOTKEY {
                // As the toolkit does it: shown, but in front only once the first picture is drawn.
                std::thread::spawn(|| bloodshed_platform::welcome(0.0));
                _ = ShowWindow(window, SW_SHOWNOACTIVATE);
                std::thread::sleep(Duration::from_millis(400));
                _ = SetForegroundWindow(window);
            }
            _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

struct App {
    child: Child,
    key: String,
}
impl App {
    fn open(role: &str) -> Self {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "the_small_app", "--ignored", "--nocapture", "--test-threads=1"])
            .env(ROLE, role)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let key = lines.find_map(|l| l.unwrap().strip_prefix("ready ").map(str::to_owned)).unwrap();
        // Keep reading, or the app stops when the pipe fills.
        std::thread::spawn(move || lines.for_each(drop));
        Self { child, key }
    }
    fn window(&self) -> HWND {
        HWND(usize::from_str_radix(&self.key, 16).unwrap() as _)
    }
    fn find(&self, os: &dyn Platform) -> Option<Record> {
        os.windows().unwrap().into_iter().find(|r| r.key == self.key)
    }
    fn edit_text(&self) -> String {
        let mut buffer = [0u16; 512];
        let len = unsafe {
            let edit = GetDlgItem(Some(self.window()), 1).unwrap();
            SendMessageW(edit, WM_GETTEXT, Some(WPARAM(512)), Some(LPARAM(buffer.as_mut_ptr() as isize))).0
        };
        String::from_utf16_lossy(&buffer[..len as usize])
    }
}
impl Drop for App {
    fn drop(&mut self) {
        _ = self.child.kill();
        _ = self.child.wait();
    }
}

// ---- windows ----------------------------------------------------------------------------------

#[test]
fn windows_are_listed_with_their_state() {
    let _desk = desk();
    let os = current();
    let title = "Bl\u{f8}d \u{1fa78} 血";
    let (back, front, tool) = (App::open(&format!("app:{title}")), App::open("app:Second"), App::open("tool:Palette"));
    let found = back.find(&*os).expect("the window is listed");
    assert_eq!(found.title, title);
    assert!(!found.subtitle.is_empty(), "the app is named");
    assert!(found.keywords.starts_with("windows-"), "{:?}", found.keywords);
    assert!(tool.find(&*os).is_none(), "a tool palette is not an app window");
    os.focus_window(&back.key).unwrap();
    os.focus_window(&front.key).unwrap();
    let (b, f) = (back.find(&*os).unwrap(), front.find(&*os).unwrap());
    assert!(f.stamp > b.stamp, "nearer the front is higher: {} {}", f.stamp, b.stamp);
    assert_eq!((f.flags & flag::ACTIVE, b.flags & flag::ACTIVE), (flag::ACTIVE, 0));
    unsafe {
        _ = ShowWindow(back.window(), SW_MINIMIZE);
    }
    until("minimised", || back.find(&*os).unwrap().flags & flag::MINIMIZED != 0);
    let rest = os.window_frame(&back.key).unwrap();
    // Wine does not report the placement of another process's window.
    assert!(
        is_wine() || (rest.x > -30_000 && rest.w > 300),
        "a minimised window reports where it comes back: {rest:?}"
    );
}

#[test]
fn focus_brings_windows_forward_and_restores_them() {
    let _desk = desk();
    let os = current();
    let (one, two) = (App::open("app:One"), App::open("app:Two"));
    for app in [&one, &two, &one, &two] {
        os.focus_window(&app.key).unwrap();
        assert_eq!(os.active_window().unwrap().unwrap().key, app.key);
    }
    unsafe {
        _ = ShowWindow(one.window(), SW_MINIMIZE);
    }
    until("minimised", || unsafe { IsIconic(one.window()) }.as_bool());
    os.focus_window(&one.key).unwrap();
    assert!(!unsafe { IsIconic(one.window()) }.as_bool());
    assert_eq!(os.active_window().unwrap().unwrap().key, one.key);
}

#[test]
fn a_moved_window_is_seen_exactly_where_it_was_put() {
    let _desk = desk();
    let os = current();
    let app = App::open("app:Mover");
    for display in os.displays().unwrap() {
        let work = display.work_area;
        let left = Rect { w: work.w / 2, ..work };
        let corner = Rect { x: work.x + work.w / 2, y: work.y + work.h / 2, w: work.w / 2, h: work.h / 2 };
        for to in [left, corner, Rect { x: work.x + 11, y: work.y + 13, w: 501, h: 333 }] {
            os.move_window(&app.key, to).unwrap();
            assert_eq!(os.window_frame(&app.key).unwrap(), to);
        }
        for state in [SW_MAXIMIZE, SW_MINIMIZE] {
            unsafe {
                _ = ShowWindow(app.window(), state);
            }
            os.move_window(&app.key, left).unwrap();
            assert_eq!(os.window_frame(&app.key).unwrap(), left, "after {state:?}");
            assert!(!unsafe { IsZoomed(app.window()).as_bool() || IsIconic(app.window()).as_bool() });
        }
    }
}

#[test]
fn a_dialog_that_cannot_be_resized_is_centred() {
    let _desk = desk();
    let os = current();
    let app = App::open("fixed:Dialog");
    let before = os.window_frame(&app.key).unwrap();
    let to = Rect { x: 40, y: 20, w: 900, h: 600 };
    os.move_window(&app.key, to).unwrap();
    let after = os.window_frame(&app.key).unwrap();
    assert_eq!((after.w, after.h), (before.w, before.h));
    assert!(
        (after.x - (40 + (900 - after.w) / 2)).abs() <= 1 && (after.y - (20 + (600 - after.h) / 2)).abs() <= 1,
        "{after:?}"
    );
}

#[test]
fn always_on_top_goes_on_and_off() {
    let _desk = desk();
    let os = current();
    let app = App::open("app:Pinned");
    for on in [true, true, false, false, true] {
        os.set_always_on_top(&app.key, on).unwrap();
        assert_eq!(app.find(&*os).unwrap().flags & flag::ON_TOP != 0, on);
    }
}

#[test]
fn a_closed_window_says_so() {
    let _desk = desk();
    let os = current();
    let key = App::open("app:Gone").key.clone();
    let gone = Err(Failure::Failed("That window has closed.".into()));
    until("closed", || os.focus_window(&key) == gone);
    assert_eq!(os.move_window(&key, Rect { x: 0, y: 0, w: 100, h: 100 }), gone);
    assert_eq!(os.set_always_on_top(&key, true), gone);
}

// ---- screen and keys --------------------------------------------------------------------------

#[test]
fn a_capture_shows_the_window() {
    let _desk = desk();
    let os = current();
    let app = App::open("app:Red");
    let to = Rect { x: 60, y: 50, w: 400, h: 300 };
    os.move_window(&app.key, to).unwrap();
    os.set_always_on_top(&app.key, true).unwrap();
    until("red on screen", || {
        let shot = os.capture(Some(Rect { x: to.x + 150, y: to.y + 200, w: 16, h: 8 })).unwrap();
        assert_eq!((shot.width, shot.height), (16, 8));
        shot.rgba.as_chunks::<4>().0.iter().all(|p| *p == [0xC4, 0x12, 0x2B, 0xFF])
    });
    // The same pixels, found through a capture of everything.
    let (all, d) = (os.capture(None).unwrap(), os.displays().unwrap());
    let (left, top) = (d.iter().map(|d| d.frame.x).min().unwrap(), d.iter().map(|d| d.frame.y).min().unwrap());
    let at = ((to.y + 204 - top) * i64::from(all.width) + to.x + 158 - left) as usize * 4;
    assert_eq!(all.rgba[at..at + 4], [0xC4, 0x12, 0x2B, 0xFF]);
}

fn set_clipboard(s: &str) {
    let units = wide(s);
    unsafe {
        until("clipboard", || OpenClipboard(None).is_ok());
        EmptyClipboard().unwrap();
        let memory = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2).unwrap();
        std::ptr::copy_nonoverlapping(units.as_ptr(), GlobalLock(memory).cast(), units.len());
        _ = GlobalUnlock(memory);
        SetClipboardData(13, Some(HANDLE(memory.0))).unwrap(); // CF_UNICODETEXT
        CloseClipboard().unwrap();
    }
}

fn press(code: VIRTUAL_KEY, up: bool) {
    let flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
    let ki = KEYBDINPUT { wVk: code, dwFlags: flags, ..Default::default() };
    let input = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } };
    assert_eq!(unsafe { SendInput(&[input], size_of::<INPUT>() as i32) }, 1);
}

#[test]
fn letters_typed_while_our_window_still_draws_are_not_lost() {
    let _desk = desk();
    let os = current();
    let behind = App::open("app:Behind");
    let slow = App::open("slow:Slow");
    os.focus_window(&behind.key).unwrap();
    let chord = [VK_LCONTROL, VK_LMENU, VK_F9];
    chord.iter().for_each(|key| press(*key, false));
    chord.iter().rev().for_each(|key| press(*key, true));
    std::thread::sleep(Duration::from_millis(80));
    for key in [VK_A, VK_B, VK_C] {
        press(key, false);
        press(key, true);
    }
    if is_wine() {
        // It drops what is typed before a new front window has read that it is one.
        std::thread::sleep(Duration::from_millis(600));
        return assert_eq!(behind.edit_text(), "");
    }
    until("the letters", || slow.edit_text().len() + behind.edit_text().len() == 3);
    assert_eq!((slow.edit_text(), behind.edit_text()), ("abc".into(), String::new()));
}

#[test]
fn paste_arrives_even_while_the_hotkey_is_held() {
    let _desk = desk();
    let os = current();
    let app = App::open("app:Paper");
    os.focus_window(&app.key).unwrap();
    set_clipboard("caf\u{e9} \u{1fa78} end");
    os.paste(3).unwrap();
    until("the first paste", || app.edit_text() == "caf\u{e9} \u{1fa78} end");
    set_clipboard("+two");
    press(VK_LSHIFT, false);
    press(VK_LMENU, false);
    os.paste(0).unwrap();
    until("the second paste", || app.edit_text() == "caf\u{e9} \u{1fa78} +twoend");
    let held = [VK_LSHIFT, VK_LMENU, VK_LCONTROL].map(|k| unsafe { GetAsyncKeyState(k.0.into()) } < 0);
    assert_eq!(held, [false; 3], "nothing stays pressed");
}

// ---- displays, processes, apps ----------------------------------------------------------------

#[test]
fn displays_make_sense() {
    let os = current();
    let all = os.displays().unwrap();
    assert!(all[0].primary && (all[0].frame.x, all[0].frame.y) == (0, 0));
    for d in all {
        let (f, w) = (d.frame, d.work_area);
        assert!(w.x >= f.x && w.y >= f.y && w.x + w.w <= f.x + f.w && w.y + w.h <= f.y + f.h, "{f:?} {w:?}");
        assert!((1.0..=5.0).contains(&d.scale) && !d.id.is_empty());
    }
    let (x, y) = os.pointer().unwrap();
    assert!(x.abs() < 40_000 && y.abs() < 40_000);
}

#[test]
fn processes_are_listed_and_end_on_request() {
    let _desk = desk();
    let os = current();
    let mut polite = App::open("app:Polite");
    let mut forced = App::open("app:Forced");
    let all = os.processes().unwrap();
    let find = |pid: u32| all.iter().find(|r| r.key == pid.to_string()).cloned();
    let me = find(std::process::id()).unwrap();
    assert_eq!(me.flags & flag::FOREIGN, flag::FOREIGN, "kill refuses its own process, so the list says so");
    let other = find(polite.child.id()).unwrap();
    assert_eq!(other.flags, 0);
    assert!(other.stamp > 100_000, "memory in bytes: {}", other.stamp);
    assert!(Path::new(&other.subtitle).is_absolute() && other.subtitle.ends_with(&other.title));

    if is_wine() {
        return;
    } // It lacks IsProcessCritical, and kill never goes ahead without asking that.
    os.kill(polite.child.id().into(), false).unwrap();
    assert_eq!(polite.child.wait().unwrap().code(), Some(0), "it closed by itself");
    os.kill(forced.child.id().into(), true).unwrap();
    assert_eq!(forced.child.wait().unwrap().code(), Some(1), "it was ended");
    assert!(os.kill(forced.child.id().into(), true).is_err());
}

fn shortcut(at: &Path, target: &str, args: &str) {
    let (at, target, args) = (wide(at.to_str().unwrap()), wide(target), wide(args));
    unsafe {
        _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None::<&windows::core::IUnknown>, CLSCTX_INPROC_SERVER).unwrap();
        link.SetPath(PCWSTR(target.as_ptr())).unwrap();
        link.SetArguments(PCWSTR(args.as_ptr())).unwrap();
        link.SetDescription(w!("Written by a test")).unwrap();
        link.cast::<IPersistFile>().unwrap().Save(PCWSTR(at.as_ptr()), true).unwrap();
    }
}

struct Folder(PathBuf);
impl Drop for Folder {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_new_shortcut_is_noticed_listed_and_launched() {
    let os = current();
    let programs = Path::new(&std::env::var("APPDATA").unwrap()).join(r"Microsoft\Windows\Start Menu\Programs");
    let folder = Folder(programs.join(format!("Bloodshed test {}", std::process::id())));
    let (tx, rx) = std::sync::mpsc::channel();
    let watch = os
        .watch_apps(Box::new(move || {
            _ = tx.send(());
        }))
        .unwrap();
    std::fs::create_dir_all(&folder.0).unwrap();
    let mark = std::env::temp_dir().join(format!("bloodshed mark {}.txt", std::process::id()));
    let command = std::env::var("ComSpec").unwrap();
    let file = folder.0.join("Bl\u{f8}d app \u{8840}.lnk");
    shortcut(&file, &command, &format!("/c echo done> \"{}\"", mark.display()));
    shortcut(&folder.0.join("Uninstall app.lnk"), &command, "/c exit");
    std::fs::write(folder.0.join("Game.url"), "[InternetShortcut]\r\nURL=bloodshed-test://run/1\r\n").unwrap();
    std::fs::write(folder.0.join("Homepage.url"), "[InternetShortcut]\r\nURL=https://example.com\r\n").unwrap();
    rx.recv_timeout(Duration::from_secs(10)).expect("the watcher noticed");
    drop(watch);

    let apps = os.apps().unwrap();
    let ours: Vec<&Record> = apps.iter().filter(|r| r.key.starts_with(folder.0.to_str().unwrap())).collect();
    let mut titles: Vec<&str> = ours.iter().map(|r| r.title.as_str()).collect();
    titles.sort();
    assert_eq!(titles, ["Bl\u{f8}d app \u{8840}", "Game"]);
    let app = ours.iter().find(|r| r.key == file.to_str().unwrap()).unwrap();
    assert_eq!(app.subtitle, "Written by a test");
    assert!(app.keywords.starts_with("cmd "), "{:?}", app.keywords);
    assert!(app.stamp > 1_700_000_000);
    assert!(std::fs::read(&app.icon).unwrap().starts_with(b"\x89PNG"));
    os.launch_app(&app.key).unwrap();
    until("the app ran", || mark.exists());
    until("it finished", || std::fs::remove_file(&mark).is_ok());
}

#[test]
fn the_apps_every_windows_has_are_found() {
    let os = current();
    let began = Instant::now();
    let apps = match os.apps() {
        Err(_) if is_wine() => return,
        apps => apps.unwrap(),
    };
    let first = began.elapsed();
    let again = Instant::now();
    os.apps().unwrap();
    let store = apps.iter().filter(|a| a.key.starts_with(r"shell:AppsFolder\")).count();
    println!("{} apps, {store} from the store; {first:?} first, {:?} with icons cached", apps.len(), again.elapsed());
    assert!(apps.iter().all(|a| !a.title.is_empty() && !a.key.is_empty()));
    if !is_wine() {
        assert!(store > 0, "Settings is a store app on every Windows");
    }
}

#[test]
fn missing_things_are_reported() {
    let os = current();
    assert!(matches!(os.open_path(r"C:\no such folder\file.txt"), Err(Failure::Failed(m)) if m.contains("not there")));
    assert!(os.reveal(r"C:\no such folder\file.txt").is_err());
    assert!(os.launch_app("notepad").is_err(), "a bare name is not a key");
    assert!(os.launch_app(r"shell:AppsFolder\No.Such_0000000000000!App").is_err());
}

/// Scripts and portable apps look for their files beside themselves.
#[test]
fn a_script_starts_in_its_own_folder() {
    let folder = std::env::temp_dir().join(format!("bloodshed ä {}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let script = folder.join("run.cmd");
    std::fs::write(&script, "@echo done> here.txt\r\n").unwrap();
    current().open_path(script.to_str().unwrap()).unwrap();
    until("the script writes beside itself", || folder.join("here.txt").is_file());
    // The script may hold its folder for a moment longer.
    until("the folder is free", || std::fs::remove_dir_all(&folder).is_ok());
}

#[test]
fn folders_exist_and_do_not_repeat() {
    let os = current();
    let p = os.paths();
    assert!(p.config.is_absolute() && p.data != p.cache && p.data.starts_with(p.cache.parent().unwrap()));
    let roots = os.file_roots();
    assert!(!roots.is_empty());
    for (i, a) in roots.iter().enumerate() {
        assert!(a.is_dir());
        assert!(roots.iter().enumerate().all(|(j, b)| i == j || !b.starts_with(a)), "{roots:?}");
    }
}

#[test]
fn keep_awake_shows_up_in_the_power_requests() {
    let os = current();
    if is_wine() {
        return;
    } // It has no power requests.
    os.keep_awake(true).unwrap();
    // Only administrators may read the list. The CI runner is one.
    let out = Command::new("powercfg").arg("/requests").output();
    if let Some(out) = out.ok().filter(|o| o.status.success() && !o.stdout.is_empty()) {
        let list = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(list.contains("Keep awake is on in Bloodshed"), "{list}");
    }
    os.keep_awake(false).unwrap();
}
