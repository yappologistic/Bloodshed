//! The connection to the window server, which macOS wants opened on the main thread. A program that
//! asks it for anything earlier or elsewhere is ended on the spot.

use crate::{Failure, Result};
use objc2::MainThreadMarker;
use objc2_core_graphics::CGMainDisplayID;
use std::sync::{OnceLock, mpsc};
use std::time::Duration;

/// Shows that the connection is open. Whatever talks to the window server takes one, and only the
/// main thread makes them.
#[derive(Clone, Copy)]
pub struct Server(());

impl Server {
    /// From another thread this waits for the main one to handle events. By then AppKit has signed
    /// the program in; a connection made before that can cost it its place in the Dock.
    pub fn reach() -> Result<Self> {
        static OPEN: OnceLock<Server> = OnceLock::new();
        if let Some(server) = OPEN.get() {
            return Ok(*server);
        }
        on_main(Duration::from_secs(5), |main| *OPEN.get_or_init(|| Self::open(main)))
            .ok_or_else(|| Failure::Failed("The desktop is not ready yet.".into()))
    }

    fn open(_: MainThreadMarker) -> Self {
        CGMainDisplayID();
        Self(())
    }

    /// The test runner keeps the main thread to itself and handles no events there.
    #[cfg(test)]
    pub fn for_a_test() -> Self {
        CGMainDisplayID();
        Self(())
    }
}

/// Does `work` on the main thread and waits for it, but never longer than `limit`.
pub fn on_main<T: Send + 'static>(
    limit: Duration,
    work: impl FnOnce(MainThreadMarker) -> T + Send + 'static,
) -> Option<T> {
    if let Some(main) = MainThreadMarker::new() {
        return Some(work(main));
    }
    let (tell, told) = mpsc::channel();
    dispatch2::DispatchQueue::main()
        .exec_async(move || _ = tell.send(work(MainThreadMarker::new().expect("the main queue"))));
    told.recv_timeout(limit).ok()
}
