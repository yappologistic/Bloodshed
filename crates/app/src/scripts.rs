//! Script commands: a script in the scripts folder whose first lines describe it.
//!
//! ```sh
//! #!/bin/sh
//! # title: Restart the printer
//! # about: Turns it off and on again
//! # output: show        (show, copy, or nothing)
//! ```

use crate::desk::News;
use crate::state::State;
use bloodshed_engine::{IngestKind, Record};
use bloodshed_platform::Platform;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub fn folder(os: &dyn Platform) -> PathBuf {
    os.paths().config.join("scripts")
}

pub fn index(s: &mut State) {
    s.desk.deed(|os| {
        let mut records = vec![];
        for entry in std::fs::read_dir(folder(os)).ok()?.flatten() {
            let path = entry.path();
            let Some(head) = read_head(&path) else { continue };
            records.push(Record {
                key: path.display().to_string(),
                title: head.title,
                subtitle: head.about,
                keywords: head.keywords,
                icon: "glyph:script".into(),
                stamp: 0,
                flags: 0,
            });
        }
        Some(News::Records { kind: IngestKind::Scripts, records })
    });
}

#[derive(Debug, Default, PartialEq)]
pub struct Head {
    pub title: String,
    pub about: String,
    pub keywords: String,
    pub output: String,
}

fn read_head(path: &Path) -> Option<Head> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path).ok()?.take(4096).read_to_end(&mut bytes).ok()?;
    parse_head(&String::from_utf8_lossy(&bytes))
}

pub fn parse_head(text: &str) -> Option<Head> {
    let mut head = Head::default();
    for line in text.lines().take(30) {
        let line = line.trim();
        let Some(rest) = ["#", "//", "--", "REM ", "rem ", "::", ";"].iter().find_map(|mark| line.strip_prefix(mark))
        else {
            continue;
        };
        let Some((name, value)) = rest.split_once(':') else { continue };
        let value = value.trim().to_owned();
        match name.trim().to_ascii_lowercase().as_str() {
            "title" => head.title = value,
            "about" => head.about = value,
            "keywords" => head.keywords = value,
            "output" => head.output = value.to_lowercase(),
            _ => {}
        }
    }
    (!head.title.is_empty()).then_some(head)
}

/// Runs a script without holding anything up and reports what it said.
pub fn run(s: &mut State, path: String, args: String) {
    s.hide();
    s.desk.long(move |_, tell| {
        let file = PathBuf::from(&path);
        let head = read_head(&file).unwrap_or_default();
        let title = if head.title.is_empty() { path.clone() } else { head.title };
        let done = command(&file).args(args.split_whitespace()).stdin(Stdio::null()).output();
        tell(match done {
            Err(e) => News::Failed { what: format!("run “{title}”"), why: e.to_string() },
            Ok(out) if !out.status.success() => {
                let said = String::from_utf8_lossy(&out.stderr);
                News::Failed {
                    what: format!("finish “{title}”"),
                    why: first_line(&said).unwrap_or_else(|| out.status.to_string()),
                }
            }
            Ok(out) => {
                let said = String::from_utf8_lossy(&out.stdout).trim_end().to_owned();
                match head.output.as_str() {
                    "copy" => News::CopyText(said),
                    "show" if !said.is_empty() => News::ScriptSaid { title, body: said },
                    _ => return,
                }
            }
        });
    });
}

fn first_line(text: &str) -> Option<String> {
    text.lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_owned)
}

fn command(file: &Path) -> Command {
    let ext = file.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    let through = |program: &str, flags: &[&str]| {
        let mut c = Command::new(program);
        c.args(flags).arg(file);
        c
    };
    let mut command = match ext.as_str() {
        "ps1" => through(
            if cfg!(windows) { "powershell" } else { "pwsh" },
            &["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"],
        ),
        "bat" | "cmd" => through("cmd", &["/C"]),
        "py" => through(if cfg!(windows) { "py" } else { "python3" }, &[]),
        "js" => through("node", &[]),
        // Runs even when the file was saved without its executable bit.
        "sh" => through("sh", &[]),
        _ => Command::new(file),
    };
    if let Some(folder) = file.parent() {
        command.current_dir(folder);
    }
    bloodshed_platform::clean(&mut command);
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_header_makes_a_command_and_its_absence_does_not() {
        let head =
            parse_head("#!/bin/sh\n# title: Restart the printer\n# About: Off and on: again\n# output: SHOW\necho hi")
                .unwrap();
        assert_eq!(
            (head.title.as_str(), head.about.as_str(), head.output.as_str()),
            ("Restart the printer", "Off and on: again", "show")
        );
        assert_eq!(parse_head("// title: Node one\n").unwrap().title, "Node one");
        assert_eq!(parse_head("#!/bin/sh\necho title: no"), None);
    }
}
