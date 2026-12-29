//! Processes through libproc, and ending one safely.

use crate::shared::{duration, size};
use crate::{Failure, Record, Result, flag};
use libc::{PROC_PIDT_SHORTBSDINFO, PROC_PIDTASKINFO, c_int, proc_bsdshortinfo, proc_taskinfo};

fn info<T>(pid: i32, what: c_int) -> Option<T> {
    let mut value = std::mem::MaybeUninit::<T>::uninit();
    let length = size_of::<T>() as c_int;
    // SAFETY: the kernel writes at most `length` bytes and says how many.
    unsafe {
        (libc::proc_pidinfo(pid, what, 0, value.as_mut_ptr().cast(), length) == length).then(|| value.assume_init())
    }
}

fn path(pid: i32) -> String {
    let mut buffer = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the buffer is as large as is said.
    let length = unsafe { libc::proc_pidpath(pid, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
    String::from_utf8_lossy(&buffer[..length.max(0) as usize]).into_owned()
}

fn short_name(info: &proc_bsdshortinfo) -> String {
    let bytes: Vec<u8> = info.pbsi_comm.iter().map(|c| *c as u8).take_while(|b| *b != 0).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Times come in ticks, which on Apple silicon are not nanoseconds.
fn seconds(ticks: u64) -> u64 {
    #[repr(C)]
    struct Timebase {
        numer: u32,
        denom: u32,
    }
    unsafe extern "C" {
        fn mach_timebase_info(info: *mut Timebase) -> c_int;
    }
    let mut base = Timebase { numer: 0, denom: 0 };
    // SAFETY: writes the two numbers.
    unsafe { mach_timebase_info(&mut base) };
    (u128::from(ticks) * u128::from(base.numer.max(1)) / u128::from(base.denom.max(1)) / 1_000_000_000) as u64
}

/// The bundle an executable is the heart of, if any: `/Applications/A.app/Contents/MacOS/A`.
fn bundle(path: &str) -> Option<&str> {
    path.find(".app/Contents/").map(|at| &path[..at + 4])
}

pub fn list() -> Result<Vec<Record>> {
    // SAFETY: without a buffer it returns a count, and then fills what it is given.
    let pids = unsafe {
        let count = libc::proc_listallpids(std::ptr::null_mut(), 0);
        if count <= 0 {
            return Err(Failure::Failed("The processes could not be read.".into()));
        }
        let mut pids = vec![0i32; count as usize + 64];
        let count = libc::proc_listallpids(pids.as_mut_ptr().cast(), (pids.len() * 4) as c_int);
        pids.truncate(count.max(0) as usize);
        pids
    };
    // SAFETY: returns a number.
    let me = unsafe { libc::geteuid() };
    let mut out: Vec<Record> = pids
        .into_iter()
        .filter(|p| *p > 0)
        .filter_map(|pid| {
            let basic: proc_bsdshortinfo = info(pid, PROC_PIDT_SHORTBSDINFO)?;
            let path = path(pid);
            let name =
                path.rsplit('/').next().filter(|n| !n.is_empty()).map(Into::into).unwrap_or_else(|| short_name(&basic));
            // Only the owner may read these.
            let task = info::<proc_taskinfo>(pid, PROC_PIDTASKINFO);
            Some(Record {
                key: pid.to_string(),
                title: name,
                subtitle: task.as_ref().map_or_else(
                    || "System process".into(),
                    |t| {
                        format!(
                            "{}, {} CPU",
                            size(t.pti_resident_size),
                            duration(seconds(t.pti_total_user + t.pti_total_system))
                        )
                    },
                ),
                icon: bundle(&path).unwrap_or(&path).into(),
                keywords: format!("{pid} {path}"),
                stamp: task.map_or(0, |t| t.pti_resident_size),
                flags: if basic.pbsi_uid == me { 0 } else { flag::FOREIGN },
            })
        })
        .collect();
    out.sort_by(|a, b| b.stamp.cmp(&a.stamp).then_with(|| a.title.cmp(&b.title)));
    Ok(out)
}

pub fn kill(pid: i64, force: bool) -> Result<()> {
    let no = |why: String| Err(Failure::Failed(why));
    if pid <= 0 {
        return no(format!("{pid} is not a process."));
    }
    if pid == 1 {
        return no("Process 1 runs the whole system. Restart or shut down instead.".into());
    }
    if pid == i64::from(std::process::id()) {
        return no("That is Bloodshed itself. Quit it from its menu.".into());
    }
    let gone = || Failure::Failed("That process has already ended.".into());
    let pid = i32::try_from(pid).map_err(|_| gone())?;
    let basic: proc_bsdshortinfo = info(pid, PROC_PIDT_SHORTBSDINFO).ok_or_else(gone)?;
    // A child that ended but was not collected yet.
    if basic.pbsi_status == libc::SZOMB {
        return Err(gone());
    }
    let name = short_name(&basic);
    // SAFETY: returns a number.
    if basic.pbsi_uid != unsafe { libc::geteuid() } {
        return no(format!("{name} belongs to the system or to someone else, not to you."));
    }
    // SAFETY: the number was checked above and cannot be a group or this process.
    if unsafe { libc::kill(pid, if force { libc::SIGKILL } else { libc::SIGTERM }) } == 0 {
        return Ok(());
    }
    let error = std::io::Error::last_os_error();
    if error.raw_os_error() == Some(libc::ESRCH) {
        return Err(gone());
    }
    no(format!("{name} could not be ended: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;

    #[test]
    fn this_process_is_listed_with_its_memory() {
        let all = list().unwrap();
        let me = all.iter().find(|r| r.key == std::process::id().to_string()).unwrap();
        assert!(me.stamp > 1_000_000 && me.flags == 0 && me.subtitle.contains("CPU"), "{me:?}");
        assert!(all.iter().any(|r| r.key == "1" && r.flags == flag::FOREIGN), "launchd belongs to the system");
    }

    #[test]
    fn a_child_can_be_ended_gently_or_not() {
        for (force, signal) in [(false, 15), (true, 9)] {
            let mut child = std::process::Command::new("sleep").arg("60").spawn().unwrap();
            kill(child.id().into(), force).unwrap();
            assert_eq!(child.wait().unwrap().signal(), Some(signal));
            assert_eq!(kill(child.id().into(), force), Err(Failure::Failed("That process has already ended.".into())));
        }
        for pid in [-1, 0, 1, std::process::id().into(), i64::MAX] {
            assert!(kill(pid, true).is_err(), "{pid}");
        }
    }

    #[test]
    fn ticks_are_turned_into_seconds() {
        unsafe extern "C" {
            safe fn mach_absolute_time() -> u64;
        }
        let before = mach_absolute_time();
        std::thread::sleep(std::time::Duration::from_millis(1100));
        assert_eq!(seconds(mach_absolute_time() - before), 1);
    }

    #[test]
    fn helpers_belong_to_their_app() {
        assert_eq!(bundle("/Applications/A.app/Contents/Helpers/B.app/Contents/MacOS/B"), Some("/Applications/A.app"));
        assert_eq!(bundle("/usr/sbin/cfprefsd"), None);
    }
}
