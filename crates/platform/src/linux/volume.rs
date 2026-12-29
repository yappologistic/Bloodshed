//! Volume, through whichever audio server is running. Its own command is the stable interface.

use super::env::{Env, command};
use super::limit::output;
use crate::{Failure, Result, System};

const STEP: u32 = 5;

/// Commands to try in order. PipeWire answers to the first two, PulseAudio to the second, bare
/// ALSA to the last.
fn commands(what: System) -> [(&'static str, Vec<String>); 3] {
    let words = |s: String| s.split(' ').map(String::from).collect::<Vec<_>>();
    match what {
        System::Mute => [
            ("wpctl", words("set-mute @DEFAULT_AUDIO_SINK@ toggle".into())),
            ("pactl", words("set-sink-mute @DEFAULT_SINK@ toggle".into())),
            ("amixer", words("-q set Master toggle".into())),
        ],
        _ => {
            let sign = if what == System::VolumeUp { '+' } else { '-' };
            [
                ("wpctl", words(format!("set-volume -l 1.0 @DEFAULT_AUDIO_SINK@ {STEP}%{sign}"))),
                ("pactl", words(format!("set-sink-volume @DEFAULT_SINK@ {sign}{STEP}%"))),
                ("amixer", words(format!("-q set Master {STEP}%{sign}"))),
            ]
        }
    }
}

pub fn change(env: &Env, what: System) -> Result<()> {
    let mut said = None;
    for (program, args) in commands(what) {
        let Some(path) = env.find(program) else { continue };
        // `pactl` happily goes past full volume; stop there like the others.
        if program == "pactl" && what == System::VolumeUp && pactl_level(env).is_some_and(|now| now + STEP > 100) {
            if run(&path, &["set-sink-volume", "@DEFAULT_SINK@", "100%"]).is_ok() {
                unmute(program, &path);
                return Ok(());
            }
            continue;
        }
        match run(&path, &args) {
            Ok(_) => {
                if what == System::VolumeUp {
                    unmute(program, &path);
                }
                return Ok(());
            }
            Err(e) => said = said.or(Some(e)),
        }
    }
    Err(match said {
        Some(e) => Failure::Failed(format!("The sound system did not answer: {e}")),
        None => Failure::Unsupported(
            "Changing the volume needs PipeWire's wpctl, PulseAudio's pactl or ALSA's amixer.".into(),
        ),
    })
}

/// Turning it up while muted means the user wants to hear something.
fn unmute(program: &str, path: &std::path::Path) {
    let words: &[&str] = match program {
        "wpctl" => &["set-mute", "@DEFAULT_AUDIO_SINK@", "0"],
        "pactl" => &["set-sink-mute", "@DEFAULT_SINK@", "0"],
        _ => &["-q", "set", "Master", "unmute"],
    };
    // Some outputs cannot be muted at all, and the volume has changed.
    _ = run(path, words);
}

fn run<S: AsRef<std::ffi::OsStr>>(program: &std::path::Path, args: &[S]) -> std::result::Result<String, String> {
    let out = output(command(program).args(args).env("LC_ALL", "C")).map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let text = String::from_utf8_lossy(&out.stderr);
    Err(text.lines().next().unwrap_or("no reason given").to_owned())
}

fn pactl_level(env: &Env) -> Option<u32> {
    let text = run(&env.find("pactl")?, &["get-sink-volume", "@DEFAULT_SINK@"]).ok()?;
    text.split_ascii_whitespace().filter_map(|w| w.strip_suffix('%')?.parse().ok()).max()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(programs: &[(&str, &str)]) -> (tempfile::TempDir, Env) {
        let dir = tempfile::tempdir().unwrap();
        for (name, body) in programs {
            let text = format!("#!/bin/sh\necho \"$0 $*\" >> {}/log\n{body}\n", dir.path().display());
            crate::linux::program(&dir.path().join(name), &text);
        }
        let env = Env::from(|name| (name == "PATH").then(|| dir.path().into()));
        (dir, env)
    }
    fn log(dir: &tempfile::TempDir) -> String {
        std::fs::read_to_string(dir.path().join("log"))
            .unwrap_or_default()
            .replace(&format!("{}/", dir.path().display()), "")
    }

    #[test]
    fn the_next_server_is_tried_when_one_is_silent() {
        let (dir, e) = env(&[("wpctl", "echo 'Could not connect' >&2; exit 1"), ("pactl", "echo 'Volume: 40% / 40%'")]);
        change(&e, System::VolumeUp).unwrap();
        assert_eq!(
            log(&dir),
            "wpctl set-volume -l 1.0 @DEFAULT_AUDIO_SINK@ 5%+\npactl get-sink-volume @DEFAULT_SINK@\npactl set-sink-volume @DEFAULT_SINK@ +5%\npactl set-sink-mute @DEFAULT_SINK@ 0\n"
        );
    }

    #[test]
    fn volume_stops_at_full() {
        let (dir, e) = env(&[("pactl", "echo 'Volume: 98% / 97%'")]);
        change(&e, System::VolumeUp).unwrap();
        assert!(log(&dir).contains("pactl set-sink-volume @DEFAULT_SINK@ 100%\n"));
    }

    #[test]
    fn silence_has_a_reason() {
        assert!(matches!(change(&env(&[]).1, System::Mute), Err(Failure::Unsupported(_))));
        let (_dir, e) = env(&[("wpctl", "echo 'Host is down' >&2; exit 1")]);
        assert_eq!(
            change(&e, System::Mute),
            Err(Failure::Failed("The sound system did not answer: Host is down".into()))
        );
    }
}
