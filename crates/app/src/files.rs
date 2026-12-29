//! Disk work behind the file tools: renaming in bulk, resizing images, and the hosts file.
//! Everything here runs off the UI thread and leaves the originals whole if it fails half way.

use image::{ImageEncoder, ImageFormat, imageops::FilterType};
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

/// Renames every pair or none, and never over a file. A swap (`a` to `b`, `b` to `a`) works: all
/// move aside first.
pub fn rename(pairs: &[(PathBuf, PathBuf)]) -> io::Result<()> {
    rename_on(&mut Real, pairs)
}
fn rename_on(disk: &mut impl Disk, pairs: &[(PathBuf, PathBuf)]) -> io::Result<()> {
    let aside: Vec<PathBuf> = pairs
        .iter()
        .enumerate()
        .map(|(i, (from, _))| from.with_file_name(format!(".bloodshed-{}-{i}", std::process::id())))
        .collect();
    let steps = pairs
        .iter()
        .zip(&aside)
        .map(|((from, _), tmp)| (from.as_path(), tmp.as_path()))
        .chain(pairs.iter().zip(&aside).map(|((_, to), tmp)| (tmp.as_path(), to.as_path())));
    let mut moved: Vec<(&Path, &Path)> = vec![];
    for (from, to) in steps {
        // Every file of ours has moved aside by the time a new name is taken, so whatever still
        // answers to that name is somebody else's, or one we have just named.
        let went = if disk.holds(to) { Err(taken(to)) } else { disk.mv(from, to) };
        if let Err(e) = went {
            for (from, to) in moved.into_iter().rev() {
                // A step back that fails leaves a file where the next would go: better a file with
                // a strange name than one written over.
                if !disk.holds(from) {
                    disk.mv(to, from).ok();
                }
            }
            return Err(e);
        }
        moved.push((from, to));
    }
    Ok(())
}
fn taken(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::AlreadyExists,
        format!("“{}” is already taken.", path.file_name().unwrap_or_default().to_string_lossy()),
    )
}

pub fn picture(path: &Path) -> Option<Picture> {
    let (width, height) = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_dimensions().ok()?;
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
    let source = reader.decode().map_err(|e| fail(&e))?;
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
        let rgb = out.to_rgb8();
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

/// Replaces the hosts file. Tries plainly first, then asks for admin rights with the system's own
/// prompt. The old file is kept in `keep`.
pub fn write_hosts(text: &str, keep: &Path) -> Result<PathBuf, String> {
    let live = hosts_path();
    std::fs::create_dir_all(keep).map_err(|e| e.to_string())?;
    let backup = keep.join("hosts.backup");
    std::fs::copy(&live, &backup).map_err(|e| format!("Could not back up the old file: {e}"))?;
    if std::fs::write(&live, text).is_ok() {
        return Ok(backup);
    }
    let draft = keep.join("hosts.draft");
    std::fs::write(&draft, text).map_err(|e| e.to_string())?;
    let done = elevated_copy(&draft, &live);
    std::fs::remove_file(&draft).ok();
    done.map(|()| backup)
}

fn elevated_copy(from: &Path, to: &Path) -> Result<(), String> {
    use std::process::Command;
    let (from, to) = (from.display().to_string(), to.display().to_string());
    let mut command = if cfg!(target_os = "macos") {
        let quote = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
        let script = format!(
            r#"do shell script "/bin/cp " & quoted form of "{}" & " " & quoted form of "{}" with administrator privileges"#,
            quote(&from),
            quote(&to)
        );
        let mut c = Command::new("/usr/bin/osascript");
        c.args(["-e", &script]);
        c
    } else if cfg!(windows) {
        let quote = |s: &str| s.replace('\'', "''");
        let inner = format!(
            "Copy-Item -LiteralPath ''{}'' -Destination ''{}'' -Force",
            quote(&quote(&from)),
            quote(&quote(&to))
        );
        let script = format!(
            "$p = Start-Process powershell -Verb RunAs -Wait -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile','-Command','{inner}'; exit $p.ExitCode"
        );
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-Command", &script]);
        c
    } else {
        let mut c = Command::new("pkexec");
        c.args(["/usr/bin/install", "-m", "644", &from, &to]);
        c
    };
    match bloodshed_platform::clean(&mut command).output() {
        Ok(out) if out.status.success() => Ok(()),
        // 126 and 127 from pkexec: the prompt was dismissed, or the user may not.
        Ok(out) if cfg!(target_os = "linux") && matches!(out.status.code(), Some(126 | 127)) => Err("Admin rights were not given, so nothing changed.".into()),
        Ok(out) => {
            let said = String::from_utf8_lossy(&out.stderr);
            Err(if said.contains("-128") || said.trim().is_empty() { "Admin rights were not given, so nothing changed.".into() } else { said.trim().to_owned() })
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

    /// Files by name with what is in them. `folds`: the disk takes `a` and `A` for one name.
    /// `fails` counts down to a move that goes wrong.
    #[derive(Clone)]
    struct Made {
        files: Vec<(String, u32)>,
        folds: bool,
        fails: Option<usize>,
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
                        let mut disk = Made { files: files.clone(), folds, fails };
                        let result = rename_on(&mut disk, &pairs);
                        let ok = result.is_ok();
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
}
