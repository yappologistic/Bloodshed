//! Disk work behind the file tools: renaming in bulk, resizing images, and the hosts file.
//! Everything here runs off the UI thread and leaves the originals whole if it fails half way.

use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageFormat, imageops::FilterType};
use std::io;
use std::path::{Path, PathBuf};

/// What a file tool did, sent back to its page.
pub enum Outcome {
    /// Images picked or dropped with their sizes, and how many files were not images.
    Images(Vec<Picture>, usize),
    Renamed {
        pairs: Vec<(PathBuf, PathBuf)>,
        undone: bool,
        result: Result<(), String>,
    },
    Resized {
        done: usize,
        folder: PathBuf,
        failed: Vec<String>,
    },
    Hosts(Result<String, String>),
    HostsSaved(Result<String, String>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
}

/// The two things renaming needs of a disk, so that tests can bring one that ignores case or fails.
trait Disk {
    fn holds(&self, path: &Path) -> bool;
    fn mv(&mut self, from: &Path, to: &Path) -> io::Result<()>;
}
struct Real;
impl Disk for Real {
    fn holds(&self, path: &Path) -> bool {
        path.symlink_metadata().is_ok()
    }
    fn mv(&mut self, from: &Path, to: &Path) -> io::Result<()> {
        std::fs::rename(from, to)
    }
}

/// Renames every pair or none, and never over a file. A swap (`a` to `b`, `b` to `a`) works.
pub fn rename(pairs: &[(PathBuf, PathBuf)]) -> io::Result<()> {
    rename_on(&mut Real, pairs)
}
fn rename_on(disk: &mut impl Disk, pairs: &[(PathBuf, PathBuf)]) -> io::Result<()> {
    let mut moved = vec![];
    let done = move_all(disk, pairs, &mut moved);
    if done.is_err() {
        for (from, to) in moved.into_iter().rev() {
            // A step back that fails leaves a file where the next would go: better a file with
            // a strange name than one written over.
            if !disk.holds(&from) {
                disk.mv(&to, &from).ok();
            }
        }
    }
    done
}
fn move_all(disk: &mut impl Disk, pairs: &[(PathBuf, PathBuf)], moved: &mut Vec<(PathBuf, PathBuf)>) -> io::Result<()> {
    let mut step = |disk: &mut _, from: PathBuf, to: PathBuf| {
        if Disk::holds(disk, &to) {
            return Err(taken(&to));
        }
        Disk::mv(disk, &from, &to)?;
        moved.push((from, to));
        Ok(())
    };
    // One that is gone could have its name taken by another of these, and that one would move twice.
    if let Some((from, _)) = pairs.iter().find(|(from, _)| !disk.holds(from)) {
        return Err(io::Error::new(io::ErrorKind::NotFound, format!("{} is not there any more.", quoted(from))));
    }
    // Names that are free are taken at once. Once in each direction, and a whole row of files can
    // move up or down by one: the end of the app half way then leaves only names somebody wanted.
    let mut left = pairs.to_vec();
    for _ in 0..2 {
        let (wait, go): (Vec<_>, Vec<_>) = (vec![], left);
        left = wait;
        for (from, to) in go {
            if disk.holds(&to) { left.push((from, to)) } else { step(disk, from, to)? }
        }
        left.reverse();
    }
    // What is left waits for another of its own kind, as in a swap, so it has to move aside.
    for (i, (from, _)) in left.iter_mut().enumerate() {
        let aside = from.with_file_name(format!(".bloodshed-{}-{i}", std::process::id()));
        step(disk, std::mem::replace(from, aside.clone()), aside)?;
    }
    left.into_iter().try_for_each(|(from, to)| step(disk, from, to))
}
fn taken(path: &Path) -> io::Error {
    io::Error::new(io::ErrorKind::AlreadyExists, format!("{} is already taken.", quoted(path)))
}
fn quoted(path: &Path) -> String {
    format!("“{}”", path.file_name().unwrap_or_default().to_string_lossy())
}

/// The size is the one it is seen in: cameras write a picture lying down and note which way is up.
pub fn picture(path: &Path) -> Option<Picture> {
    use image::metadata::Orientation::{Rotate90, Rotate90FlipH, Rotate270, Rotate270FlipH};
    let mut file = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    let (mut width, mut height) = file.dimensions();
    if let Ok(Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH) = file.orientation() {
        (width, height) = (height, width);
    }
    Some(Picture { path: path.into(), width, height })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SaveAs {
    #[default]
    Same,
    Png,
    Jpeg,
    Webp,
}

/// The size a picture gets when it must fit `width` by `height`; 0 leaves that side free.
pub fn fit(from: (u32, u32), width: u32, height: u32) -> (u32, u32) {
    let k = |want: u32, have: u32| if want == 0 { f64::INFINITY } else { f64::from(want) / f64::from(have.max(1)) };
    let k = k(width, from.0).min(k(height, from.1));
    if !k.is_finite() {
        return from;
    }
    let side = |n: u32| ((f64::from(n) * k).round() as u32).max(1);
    (side(from.0), side(from.1))
}

/// Writes a resized copy beside the original, never over it. Gives back the new path.
pub fn resize(picture: &Picture, width: u32, height: u32, save: SaveAs) -> Result<PathBuf, String> {
    let name = picture.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let fail = |e: &dyn std::fmt::Display| format!("{name}: {e}");
    let reader =
        image::ImageReader::open(&picture.path).map_err(|e| fail(&e))?.with_guessed_format().map_err(|e| fail(&e))?;
    let format = reader.format();
    let mut file = reader.into_decoder().map_err(|e| fail(&e))?;
    let upright = file.orientation().map_err(|e| fail(&e))?;
    let mut source = DynamicImage::from_decoder(file).map_err(|e| fail(&e))?;
    // The copy has no such note.
    source.apply_orientation(upright);
    let (w, h) = fit((source.width(), source.height()), width, height);
    if u64::from(w) * u64::from(h) > 200_000_000 {
        return Err(format!("{name}: {w} × {h} is too large."));
    }
    let out = source.resize_exact(w, h, FilterType::Lanczos3);
    let format = match save {
        SaveAs::Png => ImageFormat::Png,
        SaveAs::Jpeg => ImageFormat::Jpeg,
        SaveAs::Webp => ImageFormat::WebP,
        SaveAs::Same => format.unwrap_or(ImageFormat::Png),
    };
    let ext = match save {
        SaveAs::Same => picture.path.extension().and_then(|e| e.to_str()).unwrap_or("png").to_owned(),
        _ => format.extensions_str()[0].to_owned(),
    };
    let stem = picture.path.file_stem().unwrap_or_default().to_string_lossy();
    let path = free(&picture.path.with_file_name(format!("{stem} {w}x{h}.{ext}")));
    let mut bytes = Vec::new();
    if format == ImageFormat::Jpeg {
        // It knows no transparency, and what is under that is black more often than not.
        let mut page = image::RgbaImage::from_pixel(w, h, image::Rgba([255; 4]));
        image::imageops::overlay(&mut page, &out.to_rgba8(), 0, 0);
        let rgb = DynamicImage::from(page).to_rgb8();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 90)
            .write_image(&rgb, w, h, image::ExtendedColorType::Rgb8)
            .map_err(|e| fail(&e))?;
    } else {
        out.write_to(&mut io::Cursor::new(&mut bytes), format).map_err(|e| fail(&e))?;
    }
    std::fs::write(&path, bytes).map_err(|e| fail(&e))?;
    Ok(path)
}

/// `path`, or the first of `name (2)`, `name (3)`, ... that is not there yet.
pub fn free(path: &Path) -> PathBuf {
    if !path.exists() {
        return path.into();
    }
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..).map(|n| path.with_file_name(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).expect("some number is free")
}

pub fn hosts_path() -> PathBuf {
    if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        Path::new(&root).join(r"System32\drivers\etc\hosts")
    } else {
        "/etc/hosts".into()
    }
}

