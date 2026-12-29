//! Emptying the trash as the freedesktop.org specification lays it out: one folder in the home
//! directory and up to two at the top of every other file system.

use super::env::Env;
use crate::{Failure, Result};
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

pub fn empty(env: &Env) -> Result<()> {
    let uid = rustix::process::geteuid().as_raw();
    let mounts = fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    let mut folders = vec![env.data.join("Trash")];
    for top in mount_points(&mounts) {
        folders.extend(on_mount(&top, uid));
    }
    let mut kept = Vec::new();
    for folder in folders {
        empty_one(&folder, &mut kept);
    }
    match kept.as_slice() {
        [] => Ok(()),
        [(path, why)] => Err(Failure::Failed(format!("{} could not be deleted: {why}", path.display()))),
        [(path, why), rest @ ..] => {
            Err(Failure::Failed(format!("{} and {} more could not be deleted: {why}", path.display(), rest.len())))
        }
    }
}

/// Mount points a person could have trashed something on.
fn mount_points(mountinfo: &str) -> Vec<PathBuf> {
    const NOT_DISKS: &[&str] = &[
        "proc",
        "sysfs",
        "devtmpfs",
        "devpts",
        "tmpfs",
        "cgroup",
        "cgroup2",
        "securityfs",
        "debugfs",
        "tracefs",
        "pstore",
        "bpf",
        "mqueue",
        "hugetlbfs",
        "configfs",
        "fusectl",
        "autofs",
        "squashfs",
        "overlay",
        "nsfs",
        "efivarfs",
        "binfmt_misc",
        "ramfs",
        "rpc_pipefs",
        "fuse.portal",
        "fuse.gvfsd-fuse",
        "fuse.snapfuse",
    ];
    mountinfo
        .lines()
        .filter_map(|line| {
            let (left, right) = line.split_once(" - ")?;
            if NOT_DISKS.contains(&right.split(' ').next()?) {
                return None;
            }
            let point = left.split(' ').nth(4)?;
            // Spaces and tabs are written in octal.
            let mut plain = Vec::new();
            let bytes = point.as_bytes();
            let mut i = 0;
            while i < bytes.len() {
                let code = (bytes[i] == b'\\')
                    .then(|| point.get(i + 1..i + 4))
                    .flatten()
                    .and_then(|o| u8::from_str_radix(o, 8).ok());
                plain.push(code.unwrap_or(bytes[i]));
                i += if code.is_some() { 4 } else { 1 };
            }
            use std::os::unix::ffi::OsStringExt;
            Some(PathBuf::from(std::ffi::OsString::from_vec(plain)))
        })
        .collect()
}

/// The two places the specification allows. A shared `.Trash` counts only if it is a real folder
/// with the sticky bit; otherwise someone else could have put it there.
fn on_mount(top: &Path, uid: u32) -> Vec<PathBuf> {
    let shared = top.join(".Trash");
    let trusted = shared.symlink_metadata().is_ok_and(|m| m.is_dir() && m.permissions().mode() & 0o1000 != 0);
    [trusted.then(|| shared.join(uid.to_string())), Some(top.join(format!(".Trash-{uid}")))]
        .into_iter()
        .flatten()
        .filter(|dir| dir.symlink_metadata().is_ok_and(|m| m.is_dir() && m.uid() == uid))
        .collect()
}

fn empty_one(trash: &Path, kept: &mut Vec<(PathBuf, std::io::Error)>) {
    // `files` first: if it stops halfway, what is left can still be restored from its `info`.
    for entry in fs::read_dir(trash.join("files")).into_iter().flatten().flatten() {
        let path = entry.path();
        let mut info = entry.file_name();
        info.push(".trashinfo");
        match remove(&path) {
            Ok(()) => _ = fs::remove_file(trash.join("info").join(info)),
            Err(e) => kept.push((path, e)),
        }
    }
    // Then the records of files that are already gone.
    for entry in fs::read_dir(trash.join("info")).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let file = name.to_string_lossy().strip_suffix(".trashinfo").map(|n| trash.join("files").join(n));
        if file.is_none_or(|f| f.symlink_metadata().is_err()) {
            _ = fs::remove_file(entry.path());
        }
    }
    _ = fs::remove_file(trash.join("directorysizes"));
}

