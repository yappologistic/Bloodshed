//! What a hidden window may keep. Alone in its process, so that it can measure it.
#![cfg(all(target_os = "linux", target_env = "gnu"))]

use bloodshed_forge::{Frame, Heart, Look, Skin, picture, wear};
use std::time::{Duration, Instant};

const PANEL: (f32, f32) = (780.0, 520.0);
/// For the many changes: quick to forge, and one set left behind each time still adds up to more
/// than the limit.
const SMALL: (f32, f32) = (400.0, 260.0);

fn anonymous_kb() -> i64 {
    let all = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    let line = all.lines().find(|l| l.starts_with("Anonymous:")).unwrap();
    line.split_whitespace().nth(1).unwrap().parse().unwrap()
}

/// Prepares and waits. Milliseconds taken, and the most memory used meanwhile.
fn prepare(frame: &Frame, panel: (f32, f32), scale: f32) -> (f64, i64) {
    let (since, start, mut peak) = (Instant::now(), anonymous_kb(), 0);
    frame.prepare(Look::default(), panel, scale);
    while !frame.ready() {
        assert!(since.elapsed() < Duration::from_secs(60), "never finished");
        peak = peak.max(anonymous_kb() - start);
        std::thread::sleep(Duration::from_millis(1));
    }
    (since.elapsed().as_secs_f64() * 1000.0, peak)
}

#[test]
fn a_window_costs_little_to_forge_to_keep_and_to_bring_back() {
    picture::lean_heap();
    let dir = std::env::temp_dir().join(format!("forge-memory-{}", std::process::id()));
    bloodshed_forge::keep_in(&dir);
    let before = anonymous_kb();
    let (frame, _heart) = (Frame::new(), Heart::new());
    for scale in [1.0, 2.0] {
        let (ms, peak) = prepare(&frame, PANEL, scale);
        println!("forged at {scale} in {ms:.0} ms, peak {peak} KB");
        assert!(peak < 40_000, "{peak} KB while forging");
    }
    picture::rest();
    std::thread::sleep(Duration::from_millis(300));
    let kept = anonymous_kb() - before;
    println!("kept {kept} KB, packed {} KB", picture::held() / 1024);
    assert!(kept < 10_000, "{kept} KB kept while hidden");
    let since = Instant::now();
    picture::wake();
    println!("awake after {:?}", since.elapsed());
    assert!(since.elapsed() < Duration::from_millis(250));
    for scale in [1.0, 2.0] {
        let best = (0..5).map(|_| prepare(&Frame::new(), PANEL, scale).0).fold(f64::MAX, f64::min);
        println!("from disk at {scale} in {best:.1} ms");
        assert!(best < 250.0);
    }
    any_sequence_ends_where_its_last_step_alone_does();
    std::fs::remove_dir_all(dir).unwrap();
}

/// Skins, scales, hiding and showing in any order leave nothing behind. Part of the test above,
/// since both measure the whole process.
fn any_sequence_ends_where_its_last_step_alone_does() {
    let frame = Frame::new();
    let settled = |skin, scale| {
        wear(skin);
        prepare(&frame, SMALL, scale);
        picture::rest();
        std::thread::sleep(Duration::from_millis(60));
        (anonymous_kb(), picture::held() as i64 / 1024)
    };
    // Every set once, so that each is on disk and what is only made once is made.
    let sets: Vec<_> = Skin::ALL.into_iter().flat_map(|skin| [(skin, 1.0), (skin, 2.0)]).collect();
    let alone: Vec<_> = sets.iter().map(|&(skin, scale)| settled(skin, scale)).collect();
    let mut dice = 0x9e37_79b9_u32;
    for round in 0..12 {
        for _ in 0..8 {
            dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let (skin, scale) = sets[(dice >> 16) as usize % sets.len()];
            wear(skin);
            frame.prepare(Look::default(), SMALL, scale);
            // Often before the last one is finished.
            std::thread::sleep(Duration::from_millis(u64::from(dice >> 28) * 3));
            if dice >> 8 & 1 == 0 { picture::rest() } else { picture::wake() }
        }
        let i = round % sets.len();
        let (all, packed) = settled(sets[i].0, sets[i].1);
        println!("{:?}: {} KB more, {} KB more packed", sets[i], all - alone[i].0, packed - alone[i].1);
        assert_eq!(packed, alone[i].1, "pictures of another set are kept");
        assert!(all - alone[i].0 < 10_000, "{:?} left {} KB behind", sets[i], all - alone[i].0);
    }
    wear(Skin::Garnet);
}