pub fn read_hosts() -> Result<String, String> {
    std::fs::read_to_string(hosts_path()).map_err(|e| e.to_string())
}

/// Puts what the first file holds in place of the second.
type Way<'a> = &'a dyn Fn(&Path, &Path) -> Result<(), String>;

/// Replaces the hosts file. Tries plainly first, then asks for admin rights with the system's own
/// prompt. The old file is kept in `keep`.
pub fn write_hosts(text: &str, keep: &Path) -> Result<PathBuf, String> {
    replace_file(&hosts_path(), text, keep, &[&|from, to| swap_in(from, to).map_err(|e| e.to_string()), &elevated_swap])
}

fn replace_file(live: &Path, text: &str, keep: &Path, ways: &[Way]) -> Result<PathBuf, String> {
    let old = std::fs::read(live).map_err(|e| e.to_string())?;
    let (backup, draft) = (keep.join("hosts.backup"), keep.join("hosts.draft"));
    let draft_of = |bytes: &[u8]| std::fs::create_dir_all(keep).and_then(|()| std::fs::write(&draft, bytes));
    // An emptied file is damage, and must not take the place of the last good one.
    if !old.trim_ascii().is_empty() || !backup.exists() {
        draft_of(&old)
            .and_then(|()| std::fs::rename(&draft, &backup))
            .map_err(|e| format!("Could not back up the old file: {e}"))?;
    }
    draft_of(text.as_bytes()).map_err(|e| e.to_string())?;
    let mut done = Err(String::new());
    for way in ways {
        done = done.or_else(|_| way(&draft, live));
    }
    std::fs::remove_file(&draft).ok();
    done?;
    // The systems' own prompts do not always say that the answer was no, so only the file counts.
    match std::fs::read(live) {
        Ok(now) if now == text.as_bytes() => Ok(backup),
        Ok(now) if now == old => Err("The hosts file did not change.".into()),
        _ => Err(format!("The hosts file is not what was written. The old one is in {}", backup.display())),
    }
}

