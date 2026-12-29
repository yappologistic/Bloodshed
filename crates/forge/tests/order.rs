//! Whatever is asked for last is what hangs in the end, however the work before it overlaps.

use bloodshed_forge::{Frame, Look, Skin, picture, wear};
use std::time::{Duration, Instant};

#[test]
fn the_last_order_wins() {
    let dir = std::env::temp_dir().join(format!("forge-order-{}", std::process::id()));
    bloodshed_forge::keep_in(&dir);
    let frame = Frame::new();
    let order = |i: usize| {
        wear(Skin::ALL[i]);
        frame.prepare(Look::default(), (300.0, 200.0), 1.0 + i as f32 * 0.25);
    };
    let settle = |what: &str| {
        let since = Instant::now();
        while !frame.ready() {
            assert!(since.elapsed() < Duration::from_secs(20), "{what} never came");
            std::thread::sleep(Duration::from_micros(200));
        }
        // A late one would come now.
        std::thread::sleep(Duration::from_millis(3));
        picture::held()
    };
    // Once each, so that all of them come from disk in a few milliseconds from here on.
    let alone: Vec<usize> = (0..6).map(|i| (order(i), settle("the first")).1).collect();
    let mut dice = 7_u32;
    let mut roll = |n: u32| {
        dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (dice >> 12) % n
    };
    for round in 0..150 {
        let mut last = 0;
        for _ in 0..2 + roll(4) {
            last = roll(6) as usize;
            order(last);
            std::thread::sleep(Duration::from_micros(u64::from(roll(9_000))));
        }
        assert_eq!(settle("the last"), alone[last], "another set hangs in round {round}");
    }
    // Looking at a skin puts the two beside it on disk, and nothing more in memory.
    let files = || std::fs::read_dir(&dir).unwrap().count();
    order(1);
    settle("the worn one");
    let held = picture::held();
    std::fs::remove_dir_all(&dir).unwrap();
    frame.browse();
    let since = Instant::now();
    while !dir.exists() || files() < 2 {
        assert!(since.elapsed() < Duration::from_secs(20), "the neighbours never came");
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!((files(), picture::held()), (2, held));
    std::fs::remove_dir_all(dir).unwrap();
}
