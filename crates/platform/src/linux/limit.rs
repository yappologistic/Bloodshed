//! A limit on every wait, so that a program that hangs costs us a moment and never a thread.

use rustix::net::{self, AddressFamily, Shutdown, SocketAddrUnix, SocketFlags, SocketType, sockopt};
use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, kill_process_group, waitid};
use std::io::{Read, Result};
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::task::{Poll, Waker};
use std::time::Duration;

/// Long enough for a picture of every screen over a slow line.
pub const LIMIT: Duration = Duration::from_secs(10);

/// Acts once `limit` has passed, unless it is dropped before. Once dropped it does nothing more.
pub struct Alarm(Arc<(Mutex<bool>, Condvar)>);
impl Alarm {
    fn new(limit: Duration, act: impl FnOnce() + Send + 'static) -> Self {
        let shared: Arc<(Mutex<bool>, Condvar)> = Arc::default();
        let (off, called) = (shared.clone(), Self(shared));
        std::thread::spawn(move || {
            let guard = off.0.lock().unwrap_or_else(PoisonError::into_inner);
            let waited = off.1.wait_timeout_while(guard, limit, |off| !*off);
            // Holding the lock while acting keeps `drop` waiting until it is done.
            let (off, _) = waited.unwrap_or_else(PoisonError::into_inner);
            if !*off {
                act();
            }
        });
        called
    }
}
impl Drop for Alarm {
    fn drop(&mut self) {
        *self.0.0.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.0.1.notify_one();
    }
}

/// Hangs up after [`LIMIT`], which ends whatever read or write is waiting.
pub fn hang_up(socket: &impl AsFd) -> Result<Alarm> {
    let socket = socket.as_fd().try_clone_to_owned()?;
    Ok(Alarm::new(LIMIT, move || _ = net::shutdown(socket, Shutdown::Both)))
}

/// A conversation with a server on this machine. It is over once the alarm goes off.
pub fn reach(path: &Path) -> Result<(UnixStream, Alarm)> {
    let socket = net::socket_with(AddressFamily::UNIX, SocketType::STREAM, SocketFlags::CLOEXEC, None)?;
    // The queue of a server that hangs fills up, and then connecting waits as well.
    sockopt::set_socket_timeout(&socket, sockopt::Timeout::Send, Some(LIMIT))?;
    net::connect(&socket, &SocketAddrUnix::new(path)?)?;
    let alarm = hang_up(&socket)?;
    Ok((socket.into(), alarm))
}

/// Runs a helper and everything it starts to its end, or ends them after [`LIMIT`].
pub fn output(command: &mut Command) -> Result<Output> {
    let mut child =
        command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).process_group(0).spawn()?;
    let pid = Pid::from_child(&child);
    let alarm = Alarm::new(LIMIT, move || _ = kill_process_group(pid, Signal::KILL));
    let (mut stdout, mut stderr) = (vec![], vec![]);
    child.stdout.take().map(|mut pipe| pipe.read_to_end(&mut stdout)).transpose()?;
    child.stderr.take().map(|mut pipe| pipe.read_to_end(&mut stderr)).transpose()?;
    // The number stays taken until the child is reaped, so the alarm cannot hit anyone else.
    waitid(WaitId::Pid(pid), WaitIdOptions::EXITED | WaitIdOptions::NOWAIT)?;
    drop(alarm);
    Ok(Output { status: child.wait()?, stdout, stderr })
}

/// What `work` gives, or `None` if it takes longer than `limit`.
pub async fn within<T>(limit: Duration, work: impl Future<Output = T>) -> Option<T> {
    let bell: Arc<Mutex<(bool, Option<Waker>)>> = Arc::default();
    let ring = bell.clone();
    let _alarm = Alarm::new(limit, move || {
        let mut bell = ring.lock().unwrap_or_else(PoisonError::into_inner);
        bell.0 = true;
        if let Some(waker) = bell.1.take() {
            waker.wake();
        }
    });
    let mut work = std::pin::pin!(work);
    std::future::poll_fn(|cx| {
        if let Poll::Ready(done) = work.as_mut().poll(cx) {
            return Poll::Ready(Some(done));
        }
        let mut bell = bell.lock().unwrap_or_else(PoisonError::into_inner);
        if bell.0 {
            return Poll::Ready(None);
        }
        bell.1 = Some(cx.waker().clone());
        Poll::Pending
    })
    .await
}
