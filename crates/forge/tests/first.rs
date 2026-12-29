//! The first launch: nothing was ever forged on this machine, and the window opens now.

use bloodshed_forge::{Frame, Look, picture};
use std::time::Instant;

#[test]
fn the_first_window_opens_with_its_frame() {
    let mut frames = Vec::new();
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let (frame, before, since) = (Frame::new(), picture::held(), Instant::now());
        frame.prepare(Look::default(), (800.0, 520.0), scale);
        println!("hung at {scale} after {:?}", since.elapsed());
        assert!(!frame.ready(), "it forged a whole set that fast?");
        assert!(picture::held() - before > 300_000, "the panel is bare at {scale}");
        frames.push(frame);
    }
}