/// Never follows a link out of the trash. A read-only folder is unlocked first, as it is ours.
fn remove(path: &Path) -> std::io::Result<()> {
    if !path.symlink_metadata()?.is_dir() {
        return fs::remove_file(path);
    }
    match fs::remove_dir_all(path) {
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            unlock(path);
            fs::remove_dir_all(path)
        }
        done => done,
    }
}

fn unlock(dir: &Path) {
    _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            unlock(&entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_goes_and_nothing_outside_is_touched() {
        let home = tempfile::tempdir().unwrap();
        let at = |p: &str| home.path().join(p);
        let trash = at("data/Trash");
        fs::create_dir_all(trash.join("files/folder/locked")).unwrap();
        fs::create_dir_all(trash.join("info")).unwrap();
        fs::write(at("precious.txt"), "keep").unwrap();
        fs::create_dir(at("album")).unwrap();
        fs::write(at("album/photo.jpg"), "keep").unwrap();
        std::os::unix::fs::symlink(at("precious.txt"), trash.join("files/link")).unwrap();
        std::os::unix::fs::symlink(at("album"), trash.join("files/folder/link-to-folder")).unwrap();
        fs::write(trash.join("files/folder/locked/x"), "x").unwrap();
        fs::set_permissions(trash.join("files/folder/locked"), fs::Permissions::from_mode(0o555)).unwrap();
        for name in ["folder", "link", "orphan"] {
            fs::write(trash.join(format!("info/{name}.trashinfo")), "[Trash Info]\n").unwrap();
        }
        fs::write(trash.join("directorysizes"), "1 2 folder\n").unwrap();

        let mut kept = vec![];
        empty_one(&trash, &mut kept);
        assert!(kept.is_empty(), "{kept:?}");
        assert_eq!(fs::read_dir(trash.join("files")).unwrap().count(), 0);
        assert_eq!(fs::read_dir(trash.join("info")).unwrap().count(), 0);
        assert!(!trash.join("directorysizes").exists());
        assert_eq!(fs::read_to_string(at("precious.txt")).unwrap(), "keep");
        assert_eq!(fs::read_to_string(at("album/photo.jpg")).unwrap(), "keep");
    }

    #[test]
    fn an_empty_or_missing_trash_is_fine() {
        let mut kept = vec![];
        empty_one(Path::new("/no/such/trash"), &mut kept);
        assert!(kept.is_empty());
    }

    #[test]
    fn other_disks_follow_the_rules() {
        let top = tempfile::tempdir().unwrap();
        let uid = rustix::process::geteuid().as_raw();
        let (shared, own) = (top.path().join(format!(".Trash/{uid}")), top.path().join(format!(".Trash-{uid}")));
        fs::create_dir_all(&shared).unwrap();
        fs::create_dir_all(&own).unwrap();
        assert_eq!(
            on_mount(top.path(), uid),
            std::slice::from_ref(&own),
            "a shared folder without the sticky bit is not trusted"
        );
        fs::set_permissions(top.path().join(".Trash"), fs::Permissions::from_mode(0o1777)).unwrap();
        assert_eq!(on_mount(top.path(), uid), [shared, own.clone()]);
        fs::remove_dir(&own).unwrap();
        std::os::unix::fs::symlink("/etc", &own).unwrap();
        assert_eq!(on_mount(top.path(), uid).len(), 1, "a link is not a trash folder");
    }

    #[test]
    fn disks_are_read_from_the_mount_table() {
        let table = "36 35 98:0 / /media/My\\040Disk rw,noatime master:1 - ext4 /dev/sdb1 rw\n\
                     22 1 0:21 / /proc rw - proc proc rw\n30 1 7:1 / /snap/core/1 ro - squashfs /dev/loop1 ro\n1 0 8:1 / / rw - btrfs /dev/sda1 rw\n";
        assert_eq!(mount_points(table), [PathBuf::from("/media/My Disk"), "/".into()]);
    }
}
