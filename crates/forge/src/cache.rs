//! Forged sets kept on disk. Metal depends on nothing but the smithy's own source, the skin,
//! the size and the scale, so each is forged once in the life of a version.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::picture::Packed;

static DIR: OnceLock<PathBuf> = OnceLock::new();

/// Keeps forged metal in `dir`, a folder of its own that may be emptied at any time. Without
/// this call nothing is written. Call it before the first [`crate::Frame::prepare`].
pub fn keep_in(dir: impl Into<PathBuf>) {
    let _ = DIR.set(dir.into());
}

const fn fnv(mut h: u64, bytes: &[u8]) -> u64 {
    let mut i = 0;
    while i < bytes.len() {
        h = (h ^ bytes[i] as u64).wrapping_mul(0x0100_0000_01b3);
        i += 1;
    }
    h
}

/// Changes with every source that metal comes from, so that no old picture outlives a change.
#[allow(long_running_const_eval)]
const SOURCES: u64 = {
    macro_rules! hash {
        ($($file:literal)+) => {{
            let h = 0xcbf2_9ce4_8422_2325;
            $(let h = fnv(h, include_bytes!($file));)+
            h
        }};
    }
    hash!("cache.rs" "crest.rs" "frame.rs" "picture.rs" "skins.rs" "smithy/crest.rs" "smithy/growth.rs"
        "smithy/jewel.rs" "smithy/light.rs" "smithy/math.rs" "smithy/noise.rs" "smithy/ornament.rs"
        "smithy/relief.rs" "smithy/slab.rs" "smithy/stroke.rs")
};

/// The set called `name`, from disk or else from `make`. `None` if `make` gave up.
pub(crate) fn kept(name: &str, make: impl FnOnce() -> Option<Vec<Packed>>) -> Option<Vec<Packed>> {
    kept_in(DIR.get().map(PathBuf::as_path), name, make)
}

/// Sets on disk; the ones used longest ago go first.
const MOST: usize = 12;

fn kept_in(dir: Option<&Path>, name: &str, make: impl FnOnce() -> Option<Vec<Packed>>) -> Option<Vec<Packed>> {
    let Some(dir) = dir else { return make() };
    let path = path(dir, name);
    if let Some(set) = fs::read(&path).ok().and_then(|b| read(&b)) {
        // For the order in which they go.
        let _ = fs::File::options().append(true).open(&path).and_then(|f| f.set_modified(std::time::SystemTime::now()));
        return Some(set);
    }
    let set = make()?;
    // A cache that cannot be written is only slow.
    let _ = write(dir, &path, &set);
    Some(set)
}

fn version() -> String {
    format!("{SOURCES:016x}-")
}
fn path(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{}{name}.forged", version()))
}

/// Whether anything is kept at all.
pub(crate) fn keeps() -> bool {
    DIR.get().is_some()
}

/// Whether [`kept`] is going to be quick.
pub(crate) fn has(name: &str) -> bool {
    DIR.get().is_some_and(|dir| path(dir, name).exists())
}

/// A set as [`read`] reads it.
pub(crate) fn coded(set: &[Packed]) -> Vec<u8> {
    let mut out = (set.len() as u32).to_le_bytes().to_vec();
    for p in set {
        for n in [p.w, p.h, p.bands.len() as u32].into_iter().chain(p.bands.iter().map(|b| b.len() as u32)) {
            out.extend(n.to_le_bytes());
        }
    }
    for band in set.iter().flat_map(|p| &p.bands) {
        out.extend(band.iter());
    }
    out.extend(fnv(0, &out).to_le_bytes());
    out
}

fn write(dir: &Path, path: &Path, set: &[Packed]) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    // Whole or not at all, also with two programs writing.
    let part = path.with_extension(format!("{}-part", std::process::id()));
    fs::write(&part, coded(set))?;
    fs::rename(&part, path)?;
    let mut old = Vec::new();
    for f in fs::read_dir(dir)?.flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if name.ends_with(".forged") {
            old.push((name.starts_with(&version()), f.metadata()?.modified()?, f.path()));
        }
    }
    old.sort_by(|a, b| b.cmp(a));
    for (i, (current, _, path)) in old.iter().enumerate() {
        if !current || i >= MOST {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

pub(crate) fn read(all: &[u8]) -> Option<Vec<Packed>> {
    let (mut rest, sum) = all.split_last_chunk::<8>()?;
    if fnv(0, rest) != u64::from_le_bytes(*sum) {
        return None;
    }
    let mut next = || {
        let (n, more) = rest.split_first_chunk::<4>()?;
        rest = more;
        Some(u32::from_le_bytes(*n))
    };
    let mut heads = Vec::new();
    for _ in 0..next()? {
        let (w, h, bands) = (next()?, next()?, next()?);
        heads.push((w, h, (0..bands).map(|_| next()).collect::<Option<Vec<u32>>>()?));
    }
    heads
        .into_iter()
        .map(|(w, h, bands)| {
            let band = |n: u32| rest.split_off(..n as usize).map(Box::from);
            Some(Packed { w, h, bands: bands.into_iter().map(band).collect::<Option<_>>()? })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_set_is_made_once_and_anything_broken_is_made_again() {
        let dir = std::env::temp_dir().join(format!("forge-cache-{}", std::process::id()));
        let set = || Some(vec![Packed::new(3, 2, &[7; 24]), Packed::default(), Packed::new(1, 400, &[9; 1600])]);
        let same = |s: Option<Vec<Packed>>| {
            let open = |s: Vec<Packed>| s.iter().map(|p| (p.w, p.h, p.open())).collect::<Vec<_>>();
            assert!(open(s.unwrap()) == open(set().unwrap()));
        };
        let never = || -> Option<Vec<Packed>> { panic!("made twice") };
        assert!(kept_in(Some(&dir), "a", || None).is_none());
        same(kept_in(Some(&dir), "a", set));
        same(kept_in(Some(&dir), "a", never));
        let file = fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
        let good = fs::read(&file).unwrap();
        // Cut short anywhere, or with any byte changed, it is not believed.
        for i in 0..good.len() {
            assert!(read(&good[..i]).is_none(), "cut at {i}");
            let mut bad = good.clone();
            bad[i] ^= 0x10;
            assert!(read(&bad).is_none(), "changed at {i}");
        }
        fs::write(&file, &good[..good.len() / 2]).unwrap();
        same(kept_in(Some(&dir), "a", set));
        same(kept_in(Some(&dir), "a", never));
        // Another version's go at once, and no more than so many stay.
        fs::write(dir.join("0000-a.forged"), b"old").unwrap();
        for i in 0..MOST + 3 {
            same(kept_in(Some(&dir), &format!("b{i}"), set));
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), MOST);
        assert!(!dir.join("0000-a.forged").exists());
        same(kept_in(Some(&dir), &format!("b{}", MOST + 2), never));
        fs::remove_dir_all(&dir).unwrap();
        // Nowhere to write: it still works.
        same(kept_in(Some(Path::new("/dev/null/x")), "a", set));
    }
}
