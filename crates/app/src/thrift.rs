//! What is settled before anything else runs so that the app stays small.

use crate::api::QualityChoice;
#[cfg(target_os = "linux")]
use bloodshed_platform::{DRIVER_VARIABLES, NO_DRIVER};
use serde_json::json;
use std::path::Path;

/// Call first in `main`, while there is one thread.
pub fn begin() {
    bloodshed_forge::picture::lean_heap();
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: a plain setting of the C allocator, made before any other thread exists.
    unsafe {
        // A pool for every thread keeps what each of them once needed.
        libc::mallopt(libc::M_ARENA_MAX, 2);
    }
    #[cfg(target_os = "linux")]
    {
        let named = DRIVER_VARIABLES.iter().any(|v| std::env::var_os(v).is_some());
        if !named && (low(&bloodshed_platform::current().paths().data) || !card(Path::new("/"))) {
            // SAFETY: no other thread exists yet to read the environment.
            unsafe {
                for name in DRIVER_VARIABLES {
                    std::env::set_var(name, NO_DRIVER);
                }
            }
        }
    }
}

/// Whether the app runs without a graphics driver, by its own choice.
pub fn driverless() -> bool {
    #[cfg(target_os = "linux")]
    return DRIVER_VARIABLES.iter().any(|v| std::env::var_os(v).is_some_and(|v| v == NO_DRIVER));
    #[cfg(not(target_os = "linux"))]
    false
}

/// Whether there is a card that this run does without.
pub fn idle_card() -> bool {
    static CARD: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| card(Path::new("/")));
    driverless() && *CARD
}

/// What we start must find the drivers that we do without.
pub fn clean(command: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(target_os = "linux")]
    for name in DRIVER_VARIABLES {
        if std::env::var_os(name).is_some_and(|v| v == NO_DRIVER) {
            command.env_remove(name);
        }
    }
    command
}

/// Gives back what a hidden window has no use for: freed memory, and the pages of program and
/// driver code. Those are read-only copies of files, so whatever runs next simply finds them again.
pub fn trim() {
    #[cfg(target_os = "linux")]
    {
        #[cfg(target_env = "gnu")]
        // SAFETY: may be called from any thread at any time.
        unsafe {
            libc::malloc_trim(0);
        }
        for code in std::fs::read_to_string("/proc/self/smaps").iter().flat_map(|maps| untouched(maps)) {
            // SAFETY: the range was mapped a moment ago from a file, is not writable and holds no
            // page of our own making, so dropping its pages loses nothing. Libraries stay loaded
            // for as long as the program runs; were one gone, the call would only fail.
            unsafe {
                libc::madvise(code.start as *mut _, code.len(), libc::MADV_DONTNEED);
            }
        }
    }
}

/// The mappings that are nothing but a file: not writable, and without a page changed since. The
/// linker's own tables look alike but have been written to, and must stay.
#[cfg(target_os = "linux")]
fn untouched(smaps: &str) -> Vec<std::ops::Range<usize>> {
    let mut found = Vec::new();
    let mut at = None;
    for line in smaps.lines() {
        let mut words = line.split_ascii_whitespace();
        let first = words.next().unwrap_or_default();
        if first == "Anonymous:" {
            found.extend(at.take().filter(|_| words.next() == Some("0")));
        } else if let Some((from, to)) = first.split_once('-') {
            let (perms, file) = (words.next().unwrap_or_default(), words.nth(3).unwrap_or_default());
            let hex = |s| usize::from_str_radix(s, 16).ok();
            at = hex(from).zip(hex(to)).map(|(from, to)| from..to);
            at = at.filter(|_| !perms.contains('w') && perms.ends_with('p') && file.starts_with('/'));
        }
    }
    found
}

/// Whether the saved settings ask for Low power. Anything unreadable does not.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn low(data: &Path) -> bool {
    let saved = std::fs::read(data.join("settings.json")).unwrap_or_default();
    serde_json::from_slice::<serde_json::Value>(&saved).is_ok_and(|v| v["quality"] == json!(QualityChoice::Low))
}

/// Whether there is a card to draw with. A graphics driver costs tens of megabytes and only earns
/// them with one; without, it draws on the processor itself, far slower than we do.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn card(root: &Path) -> bool {
    // The displays of virtual machines look like cards, but nothing behind them draws for us.
    const HOLLOW: [&str; 7] = ["virtio", "vmwgfx", "vgem", "qxl", "vboxvideo", "hyperv", "bochs"];
    let drawing = |entry: std::io::Result<std::fs::DirEntry>| {
        let Ok(entry) = entry else { return false };
        let driver = std::fs::read_link(entry.path().join("device/driver")).unwrap_or_default();
        let driver = driver.file_name().unwrap_or_default().to_string_lossy().into_owned();
        entry.file_name().to_string_lossy().starts_with("renderD") && !HOLLOW.iter().any(|h| driver.starts_with(h))
    };
    ["dev/dxg", "dev/nvidiactl"].iter().any(|p| root.join(p).exists())
        || std::fs::read_dir(root.join("sys/class/drm")).is_ok_and(|mut cards| cards.any(drawing))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn only_a_card_that_draws_counts() {
        let root = std::env::temp_dir().join(format!("bloodshed-card-{}", std::process::id()));
        for (node, driver, counts) in [
            ("renderD128", "amdgpu", true),
            ("renderD129", "i915", true),
            ("renderD128", "virtio_gpu", false),
            ("renderD128", "vmwgfx", false),
            ("card0", "simple-framebuffer", false),
            ("card0-HDMI-A-1", "amdgpu", false),
        ] {
            std::fs::remove_dir_all(&root).ok();
            assert!(!card(&root), "nothing there at all");
            let device = root.join("sys/class/drm").join(node).join("device");
            std::fs::create_dir_all(&device).unwrap();
            std::os::unix::fs::symlink(format!("../../bus/drivers/{driver}"), device.join("driver")).unwrap();
            assert_eq!(card(&root), counts, "{node} {driver}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn low_power_is_read_from_the_saved_settings() {
        let dir = std::env::temp_dir().join(format!("bloodshed-thrift-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (saved, is) in
            [(r#"{"quality":"low"}"#, true), (r#"{"quality":"full"}"#, false), ("{}", false), ("{", false)]
        {
            std::fs::write(dir.join("settings.json"), saved).unwrap();
            assert_eq!(low(&dir), is, "{saved}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(!low(&dir));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn only_unchanged_code_is_let_go() {
        let maps = "1000-2000 r-xp 00000000 fe:00 7  /usr/bin/app\nRss: 4 kB\nAnonymous:             0 kB\n\
                    2000-3000 r--p 00001000 fe:00 7  /usr/bin/app\nAnonymous:             4 kB\n\
                    3000-4000 rw-p 00002000 fe:00 7  /usr/bin/app\nAnonymous:             0 kB\n\
                    4000-5000 r--s 00000000 fe:00 8  /home/me/index\nAnonymous:             0 kB\n\
                    5000-6000 r--p 00000000 00:00 0\nAnonymous:             0 kB\n";
        assert_eq!(untouched(maps), std::slice::from_ref(&(0x1000..0x2000)));
        // And on ourselves, still running: the test and all it links must survive it.
        trim();
        trim();
        assert_eq!(std::hint::black_box(format!("{:.2}", 2.0f64.sqrt())), "1.41");
    }
}