/// Whole or not at all: the copy is made beside the old file and then takes its name.
fn swap_in(from: &Path, to: &Path) -> io::Result<()> {
    let beside = to.with_file_name("hosts.bloodshed");
    let done = std::fs::copy(from, &beside)
        .and_then(|_| std::fs::set_permissions(&beside, std::fs::metadata(to)?.permissions()))
        .and_then(|()| std::fs::rename(&beside, to));
    if done.is_err() {
        std::fs::remove_file(&beside).ok();
    }
    done
}
/// The same for a shell with admin rights.
const SWAP_IN: &str = r#"cp "$1" "$2.bloodshed" && chmod 644 "$2.bloodshed" && mv -f "$2.bloodshed" "$2" || { rm -f "$2.bloodshed"; exit 1; }"#;
/// The same for PowerShell, which starts another one that has them. 126: the prompt was declined.
fn powershell_swap(from: &str, to: &str) -> String {
    let quote = |s: &str| s.replace('\'', "''");
    let (from, to) = (quote(from), quote(to));
    let inner = format!(
        "$ErrorActionPreference = 'Stop'; try {{ Copy-Item -LiteralPath '{from}' -Destination '{to}.bloodshed' -Force; \
         Set-ItemProperty -LiteralPath '{to}' -Name IsReadOnly -Value $false; \
         [IO.File]::Replace('{to}.bloodshed', '{to}', [NullString]::Value) }} \
         catch {{ Remove-Item -LiteralPath '{to}.bloodshed' -ErrorAction Ignore; exit 1 }}"
    );
    format!(
        "$ErrorActionPreference = 'Stop'; try {{ $p = Start-Process powershell -Verb RunAs -Wait -PassThru -WindowStyle Hidden \
         -ArgumentList '-NoProfile','-Command','{}' }} catch {{ exit 126 }}; exit $p.ExitCode",
        quote(&inner)
    )
}

