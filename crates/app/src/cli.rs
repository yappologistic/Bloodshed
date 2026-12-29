//! `bloodshed`, `bloodshed --background` and `bloodshed ctl ...`.
//!
//! The running copy hears `ctl` over the single-instance channel, which only goes one way. To get
//! an answer back, `ctl` runs itself once more with a token on the end, and the running copy
//! leaves its answer in the cache folder under that token.

use crate::host;
use crate::state::State;
use rune::Tx;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    Show,
    Background,
    Hide,
    Toggle,
    Query(String),
    Run(String),
    Quit,
}

pub const HELP: &str = "\
Bloodshed, a launcher and desktop toolkit.

  bloodshed                    Start, or show the window if it is running
  bloodshed --background       Start without showing the window
  bloodshed --version          Print the version
  bloodshed ctl show           Show the window
  bloodshed ctl hide           Hide it
  bloodshed ctl toggle         Show or hide it; bind this to a key in your desktop's settings
  bloodshed ctl query <text>   Show it with this text typed in, and print what it found
  bloodshed ctl run <command>  Run a command, such as clipboard or settings
  bloodshed ctl quit           Quit
";
const REPLY: &str = "--reply=";
/// Rune sets this for what a copy that quits starts in its place.
const HANDED: &str = "RUNE_INSTANCE_HANDED";

/// A copy that quits hands on the orders it got in its last seconds, in case nobody carried them
/// out. For a `ctl` that is wrong: a second `ctl quit` would end the next copy.
pub fn handed_on() -> bool {
    std::env::var_os(HANDED).is_some()
}
/// Whether this copy takes the place of one that is still closing. Its number also reaches whatever
/// is started from here, long after it is gone.
#[cfg(unix)]
pub fn replaces() -> bool {
    let from = std::env::var(HANDED).ok().and_then(|pid| pid.parse::<i32>().ok()).filter(|pid| *pid > 0);
    // SAFETY: signal 0 only asks whether there is such a process.
    from.is_some_and(|pid| unsafe { libc::kill(pid, 0) } == 0)
}

/// What the arguments after the program's name ask for. `Err` is the text to print and the exit code.
pub fn read(args: &[String]) -> Result<Order, (String, i32)> {
    let args: Vec<&str> = args.iter().map(String::as_str).filter(|a| !a.starts_with(REPLY)).collect();
    let wrong = |what: &str| Err((format!("{what}\n\n{HELP}"), 2));
    Ok(match args.as_slice() {
        [] => Order::Show,
        ["--background"] => Order::Background,
        ["--version" | "-V"] => return Err((format!("bloodshed {}\n", env!("CARGO_PKG_VERSION")), 0)),
        ["--help" | "-h" | "help"] => return Err((HELP.into(), 0)),
        ["ctl", "show"] => Order::Show,
        ["ctl", "hide"] => Order::Hide,
        ["ctl", "toggle"] => Order::Toggle,
        ["ctl", "quit"] => Order::Quit,
        // How `ctl quit` asks whether anyone is still there.
        ["ctl", "wait"] => Order::Background,
        ["ctl", "query", rest @ ..] => Order::Query(rest.join(" ")),
        ["ctl", "run", name] => Order::Run((*name).to_owned()),
        ["ctl", "run"] => return wrong("`ctl run` needs the name of a command."),
        ["ctl"] => return wrong("`ctl` needs something to do."),
        ["ctl", what, ..] => return wrong(&format!("`ctl {what}` is not something Bloodshed can do.")),
        [what, ..] => return wrong(&format!("`{what}` is not an option.")),
    })
}

/// The token of a `ctl` that waits for an answer. Letters and digits only: it becomes a file name.
pub fn token(args: &[String]) -> Option<String> {
    args.iter()
        .find_map(|a| a.strip_prefix(REPLY))
        .filter(|t| (8..=40).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_alphanumeric()))
        .map(str::to_owned)
}
fn mailbox(cache: &Path, token: &str) -> PathBuf {
    cache.join("replies").join(token)
}

/// Leaves the answer to a `ctl` where it is looking: an exit code, then what to print.
pub fn reply(s: &State, token: String, code: i32, words: String) {
    let path = mailbox(&s.cache, &token);
    // Not behind the work already waiting for the system thread: somebody is looking at a terminal.
    s.desk.long(move |_, _| post(&path, &format!("{code}\n{words}")));
}
/// The answer appears whole or not at all: `ctl` may look at any moment.
fn post(path: &Path, answer: &str) {
    let draft = path.with_extension("part");
    let Some(folder) = path.parent() else { return };
    std::fs::create_dir_all(folder)
        .and_then(|()| std::fs::write(&draft, answer))
        .and_then(|()| std::fs::rename(&draft, path))
        .ok();
}

