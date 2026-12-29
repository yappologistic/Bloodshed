use crate::*;

/// Fixed rows for scenes and tests. Filters by substring; it does not rank.
#[derive(Default)]
pub struct Fixture;

const ROWS: &[(RowKind, &str, &str, &str)] = &[
    (RowKind::App, "Firefox", "Web browser", "Application"),
    (RowKind::App, "Files", "Browse the file system", "Application"),
    (RowKind::App, "Terminal", "Command line", "Application"),
    (RowKind::Command, "Clipboard history", "Search everything you copied", "Command"),
    (RowKind::Command, "Snap window left", "Fill the left half of the screen", "Command"),
    (RowKind::Command, "Pick a colour", "Copy a colour from the screen", "Command"),
    (RowKind::File, "invoice-december.pdf", "~/Documents/Accounts", "File"),
    (RowKind::File, "nocturne.flac", "~/Music/Chopin", "File"),
];

impl Engine for Fixture {
    fn ingest(&mut self, _: IngestKind, _: IngestMode, _: &[Record]) -> Result<()> {
        Ok(())
    }
    fn query(&mut self, _: Scope, text: &str, limit: u32, _: u64) -> Result<Results> {
        let q = text.to_ascii_lowercase();
        let rows = ROWS.iter().enumerate().filter_map(|(i, &(kind, title, subtitle, accessory))| {
            let at = title.to_ascii_lowercase().find(&q)?;
            Some(Row {
                id: i as u64 + 1,
                kind,
                section: 0,
                flags: 0,
                score: 0,
                title: title.into(),
                subtitle: subtitle.into(),
                icon: String::new(),
                accessory: accessory.into(),
                matches: if q.is_empty() { vec![] } else { vec![(at as u16, q.len() as u16)] },
                actions: vec![Action { id: 1, label: "Open".into(), shortcut: "enter".into() }],
            })
        });
        Ok(Results { rows: rows.take(limit as usize).collect(), elapsed_us: 0 })
    }
    fn act(&mut self, _: u64, _: u16, _: &str, _: u64) -> Result<Vec<Effect>> {
        Ok(vec![Effect::Hide])
    }
    fn call(&mut self, name: &str, _: &str, _: u64) -> Result<String> {
        Err(EngineError { code: -1, message: format!("the fixture has no `{name}`") })
    }
}
