use std::env;
use std::fs;
use std::path::Path;

use solanum_common::events::{self, Kind};
use solanum_common::privilege;
use solanum_common::words::t;

use crate::work::{Trouble, agreed, say};

const RESTORE: &str = "restore";
const CONFIG: &str = "/etc/snapper/configs/root";
const DEFAULTS: &str = "/etc/default/snapper";
const HANDED: &str = "SOLANUM_POINT";

fn off() -> bool {
    let text = fs::read_to_string(DEFAULTS).unwrap_or_default();
    let said = text
        .lines()
        .filter_map(|line| line.strip_prefix("DISABLE_APT_SNAPSHOT="))
        .last();
    said.is_some_and(|said| said.trim_matches(['"', '\'']) == "yes")
}

pub fn ready() -> Result<Option<String>, String> {
    if !privilege::root(RESTORE).path().exists() {
        return Ok(Some(t(
            "solanum-restore isn't installed, so there's no restore point before this",
            &[],
        )));
    }
    if off() {
        return Ok(Some(t(
            "Restore points are off, so there's none before this",
            &[],
        )));
    }
    match Path::new(CONFIG).exists() {
        true => Ok(None),
        false => Err(t(
            "Restore points aren't set up, so there's none before this",
            &[],
        )),
    }
}

pub fn handed(number: u32) {
    unsafe { env::set_var(HANDED, number.to_string()) };
}

fn number(text: &str) -> Option<u32> {
    text.split(|letter: char| !letter.is_ascii_digit())
        .find_map(|digits| digits.parse().ok())
}

fn asked(packages: usize) -> Result<Option<u32>, String> {
    let mut started = privilege::root(RESTORE)
        .verb("before", &[&packages.to_string()])
        .run()
        .map_err(|error| t("Can't start restore-helper: %s", &[&error]))?;
    let (mut taken, mut why) = (None, None);
    for event in started.by_ref() {
        match event.kind {
            Kind::Fail => why = Some(event.text),
            Kind::Ok => {
                taken = number(&event.text);
                events::send(&event);
            }
            _ => events::send(&event),
        }
    }
    let ending = started.end();
    match ending.ok() {
        true => Ok(taken),
        false => Err(why.unwrap_or_else(|| ending.to_string())),
    }
}

pub fn take(packages: usize) -> Result<Option<u32>, Trouble> {
    let why = match asked(packages) {
        Ok(Some(number)) => return Ok(Some(number)),
        Ok(None) => t("restore-helper didn't say which restore point it took", &[]),
        Err(why) => why,
    };
    say(
        Kind::Warn,
        &t("There's no restore point before this: %s", &[&why]),
    );
    without()?;
    Ok(None)
}

pub fn without() -> Result<(), Trouble> {
    let without = t("Update without one", &[]);
    agreed(&t("Update without a restore point?", &[]), &without)
}