/// Whoever holds this is the only one finding out which copy is running, until it is that copy or
/// ends; the system lets go of it then, however it ends. Two starts at once would otherwise meet
/// before either can answer. Where nothing can be locked, or somebody holds it for longer than a
/// silent copy is waited for, starting matters more.
pub fn turn(cache: &Path) -> Option<std::fs::File> {
    std::fs::create_dir_all(cache).ok()?;
    let turn = std::fs::File::create(cache.join("start.lock")).ok()?;
    // On Windows every `ctl` takes it too, so nobody holds it for long.
    let until = Instant::now() + if cfg!(unix) { PATIENCE + Duration::from_secs(2) } else { Duration::from_secs(1) };
    while let Err(std::fs::TryLockError::WouldBlock) = turn.try_lock() {
        if Instant::now() > until {
            return None;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    Some(turn)
}

/// What became of the arguments of this process.
#[cfg(unix)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Offer {
    /// The running copy has them.
    Taken,
    /// No copy is running.
    Nobody,
    /// One is, and does not answer. It will not act on them later either.
    Silent,
}

/// Hands the arguments to the running copy. Rune does that too, but gives it 50 ms to answer, then
/// takes it for dead and its socket away. On a busy computer that would cut a healthy copy off from
/// every `ctl` and every start for good. So this sends Rune's own message, waits longer, and never
/// touches the socket.
#[cfg(unix)]
pub fn offer(id: &str, patience: Duration) -> Offer {
    use rune_shell::open_url::instance::{handoff, linux::socket_path};
    use std::io::{ErrorKind, Read, Write};
    let Some(at) = socket_path(id) else { return Offer::Nobody };
    let until = Instant::now() + patience;
    loop {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Offer::Silent;
        }
        match std::os::unix::net::UnixStream::connect(&at) {
            Ok(mut copy) => {
                let mut answer = [0];
                let heard = copy.set_write_timeout(Some(left)).is_ok()
                    && copy.set_read_timeout(Some(left)).is_ok()
                    && copy.write_all(&handoff::message()).is_ok()
                    && copy.read_exact(&mut answer).is_ok();
                if heard && answer == [handoff::ACCEPTED] {
                    return Offer::Taken;
                }
            }
            Err(e) => match e.kind() {
                ErrorKind::NotFound | ErrorKind::ConnectionRefused => return Offer::Nobody,
                ErrorKind::WouldBlock | ErrorKind::Interrupted => {}
                _ => return Offer::Silent,
            },
        }
        // It is closing, or ended just now: soon nobody is there.
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Hands over a `ctl` and gives its exit code. It never takes the place of the running copy.
#[cfg(unix)]
pub fn hand_over(id: &str, _: &Path) -> i32 {
    match offer(id, PATIENCE) {
        Offer::Taken => return 0,
        Offer::Silent => eprintln!("Bloodshed is running but does not answer."),
        Offer::Nobody => match unreachable(id, false) {
            Some(why) => eprintln!("Nobody can tell whether Bloodshed is running: {why}"),
            None => eprintln!("{NOT_RUNNING}"),
        },
    }
    1
}
/// On Windows Rune itself gives a slow copy more time and removes nothing.
#[cfg(not(unix))]
pub fn hand_over(id: &str, cache: &Path) -> i32 {
    // This is the running copy for a moment, and a start that met it then would be lost.
    let _turn = turn(cache);
    if !rune::single_instance(id) {
        return 0;
    }
    eprintln!("{NOT_RUNNING}");
    rune::release_instance();
    1
}
const NOT_RUNNING: &str = "Bloodshed is not running. Start it with `bloodshed` or `bloodshed --background`.";
/// How long a running copy may be too busy to answer.
pub const PATIENCE: Duration = Duration::from_secs(10);

/// Why no copy can be reached here, if so. One that has `claimed` the socket where all copies meet
/// finds it there; a `ctl` can only see whether it could be. Windows meets elsewhere.
pub fn unreachable(id: &str, claimed: bool) -> Option<String> {
    #[cfg(unix)]
    {
        let (temp, most) = if cfg!(target_os = "macos") { ("/tmp".into(), 103) } else { (std::env::temp_dir(), 107) };
        let own = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|d| d.is_absolute() && d.is_dir());
        // SAFETY: it only gives a number.
        let folder = own.unwrap_or_else(|| temp.join(format!("rune-{}", unsafe { libc::getuid() })));
        let could = |at: &Path| {
            let lock = at.with_extension("lock");
            std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(lock).is_ok()
        };
        let there = rune_shell::open_url::instance::linux::socket_path(id)
            .is_some_and(|at| at.exists() || (!claimed && could(&at)));
        (!there).then(|| {
            let socket = folder.join(format!("rune-instance-{id}.sock"));
            let socket = socket.display();
            format!("there is no socket at {socket}. The folder has to be yours alone, and the path at most {most} bytes long.")
        })
    }
    #[cfg(not(unix))]
    {
        _ = (id, claimed);
        None
    }
}

/// The `ctl` side: hands the arguments to the running copy, prints its answer, gives the exit code.
pub fn control(args: &[String], cache: &Path) -> i32 {
    let token = format!("{:x}{:x}", std::process::id(), crate::clock::unix_ms());
    let path = mailbox(cache, &token);
    let sent = std::env::current_exe().and_then(|me| {
        std::process::Command::new(me).args(args).arg(format!("{REPLY}{token}")).env_remove(HANDED).status()
    });
    match sent {
        Ok(done) if done.success() => {}
        Ok(done) => return done.code().unwrap_or(1),
        Err(e) => {
            eprintln!("bloodshed: {e}");
            return 1;
        }
    }
    // The first picture may take a computer without a graphics card seconds.
    let until = Instant::now() + Duration::from_secs(10);
    while Instant::now() < until {
        if let Ok(answer) = std::fs::read_to_string(&path) {
            std::fs::remove_file(&path).ok();
            let (code, words) = answer.split_once('\n').unwrap_or((&answer, ""));
            let code = code.parse().unwrap_or(1);
            if code == 0 && args.last().is_some_and(|a| a == "quit") {
                return gone(until);
            }
            if !words.is_empty() {
                if code == 0 {
                    println!("{words}");
                } else {
                    eprintln!("{words}");
                }
            }
            return code;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    eprintln!("bloodshed: the running copy did not answer within ten seconds.");
    1
}

/// Waits for the running copy to be gone, so that whoever asked can replace or restart it.
fn gone(until: Instant) -> i32 {
    let asks_in_vain = || {
        let me = std::env::current_exe()?;
        let quiet = std::process::Stdio::null;
        // Nothing but a question: by now it may reach the next copy.
        std::process::Command::new(me)
            .args(["ctl", "wait", &format!("{REPLY}waiting0")])
            .env_remove(HANDED)
            .stdout(quiet())
            .stderr(quiet())
            .status()
    };
    while Instant::now() < until {
        if asks_in_vain().is_ok_and(|s| !s.success()) {
            return 0;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    eprintln!("bloodshed: it is still closing.");
    1
}

pub fn obey(s: &mut State, order: Order, activation: Option<String>, token: Option<String>, tx: &mut Tx) {
    let mut answer = (0, String::new());
    let showing = matches!(order, Order::Show | Order::Toggle);
    match order {
        Order::Background => {}
        Order::Show => s.show(activation, tx),
        Order::Hide => s.close(tx),
        Order::Toggle => {
            if s.visible {
                s.close(tx);
            } else {
                s.show(activation, tx);
            }
        }
        Order::Query(text) => {
            s.show(activation, tx);
            s.search(&text, tx);
            // Answered when the rows are there.
            if let Some(token) = token {
                s.reply = s.list().map(|l| (l.asked, token));
            }
            return host::settle(s);
        }
        Order::Run(key) => {
            if !crate::effects::run_command(s, &key, tx) {
                answer = (1, format!("There is no command called “{key}”."));
            }
        }
        Order::Quit => crate::views::notes::quit(s, tx.clock()),
    }
    if let Some(token) = token {
        if s.host.quitting() {
            // Quitting does not wait for the other threads, so its answer is written right here.
            post(&mailbox(&s.cache, &token), "0\n");
        } else if showing && s.visible && !cfg!(target_os = "macos") {
            // Answered when it is on the screen. A Mac never says so while its display sleeps or
            // something covers the window, so there it is answered at once.
            tx.after_presented(move |s: &mut State, there, _| {
                let (code, words) = if there.is_presented() { (0, "") } else { (1, "The window did not come up.") };
                reply(s, token, code, words.into());
            });
        } else {
            reply(s, token, answer.0, answer.1);
        }
    }
    host::settle(s);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn arguments_become_orders() {
        let read = |line: &str| super::read(&split(line));
        assert_eq!(read(""), Ok(Order::Show));
        assert_eq!(read("--background"), Ok(Order::Background));
        assert_eq!(read("ctl query red panda --reply=abcdef0123"), Ok(Order::Query("red panda".into())));
        assert_eq!(read("ctl run clipboard"), Ok(Order::Run("clipboard".into())));
        assert_eq!(read("--version").unwrap_err().1, 0);
        for bad in ["ctl", "ctl run", "ctl dance", "--fast"] {
            assert_eq!(read(bad).unwrap_err().1, 2, "{bad}");
        }
    }

    #[test]
    fn an_answer_is_never_seen_half_written() {
        let dir = std::env::temp_dir().join(format!("bloodshed-post-{}", std::process::id()));
        let words = format!("0\n{}", "x".repeat(1 << 16));
        for i in 0..300 {
            let path = mailbox(&dir, &format!("token{i}"));
            std::thread::scope(|scope| {
                scope.spawn(|| post(&path, &words));
                let answer = loop {
                    if let Ok(answer) = std::fs::read_to_string(&path) {
                        break answer;
                    }
                };
                assert_eq!(answer.len(), words.len());
            });
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_token_cannot_name_a_file_elsewhere() {
        assert_eq!(token(&split("ctl hide --reply=1a2b3c4d5e")).as_deref(), Some("1a2b3c4d5e"));
        for bad in ["--reply=../../../etc/x", "--reply=", "--reply=short", "--reply=a/b/c/d/e/f"] {
            assert_eq!(token(&split(bad)), None, "{bad}");
        }
    }
}
