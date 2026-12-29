//! Every name the app calls on the engine, and the JSON that goes with it. Nothing else in the
//! app spells one of these, so a change on the engine's side lands here and nowhere else.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub mod name {
    pub const SETTINGS_GET: &str = "settings.get";
    pub const SETTINGS_SET: &str = "settings.set";
    pub const SETTINGS_EXPORT: &str = "settings.export";
    pub const SETTINGS_IMPORT: &str = "settings.import";
    pub const SNIPPET_SAVE: &str = "snippet.save";
    pub const QUICKLINK_SAVE: &str = "quicklink.save";
    pub const SNIPPET_GET: &str = "snippet.get";
    pub const QUICKLINK_GET: &str = "quicklink.get";
    pub const COMMAND_LIST: &str = "command.list";
    pub const HOSTS_PARSE: &str = "hosts.parse";
    pub const HOSTS_WRITE: &str = "hosts.write";
    pub const NOTE_LIST: &str = "note.list";
    pub const NOTE_SAVE: &str = "note.save";
    pub const NOTE_DELETE: &str = "note.delete";
    pub const CLIP_GET: &str = "clip.get";
    pub const TEXT_LIST: &str = "text.list";
    pub const TEXT_RUN: &str = "text.run";
    pub const QR: &str = "qr";
    pub const TOOLS_PROBLEMS: &str = "tools.problems";
    pub const RENAME_PLAN: &str = "rename.plan";
    pub const COLOR_FORMATS: &str = "color.formats";
}

/// Unwraps `{"ok":...}` or turns `{"err":...}` into its message.
pub fn unwrap(reply: &str) -> Result<Value, String> {
    let mut value: Value =
        serde_json::from_str(reply).map_err(|e| format!("The engine sent something unreadable: {e}"))?;
    if let Some(err) = value.get("err") {
        return Err(err.get("message").and_then(Value::as_str).unwrap_or("The engine refused.").to_owned());
    }
    Ok(value.get_mut("ok").map(Value::take).unwrap_or(Value::Null))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QualityChoice {
    #[default]
    Auto,
    Full,
    Low,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MotionChoice {
    #[default]
    System,
    On,
    Off,
}

/// A region of the screen in thousandths of the work area, so it survives a change of display.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Zone {
    pub name: String,
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub hotkey: String,
    pub quality: QualityChoice,
    pub reduced_motion: MotionChoice,
    pub sounds: bool,
    pub text_scale: f32,
    pub launch_at_login: bool,
    pub clip_enabled: bool,
    pub clip_limit: u32,
    pub clip_days: u32,
    pub clip_excluded: Vec<String>,
    pub file_roots: Vec<String>,
    pub aliases: BTreeMap<String, String>,
    pub hotkeys: BTreeMap<String, String>,
    pub zones: Vec<Zone>,
    pub first_run_done: bool,
    /// 0 is the yellow one, 1 to 5 go from light to dark.
    pub skin_tone: u8,
    /// What everything is made of, by name. Garnet when the name is not known.
    pub skin: String,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            hotkey: DEFAULT_HOTKEY.into(),
            quality: QualityChoice::Auto,
            reduced_motion: MotionChoice::System,
            sounds: true,
            text_scale: 1.0,
            launch_at_login: false,
            clip_enabled: true,
            clip_limit: 500,
            clip_days: 30,
            clip_excluded: vec![],
            file_roots: vec![],
            aliases: BTreeMap::new(),
            hotkeys: BTreeMap::new(),
            zones: vec![],
            first_run_done: false,
            skin_tone: 0,
            skin: "garnet".into(),
        }
    }
}

/// Free on a stock desktop of each system, unlike the one everybody tries first.
pub const DEFAULT_HOTKEY: &str = if cfg!(target_os = "macos") { "alt+space" } else { "ctrl+space" };

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Snippet {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub key: String,
    pub name: String,
    pub keyword: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Quicklink {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub key: String,
    pub name: String,
    pub keyword: String,
    pub url: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Note {
    /// Tells notes apart while this program runs, also before they have a key.
    #[serde(skip)]
    pub id: u64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub key: String,
    pub text: String,
    pub stamp: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Clip {
    pub kind: String,
    pub text: String,
    pub path: String,
    pub source: String,
    pub width: u32,
    pub height: u32,
    pub stamp: u64,
}

/// `live` tools run while you type. The others make something new each time and wait to be asked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextTool {
    pub id: String,
    pub label: String,
    pub hint: String,
    pub live: bool,
}
impl Default for TextTool {
    fn default() -> Self {
        Self { id: String::new(), label: String::new(), hint: String::new(), live: true }
    }
}

/// A line of the hosts file. `raw` holds a line that is not an entry, kept as it was.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HostRow {
    pub on: bool,
    pub ip: String,
    pub names: String,
    pub comment: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextResult {
    pub output: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QrCode {
    pub size: usize,
    pub rows: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RenameRules {
    pub find: String,
    pub replace: String,
    pub regex: bool,
    pub case: String,
    pub prefix: String,
    pub suffix: String,
    pub number: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Renamed {
    pub from: String,
    pub to: String,
    pub problem: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorFormat {
    pub label: String,
    pub value: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_is_its_payload_or_its_message() {
        assert_eq!(unwrap(r#"{"ok":{"a":1}}"#).unwrap()["a"], 1);
        assert_eq!(unwrap(r#"{"err":{"code":4,"message":"No such snippet."}}"#).unwrap_err(), "No such snippet.");
        assert!(unwrap("nonsense").is_err());
    }

    #[test]
    fn settings_from_an_older_or_newer_version_still_load() {
        let s: Settings = serde_json::from_str(r#"{"hotkey":"alt+space","something_new":[1,2]}"#).unwrap();
        assert_eq!(s.hotkey, "alt+space");
        assert_eq!(s.clip_limit, Settings::default().clip_limit);
    }
}
