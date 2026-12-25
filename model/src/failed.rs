use std::os::unix::fs::MetadataExt;
use std::path::Path;

use serde_json::{Value, json};
use solanum_common::apt;
use solanum_common::events::clean;
use solanum_common::fs;

use crate::history::{History, Run, What};
use crate::{allowed, running};

pub const FOLDER: &str = "/var/lib/solanum-updates";
pub const FILE: &str = "/var/lib/solanum-updates/failed";
pub const ENDED: &str = "/var/lib/solanum-updates/ended";
pub const FINISHED: &str = "/var/lib/solanum/finish-packages";
const MOST: u64 = 16 << 10;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Failed {
    pub at: i64,
    pub why: String,
    pub changed: bool,
    pub point: Option<u32>,
    pub other: bool,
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
        other: false,
    })
}

pub fn whole() -> i64 {
    let text = fs::read_text(Path::new(ENDED), MOST).unwrap_or_default();
    text.trim().parse().unwrap_or(0)
}

fn finished() -> i64 {
    std::fs::metadata(FINISHED).map_or(0, |file| file.mtime())
}

pub fn read(history: &History) -> Option<Failed> {
    let packages = |run: &&Run| run.what != What::Apps;
    let last = history.runs.iter().find(packages);
    let noted = noted();
    let after = |at: i64| last.is_some_and(|run| run.at > at && !run.failed);
    let dpkg = apt::Run::new();
    let half = dpkg.interrupted();
    let idle = !half && dpkg.holder().is_none();
    let mended = if idle { finished() } else { 0 };
    let noted = noted.filter(|noted| !after(noted.at) && !(noted.changed && mended > noted.at));
    if noted.is_some() {
        return noted;
    }
    let updates = |run: &&Run| matches!(run.what, What::Update | What::Automatic);
    if half && !allowed::went_back() && !running::changing() {
        let cut = last.filter(updates);
        let cut = cut.filter(|run| run.failed || run.ended.is_none());
        return Some(Failed {
            at: last.map_or(0, |run| run.at),
            changed: true,
            point: cut.and_then(|run| run.point),
            other: cut.is_none(),
            ..Failed::default()
        });
    }
    let last = last.filter(|run| run.failed && run.ended.is_some() && run.at > whole().max(mended));
    last.filter(updates).map(|run| Failed {
        at: run.at,
        changed: true,
        point: run.point,
        ..Failed::default()
    })
}

impl Failed {
    pub fn text(&self) -> String {
        let said =
            json!({"at": self.at, "why": self.why, "changed": self.changed, "point": self.point});
        format!("{said}\n")
    }
}
