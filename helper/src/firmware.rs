use std::time::Duration;

use solanum_common::events::{self, Events, Kind};
use solanum_common::words::t;
use updates_model::firmware::{self, FWUPDMGR, NOTHING};

use crate::work::{Trouble, agreed, say};

const REFRESHING: Duration = Duration::from_secs(5 * 60);
const UPDATING: Duration = Duration::from_secs(60 * 60);
const ENGLISH: [&str; 2] = ["LC_ALL=C.UTF-8", "LANGUAGE="];
const REFRESH: [&str; 3] = [FWUPDMGR, "refresh", "--force"];
const UPDATE: [&str; 4] = [FWUPDMGR, "update", "--assume-yes", "--no-reboot-check"];

fn fwupd(command: &[&str], limit: Duration) -> Result<(), String> {
    let mut args = ENGLISH.to_vec();
    args.extend(command);
    let mut started = Events::spawn("env", &args, limit)
        .map_err(|error| t("fwupdmgr can't start: %s", &[&error]))?;
    started.by_ref().for_each(|event| events::send(&event));
    let ending = started.end();
    if ending.ok() || ending.code == Some(NOTHING) {
        return Ok(());
    }
    let last = ending.errors.lines().rfind(|line| !line.trim().is_empty());
    Err(last.map_or_else(|| ending.to_string(), |line| line.trim().to_string()))
}

fn ready() -> Result<(), Trouble> {
    if firmware::tpm_unlocks() {
        let words =
            "The TPM may refuse after the update: have the disk password or the recovery key ready";
        say(Kind::Warn, &t(words, &[]));
    }
    let power = "Keep the charger in, and don't turn the computer off until it's done";
    say(Kind::Warn, &t(power, &[]));
    agreed(
        &t("Update the firmware now?", &[]),
        &t("Update the firmware", &[]),
    )
}

pub fn update() -> Result<bool, Trouble> {
    if !firmware::here() {
        say(
            Kind::Skip,
            &t(
                "fwupd isn't installed, so it has no firmware to update",
                &[],
            ),
        );
        return Ok(false);
    }
    say(Kind::Busy, &t("Looking for new firmware", &[]));
    if let Err(why) = fwupd(&REFRESH, REFRESHING) {
        let old = "fwupd couldn't refresh its list, so it keeps the one it has: %s";
        say(Kind::Warn, &t(old, &[&why]));
    }
    let found = firmware::found()?;
    if found.waiting.is_empty() {
        say(Kind::Ok, &t("The firmware is up to date", &[]));
        return Ok(false);
    }
    for one in &found.waiting {
        say(Kind::Text, &format!("{}  {}", one.name, one.change()));
    }
    ready()?;
    say(Kind::Busy, &t("Updating the firmware", &[]));
    let _changing = events::hold();
    fwupd(&UPDATE, UPDATING).map_err(|why| t("Updating the firmware failed: %s", &[&why]))?;
    say(Kind::Ok, &t("The firmware is updated", &[]));
    Ok(found.restart)
}
