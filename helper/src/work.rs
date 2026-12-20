use std::error::Error;
use std::path::Path;

use solanum_common::events::{self, Event, Kind};
use solanum_common::run::Limit;
use solanum_common::words::t;

pub type Done = Result<(), Box<dyn Error>>;

const LIMIT: u64 = 120;

pub fn say(kind: Kind, text: &str) {
    events::send(&Event::new(kind, text));
}

pub fn started() -> bool {
    Path::new("/run/systemd/system").exists()
}

pub fn systemctl(args: &[&str]) -> Result<(), String> {
    let output = Limit::secs(LIMIT)
        .english()
        .capture("systemctl", args)
        .map_err(|error| t("systemctl can't start: %s", &[&error]))?;
    match output.ok() {
        true => Ok(()),
        false => Err(t(
            "systemctl %s didn't work: %s",
            &[&args.join(" "), &output.errors().trim()],
        )),
    }
}
