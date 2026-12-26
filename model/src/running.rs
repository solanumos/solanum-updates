use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use serde_json::{Value, json};
use solanum_common::events::clean;
use solanum_common::{fs as files, lock};

pub const STEP: &str = "/run/solanum/updates-step";
const NIGHTLY: &str = "/run/unattended-upgrades.pid";
const NIGHTLY_STEP: &str = "/run/unattended-upgrades.progress";
const NIGHTLY_NAME: &str = "unattended-upgr";
const MOST: u64 = 4096;
const LOCKS: &str = "/proc/locks";
const PACKAGES: [&str; 2] = ["/var/lib/dpkg/lock-frontend", "/var/lib/dpkg/lock"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Step {
    pub words: String,
    pub percent: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Running {
    Update(Step),
    Other,
}

fn read(path: &str) -> String {
    files::read_text(Path::new(path), MOST).unwrap_or_default()
}

fn name(pid: u64) -> String {
    fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default()
}

fn helper() -> Option<Step> {
    let step: Value = serde_json::from_str(&read(STEP)).ok()?;
    let pid = step["pid"].as_u64()?;
    name(pid).starts_with("updates-helper").then(|| Step {
        words: clean(step["words"].as_str().unwrap_or_default()).into_owned(),
        percent: step["percent"].as_u64().map(|percent| percent.min(100)),
    })
}

fn nightly() -> Option<Step> {
    let pid = read(NIGHTLY).trim().parse().ok()?;
    if !name(pid).starts_with(NIGHTLY_NAME) {
        return None;
    }
    let said = read(NIGHTLY_STEP);
    let percent = said
        .split_whitespace()
        .find_map(|word| word.parse::<f64>().ok())
        .filter(|percent| (0.0..=100.0).contains(percent));
    Some(Step {
        words: String::new(),
        percent: percent.map(|percent| percent.round() as u64),
    })
}

pub fn now() -> Option<Running> {
    helper()
        .or_else(nightly)
        .map(Running::Update)
        .or_else(|| (lock::holder().is_some() || packages()).then_some(Running::Other))
}

fn packages() -> bool {
    let nodes: Vec<String> = PACKAGES
        .iter()
        .filter_map(|path| Some(fs::metadata(path).ok()?.ino().to_string()))
        .collect();
    let locks = fs::read_to_string(LOCKS).unwrap_or_default();
    locks.lines().any(|line| {
        let words: Vec<&str> = line.split_whitespace().collect();
        let [_, "POSIX", _, "WRITE", pid, place, ..] = words[..] else {
            return false;
        };
        let node = place.rsplit(':').next().unwrap_or_default();
        nodes.iter().any(|known| known == node)
            && fs::metadata(format!("/proc/{pid}")).is_ok_and(|process| process.uid() == 0)
    })
}

pub fn changing() -> bool {
    now().is_some()
}

pub fn text(words: &str, percent: Option<u64>) -> String {
    json!({"pid": std::process::id(), "words": words, "percent": percent}).to_string()
}
