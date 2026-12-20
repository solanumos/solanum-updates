use std::fs;

use serde_json::Value;
use solanum_common::events::clean;
use solanum_common::run::Limit;
use solanum_common::words::t;

use crate::{Pending, there};

pub const FWUPDMGR: &str = "fwupdmgr";
pub const NOTHING: i32 = 2;
const LIMIT: u64 = 120;
const MOST: usize = 4 << 20;
const CRYPTTAB: &str = "/etc/crypttab";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub waiting: Vec<Pending>,
    pub restart: bool,
}

pub fn here() -> bool {
    there(FWUPDMGR)
}

fn word(value: &Value, key: &str) -> String {
    let text = clean(value[key].as_str().unwrap_or_default()).into_owned();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn restarts(device: &Value) -> bool {
    let flags = device["Flags"].as_array().into_iter().flatten();
    flags
        .filter_map(Value::as_str)
        .any(|flag| flag == "needs-reboot" || flag == "needs-shutdown")
}

fn read(text: &str) -> Option<Found> {
    let found: Value = serde_json::from_str(text).ok()?;
    let devices = found["Devices"].as_array()?;
    let mut found = Found::default();
    for device in devices {
        let release = &device["Releases"][0];
        if release.is_object() {
            found.restart |= restarts(device);
            found.waiting.push(Pending {
                name: word(device, "Name"),
                from: word(device, "Version"),
                to: word(release, "Version"),
            });
        }
    }
    Some(found)
}

pub fn found() -> Result<Found, String> {
    if !here() {
        return Ok(Found::default());
    }
    let output = Limit::secs(LIMIT)
        .most(MOST)
        .english()
        .capture(FWUPDMGR, &["get-updates", "--json"])
        .map_err(|error| t("fwupdmgr can't start: %s", &[&error]))?;
    if output.code == Some(NOTHING) {
        return Ok(Found::default());
    }
    let found = output.ok().then(|| read(&output.text())).flatten();
    found.ok_or_else(|| match output.errors().trim() {
        "" => t("fwupdmgr didn't say what waits", &[]),
        why => why.to_string(),
    })
}

pub fn waiting() -> Result<Vec<Pending>, String> {
    found().map(|found| found.waiting)
}

pub fn tpm_unlocks() -> bool {
    let text = fs::read_to_string(CRYPTTAB).unwrap_or_default();
    text.lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .filter_map(|line| line.split_whitespace().nth(3))
        .flat_map(|options| options.split(','))
        .any(|option| option.starts_with("tpm2-device="))
}
