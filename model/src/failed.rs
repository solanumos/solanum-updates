use std::path::Path;

use serde_json::{Value, json};
use solanum_common::events::clean;
use solanum_common::fs;

use crate::history::{History, Run, What};

pub const FOLDER: &str = "/var/lib/solanum-updates";
pub const FILE: &str = "/var/lib/solanum-updates/failed";
pub const ENDED: &str = "/var/lib/solanum-updates/ended";
const MOST: u64 = 16 << 10;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Failed {
    pub at: i64,
    pub why: String,
    pub changed: bool,
    pub point: Option<u32>,
}

fn noted() -> Option<Failed> {
    let text = fs::read_text(Path::new(FILE), MOST).ok()?;
    let said: Value = serde_json::from_str(&text).ok()?;
    Some(Failed {
        at: said["at"].as_i64()?,
        why: clean(said["why"].as_str().unwrap_or_default()).into_owned(),
        changed: said["changed"].as_bool().unwrap_or(true),
        point: said["point"]
            .as_u64()
            .and_then(|point| point.try_into().ok()),
    })
}

pub fn whole() -> i64 {
    let text = fs::read_text(Path::new(ENDED), MOST).unwrap_or_default();
    text.trim().parse().unwrap_or(0)
}

pub fn read(history: &History) -> Option<Failed> {
    let packages = |run: &&Run| run.what != What::Apps;
    let last = history.runs.iter().find(packages);
    let noted = noted();
    let after = |at: i64| last.is_some_and(|run| run.at > at && !run.failed);
    if let Some(noted) = noted.filter(|noted| !after(noted.at)) {
        return Some(noted);
    }
    let last = last.filter(|run| run.failed && run.at > whole());
    let last = last.filter(|run| matches!(run.what, What::Update | What::Automatic));
    last.map(|run| Failed {
        at: run.at,
        why: String::new(),
        changed: true,
        point: run.point,
    })
}

impl Failed {
    pub fn text(&self) -> String {
        let said =
            json!({"at": self.at, "why": self.why, "changed": self.changed, "point": self.point});
        format!("{said}\n")
    }
}
