//! The process list from `/proc`, and ending one safely.

use crate::shared::duration;
use crate::{Failure, Record, Result, flag};
use rustix::process::{Pid, PidfdFlags, Signal, geteuid, pidfd_open, pidfd_send_signal};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

struct Stat {
    name: String,
    parent: i32,
    kernel: bool,
    cpu_seconds: u64,
    resident: u64,
}

/// `/proc/<pid>/stat`. The name may itself hold spaces and brackets, so it ends at the last one.
fn parse_stat(text: &str, ticks: u64, page: u64) -> Option<Stat> {
    let (head, tail) = text.rsplit_once(')')?;
    let name = head.split_once('(')?.1.to_owned();
    let fields: Vec<&str> = tail.split_ascii_whitespace().collect();
    let number = |i: usize| fields.get(i)?.parse::<u64>().ok();
    const PF_KTHREAD: u64 = 0x0020_0000;
    Some(Stat {
        name,
        parent: fields.get(1)?.parse().ok()?,
        kernel: number(6)? & PF_KTHREAD != 0,
        cpu_seconds: (number(11)? + number(12)?) / ticks.max(1),
        resident: number(21)? * page,
    })
}

fn read_stat(pid: i32) -> Option<Stat> {
    let text = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
    parse_stat(
        &String::from_utf8_lossy(&text),
        rustix::param::clock_ticks_per_second(),
        rustix::param::page_size() as u64,
    )
}

fn owner(pid: i32) -> Option<u32> {
    std::fs::metadata(format!("/proc/{pid}")).ok().map(|m| m.uid())
}

pub fn list() -> Result<Vec<Record>> {
    let me = geteuid().as_raw();
    let entries = std::fs::read_dir("/proc").map_err(|e| Failure::Failed(format!("Could not read /proc: {e}")))?;
    let mut out: Vec<Record> = entries
        .flatten()
        .filter_map(|entry| {
            let pid: i32 = entry.file_name().to_str()?.parse().ok()?;
            // It may end between any two of these lines. Then it is not in the list.
            let stat = read_stat(pid).filter(|s| !s.kernel)?;
            let args = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
            let program =
                args.split(|b| *b == 0).next().map(|a| String::from_utf8_lossy(a).into_owned()).unwrap_or_default();
            let name = full_name(&stat.name, &program);
            let foreign = owner(pid)? != me;
            Some(Record {
                key: pid.to_string(),
                // Its memory is the stamp, and is shown from that.
                subtitle: format!("{} CPU", duration(stat.cpu_seconds)),
                // The path only: arguments may hold passwords, and this text is searched and shown.
                keywords: format!("{pid} {program}"),
                icon: name.clone(),
                title: name,
                stamp: stat.resident,
                flags: if foreign { flag::FOREIGN } else { 0 },
            })
        })
        .collect();
    out.sort_by(|a, b| b.stamp.cmp(&a.stamp).then_with(|| a.title.cmp(&b.title)));
    Ok(out)
}

/// The kernel cuts names at 15 bytes. The command line has the rest, unless it was rewritten.
fn full_name(short: &str, program: &str) -> String {
    let long = program.rsplit('/').next().unwrap_or_default();
    if short.len() == 15 && long.starts_with(short) { long.into() } else { short.into() }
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
    let raw = i32::try_from(pid).map_err(|_| gone())?;
    let pid = Pid::from_raw(raw).ok_or_else(gone)?;
    // Hold on to the process first, so what is checked below is what gets the signal, even if the
    // number is reused in between.
    let handle = pidfd_open(pid, PidfdFlags::empty()).map_err(|_| gone())?;
    let stat = read_stat(raw).ok_or_else(gone)?;
    if stat.kernel || raw == 2 || stat.parent == 2 {
        return no(format!("{} is part of the kernel and cannot be ended.", stat.name));
    }
    let uid = owner(raw).ok_or_else(gone)?;
    if uid != geteuid().as_raw() {
        return no(format!("{} belongs to {}, not to you.", stat.name, user_name(uid)));
    }
    pidfd_send_signal(&handle, if force { Signal::KILL } else { Signal::TERM }).map_err(|e| match e {
        rustix::io::Errno::SRCH => gone(),
        e => Failure::Failed(format!("{} could not be ended: {e}", stat.name)),
    })
}

fn user_name(uid: u32) -> String {
    let users = std::fs::read_to_string(Path::new("/etc/passwd")).unwrap_or_default();
    users
        .lines()
        .find_map(|line| {
            let mut fields = line.split(':');
            let name = fields.next()?;
            (fields.nth(1)?.parse() == Ok(uid)).then(|| name.to_owned())
        })
        .unwrap_or_else(|| format!("user {uid}"))
}

/// Whether a program of this name runs, for finding out who handles the lock screen.
pub fn running(names: &[&str]) -> bool {
    std::fs::read_dir("/proc").into_iter().flatten().flatten().any(|entry| {
        std::fs::read_to_string(entry.path().join("comm")).is_ok_and(|name| names.contains(&name.trim_end()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::{CommandExt, ExitStatusExt};
    use std::process::Command;

    #[test]
    fn stat_survives_hostile_names() {
        let line = "42 (a) R (b c) S 7 42 42 0 -1 4194560 100 0 0 0 250 150 0 0 20 0 1 0 5000 9000000 256 18446744073709551615 1";
        let stat = parse_stat(line, 100, 4096).unwrap();
        assert_eq!((stat.name.as_str(), stat.parent, stat.kernel), ("a) R (b c", 7, false));
        assert_eq!((stat.cpu_seconds, stat.resident), (4, 1_048_576));
        assert!(parse_stat("nonsense", 100, 4096).is_none());
    }

    #[test]
    fn cut_names_are_completed() {
        assert_eq!(full_name("gnome-text-edit", "/usr/bin/gnome-text-editor"), "gnome-text-editor");
        assert_eq!(full_name("Web Content", "/usr/lib/firefox"), "Web Content");
    }

    #[test]
    fn this_process_is_listed_with_its_memory() {
        let all = list().unwrap();
        let me = all.iter().find(|r| r.key == std::process::id().to_string()).unwrap();
        assert!(
            me.stamp > 1_000_000 && !me.subtitle.contains("MB") && me.flags == 0 && me.keywords.contains('/'),
            "{me:?}"
        );
        assert!(all.windows(2).all(|w| w[0].stamp >= w[1].stamp));
    }

    #[test]
    fn a_child_can_be_ended_gently_or_not() {
        for (force, signal) in [(false, 15), (true, 9)] {
            let mut child = Command::new("sleep").arg("60").spawn().unwrap();
            kill(child.id().into(), force).unwrap();
            assert_eq!(child.wait().unwrap().signal(), Some(signal));
            assert_eq!(kill(child.id().into(), force), Err(Failure::Failed("That process has already ended.".into())));
        }
    }

    #[test]
    fn some_processes_are_off_limits() {
        for pid in [-1, 0, 1, std::process::id().into(), i64::MAX] {
            assert!(kill(pid, true).is_err(), "{pid}");
        }
        if !geteuid().is_root() {
            return;
        }
        let mut other = Command::new("sleep").arg("60").uid(1).spawn().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        let refused = kill(other.id().into(), true);
        other.kill().unwrap();
        other.wait().unwrap();
        assert_eq!(refused, Err(Failure::Failed("sleep belongs to daemon, not to you.".into())));
    }
}