fn elevated_swap(from: &Path, to: &Path) -> Result<(), String> {
    use std::process::Command;
    let (from, to) = (from.display().to_string(), to.display().to_string());
    let mut command = if cfg!(target_os = "macos") {
        let quote = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
        let script = format!(
            r#"do shell script "/bin/sh -c " & quoted form of "{}" & " sh " & quoted form of "{}" & " " & quoted form of "{}" with administrator privileges"#,
            quote(SWAP_IN),
            quote(&from),
            quote(&to)
        );
        let mut c = Command::new("/usr/bin/osascript");
        c.args(["-e", &script]);
        c
    } else if cfg!(windows) {
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-Command", &powershell_swap(&from, &to)]);
        c
    } else {
        let mut c = Command::new("pkexec");
        c.args(["/bin/sh", "-c", SWAP_IN, "sh", &from, &to]);
        c
    };
    match bloodshed_platform::clean(&mut command).output() {
        Ok(out) if out.status.success() => Ok(()),
        // 126 and 127 from pkexec: the prompt was dismissed, or the user may not.
        Ok(out) if !cfg!(target_os = "macos") && matches!(out.status.code(), Some(126 | 127)) => Err("Admin rights were not given, so nothing changed.".into()),
        Ok(out) => {
            let said = String::from_utf8_lossy(&out.stderr);
            Err(if said.contains("-128") {
                "Admin rights were not given, so nothing changed.".into()
            } else if said.trim().is_empty() {
                "The hosts file could not be replaced, so nothing changed.".into()
            } else {
                said.trim().to_owned()
            })
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Err("This system has no way to ask for admin rights here (pkexec is missing). Edit the file from a terminal instead.".into()),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bloodshed-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_swap_renames_and_a_clash_changes_nothing() {
        let dir = folder("rename");
        let at = |n: &str| dir.join(n);
        for n in ["a", "b", "c"] {
            std::fs::write(at(n), n).unwrap();
        }
        rename(&[(at("a"), at("b")), (at("b"), at("a"))]).unwrap();
        assert_eq!(std::fs::read_to_string(at("a")).unwrap(), "b");
        let e = rename(&[(at("a"), at("x")), (at("b"), at("c"))]).unwrap_err();
        assert!(e.to_string().contains("“c” is already taken"));
        assert!(rename(&[(at("a"), at("x")), (at("b"), at("x"))]).is_err());
        assert!(at("a").exists() && at("b").exists() && !at("x").exists());
        // The second file is missing: the first goes back where it was.
        assert!(rename(&[(at("a"), at("x")), (at("gone"), at("y"))]).is_err());
        assert_eq!(std::fs::read_to_string(at("a")).unwrap(), "b");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3, "nothing left lying around");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_what_is_in_the_file_counts_as_saved() {
        let dir = folder("hosts");
        let (live, keep) = (dir.join("hosts"), dir.join("keep"));
        std::fs::write(&live, "old\n").unwrap();
        let read = |path: &Path| std::fs::read_to_string(path).unwrap();
        let no: Way = &|_, _| Err("no".into());
        // Says yes and does nothing, as a declined prompt on Windows once did.
        let liar: Way = &|_, _| Ok(());
        let e = replace_file(&live, "new\n", &keep, &[no, liar]).unwrap_err();
        assert!(e.contains("did not change"), "{e}");
        let half: Way = &|_, to| std::fs::write(to, "ne").map_err(|e| e.to_string());
        let e = replace_file(&live, "new\n", &keep, &[half]).unwrap_err();
        assert!(e.contains("not what was written"), "{e}");
        // The file is emptied now. What was good stays in the backup.
        std::fs::write(&live, "\n").unwrap();
        assert_eq!(read(&keep.join("hosts.backup")), "old\n");
        let plain: Way = &|from, to| swap_in(from, to).map_err(|e| e.to_string());
        let backup = replace_file(&live, "new\n", &keep, &[plain, no]).unwrap();
        assert_eq!((read(&live), read(&backup)), ("new\n".into(), "old\n".into()));
        replace_file(&live, "newer\n", &keep, &[plain]).unwrap();
        assert_eq!((read(&live), read(&backup)), ("newer\n".into(), "new\n".into()));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "nothing left lying around");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The disk is full half way: a limit on the size of a file does the same.
    #[test]
    #[cfg(unix)]
    fn a_file_replaced_with_admin_rights_is_whole_or_as_it_was() {
        let dir = folder("root");
        let (from, to) = (dir.join("it's new"), dir.join("hosts"));
        std::fs::write(&from, "x".repeat(100_000)).unwrap();
        for (limit, whole) in [("ulimit -f 8; ", false), ("", true)] {
            std::fs::write(&to, "old").unwrap();
            let done = std::process::Command::new("/bin/sh")
                .args(["-c", &format!("{limit}{SWAP_IN}"), "sh"])
                .args([&from, &to])
                .output()
                .unwrap();
            assert_eq!(done.status.success(), whole);
            assert_eq!(std::fs::read(&to).unwrap().len(), if whole { 100_000 } else { 3 });
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "nothing left lying around");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Without the prompt, which nobody could answer here.
    #[test]
    #[cfg(windows)]
    fn powershell_replaces_a_file_and_hears_a_no() {
        let dir = folder("it's admin");
        let (from, to) = (dir.join("draft"), dir.join("hosts"));
        std::fs::write(&from, "new").unwrap();
        std::fs::write(&to, "old").unwrap();
        let script = powershell_swap(from.to_str().unwrap(), to.to_str().unwrap());
        let run = |script: String| {
            std::process::Command::new("powershell").args(["-NoProfile", "-Command", &script]).status().unwrap().code()
        };
        assert_eq!(run(script.replace("powershell -Verb RunAs", "no-such-program")), Some(126));
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "old");
        assert_eq!(run(script.replace(" -Verb RunAs", "")), Some(0));
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "new");
        std::fs::remove_file(&from).unwrap();
        std::fs::write(&to, "old").unwrap();
        assert_eq!(run(script.replace(" -Verb RunAs", "")), Some(1));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "nothing left lying around");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Files by name with what is in them. `folds`: the disk takes `a` and `A` for one name.
    /// `fails` counts down to a move that goes wrong.
    #[derive(Clone)]
    struct Made {
        files: Vec<(String, u32)>,
        folds: bool,
        fails: Option<usize>,
        /// How many files went under a name nobody asked for.
        aside: usize,
    }
    impl Made {
        fn at(&self, path: &Path) -> Option<usize> {
            let name = path.to_str().unwrap();
            self.files.iter().position(|(n, _)| if self.folds { n.eq_ignore_ascii_case(name) } else { n == name })
        }
    }
    impl Disk for Made {
        fn holds(&self, path: &Path) -> bool {
            self.at(path).is_some()
        }
        fn mv(&mut self, from: &Path, to: &Path) -> io::Result<()> {
            if let Some(n) = self.fails {
                self.fails = n.checked_sub(1);
                if n == 0 {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
            }
            let Some(at) = self.at(from) else {
                self.fails = None; // One thing goes wrong at a time, or there is no way back.
                return Err(io::ErrorKind::NotFound.into());
            };
            let (_, held) = self.files.remove(at);
            self.aside += usize::from(to.to_str().unwrap().starts_with(".bloodshed"));
            // As the systems do it: whatever was there is gone.
            if let Some(there) = self.at(to) {
                self.files.remove(there);
            }
            self.files.push((to.to_str().unwrap().into(), held));
            Ok(())
        }
    }

    /// Every set of files over four names, every way to rename up to three of them, on both kinds
    /// of disk, with a failure at every step or none: all are renamed or none, and nothing is lost.
    #[test]
    fn renaming_never_loses_a_file() {
        const NAMES: [&str; 4] = ["a", "A", "b", "B"];
        let sorted = |files: &[(String, u32)], folds: bool| {
            let mut files = files.to_vec();
            if folds {
                files.iter_mut().for_each(|(name, _)| name.make_ascii_lowercase());
            }
            files.sort();
            files
        };
        let (mut tried, mut done) = (0, 0);
        for folds in [false, true] {
            for there in 1u32..16 {
                let files: Vec<_> =
                    (0..4u32).filter(|i| there >> i & 1 == 1).map(|i| (NAMES[i as usize].to_owned(), i)).collect();
                if folds && (there & 3 == 3 || there & 12 == 12) {
                    continue; // Such a disk cannot hold both.
                }
                // One digit for each name: what it becomes, or 4 for left alone.
                for plan in 0..5usize.pow(4) {
                    let pairs: Vec<(PathBuf, PathBuf)> = (0..4)
                        .map(|i| (i, plan / 5usize.pow(i as u32) % 5))
                        .filter(|&(i, to)| to < 4 && to != i)
                        .map(|(i, to)| (NAMES[i].into(), NAMES[to].into()))
                        .collect();
                    // A disk that ignores case answers to names no file has, but nobody picks those.
                    let picked = |from: &Path| files.iter().any(|(n, _)| from.to_str() == Some(n));
                    if pairs.is_empty() || pairs.len() > 3 || folds && !pairs.iter().all(|(from, _)| picked(from)) {
                        continue;
                    }
                    for fails in std::iter::once(None).chain((0..2 * pairs.len()).map(Some)) {
                        let start = Made { files: files.clone(), folds, fails: None, aside: 0 };
                        let mut disk = Made { files: files.clone(), folds, fails, aside: 0 };
                        let result = rename_on(&mut disk, &pairs);
                        let ok = result.is_ok();
                        let held = pairs.iter().filter(|(_, to)| start.holds(to)).count();
                        assert!(
                            !ok || disk.aside <= held,
                            "only a file whose new name is taken moves aside: {pairs:?}"
                        );
                        let want: Vec<_> = files
                            .iter()
                            .map(|(n, held)| {
                                let to = pairs.iter().find(|(from, _)| from.to_str() == Some(n));
                                (to.map_or(n.clone(), |(_, to)| to.to_str().unwrap().to_owned()), *held)
                            })
                            .collect();
                        let mut want = if result.is_ok() { want } else { files.clone() };
                        // A clash, and then a fault on the way back: names may be off, contents not.
                        if fails.is_some()
                            && disk.fails.is_none()
                            && result.is_err_and(|e| e.kind() == io::ErrorKind::AlreadyExists)
                        {
                            disk.files.iter_mut().chain(&mut want).for_each(|(name, _)| name.clear());
                        }
                        assert_eq!(
                            sorted(&disk.files, folds),
                            sorted(&want, folds),
                            "{files:?} {pairs:?} {folds} {fails:?}"
                        );
                        tried += 1;
                        done += u32::from(ok);
                    }
                }
            }
        }
        assert!(tried > 10_000 && done > 500, "{done} of {tried} went through");
    }

    /// If the app ends half way, every file has its old name or its new one.
    #[test]
    fn a_row_of_files_moves_by_one_without_a_strange_name() {
        let name = |i: u32| PathBuf::from(format!("{i:03}"));
        for up in [true, false] {
            let files = (1..=100).map(|i| (name(i).to_str().unwrap().to_owned(), i)).collect();
            let mut disk = Made { files, folds: false, fails: None, aside: 0 };
            let pairs: Vec<_> = (1..=100).map(|i| (name(i), name(if up { i + 1 } else { i - 1 }))).collect();
            rename_on(&mut disk, &pairs).unwrap();
            assert!(disk.files.iter().all(|(n, i)| *n == format!("{:03}", if up { i + 1 } else { i - 1 })));
            assert_eq!(disk.aside, 0);
        }
    }

    #[test]
    fn pictures_fit_and_never_overwrite() {
        assert_eq!(fit((4000, 3000), 800, 0), (800, 600));
        assert_eq!(fit((4000, 3000), 800, 300), (400, 300));
        assert_eq!(fit((10, 4000), 0, 100), (1, 100));
        assert_eq!(fit((10, 20), 0, 0), (10, 20));
        let dir = folder("resize");
        let path = dir.join("Größe.png");
        image::RgbaImage::from_pixel(40, 20, image::Rgba([200, 10, 30, 255])).save(&path).unwrap();
        let picture = picture(&path).unwrap();
        assert_eq!((picture.width, picture.height), (40, 20));
        let first = resize(&picture, 20, 0, SaveAs::Same).unwrap();
        assert_eq!(first.file_name().unwrap(), "Größe 20x10.png");
        let second = resize(&picture, 20, 0, SaveAs::Jpeg).unwrap();
        let third = resize(&picture, 20, 0, SaveAs::Same).unwrap();
        assert_eq!(third.file_name().unwrap(), "Größe 20x10 (2).png");
        assert_eq!(super::picture(&second).unwrap().width, 20);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Phones write a picture down as the sensor saw it and note beside it which way is up.
    #[test]
    fn a_photo_taken_upright_stays_upright() {
        let dir = folder("upright");
        let path = dir.join("photo.jpg");
        let (red, blue) = (image::Rgb([220, 0, 0]), image::Rgb([0, 0, 220]));
        let seen = image::RgbImage::from_fn(80, 40, |x, _| if x < 40 { red } else { blue });
        let mut bytes = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 95);
        // One entry: orientation, "turn it right to see it".
        let note = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        encoder.set_exif_metadata(note.to_vec()).unwrap();
        encoder.write_image(&seen, 80, 40, image::ExtendedColorType::Rgb8).unwrap();
        std::fs::write(&path, bytes).unwrap();
        let photo = picture(&path).unwrap();
        assert_eq!((photo.width, photo.height), (40, 80), "as every viewer shows it");
        for save in [SaveAs::Same, SaveAs::Png] {
            let small = image::open(resize(&photo, 20, 0, save).unwrap()).unwrap().to_rgb8();
            assert_eq!(small.dimensions(), (20, 40));
            assert!(small.get_pixel(10, 5)[0] > 150 && small.get_pixel(10, 35)[2] > 150, "red on top, blue below");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_is_transparent_is_white_where_a_format_has_no_transparency() {
        let dir = folder("clear");
        let path = dir.join("logo.png");
        let ink = image::Rgba([0, 0, 0, 255]);
        let logo = image::RgbaImage::from_fn(80, 40, |x, _| if x < 40 { ink } else { image::Rgba([0; 4]) });
        logo.save(&path).unwrap();
        let small = image::open(resize(&picture(&path).unwrap(), 40, 0, SaveAs::Jpeg).unwrap()).unwrap().to_rgb8();
        assert!(small.get_pixel(5, 10)[0] < 40 && small.get_pixel(35, 10)[0] > 215, "a black logo can still be seen");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
