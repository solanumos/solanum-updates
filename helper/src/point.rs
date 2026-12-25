use std::env;
use std::fs;
use std::path::Path;

use solanum_common::events::{Ending, Kind};
use solanum_common::privilege::{self, REFUSED};
use solanum_common::run::Limit;
use solanum_common::words::t;
use updates_model::time;

use crate::work::{Trouble, agreed, say, send};

const RESTORE: &str = "restore";
const CONFIG: &str = "/etc/snapper/configs/root";
const DEFAULTS: &str = "/etc/default/snapper";
const HANDED: &str = "SOLANUM_POINT";
const LIMIT: u64 = 120;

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

fn asked(verb: &str, about: &str) -> Result<Option<u32>, Ending> {
    let mut started = privilege::root(RESTORE)
        .verb(verb, &[about])
        .run()
        .map_err(|error| Ending {
            errors: t("Can't start restore-helper: %s", &[&error]),
            ..Ending::default()
        })?;
    let (mut taken, mut why) = (None, None);
    for event in started.by_ref() {
        match event.kind {
            Kind::Fail => why = Some(event.text),
            Kind::Ok => {
                taken = number(&event.text);
                send(&event);
            }
            _ => send(&event),
        }
    }
    let ending = started.end();
    match ending.ok() {
        true => Ok(taken),
        false => Err(Ending {
            errors: why.unwrap_or_else(|| ending.to_string()),
            ..ending
        }),
    }
}

fn older(packages: usize) -> Result<Option<u32>, Ending> {
    let day = time::day(time::now());
    let words = match packages {
        1 => t("Before the update of %s, 1 package", &[&day]),
        _ => t("Before the update of %s, %d packages", &[&day, &packages]),
    };
    let taken = asked("take", &words)?;
    if let Some(number) = taken {
        let number = number.to_string();
        let args = ["modify", "--cleanup-algorithm", "number", &number];
        let _ = Limit::secs(LIMIT).english().capture("snapper", &args);
    }
    Ok(taken)
}

pub fn take(packages: usize) -> Result<Option<u32>, Trouble> {
    let taken = match asked("before", &packages.to_string()) {
        Err(ending) if ending.code == Some(REFUSED) => older(packages),
        taken => taken,
    };
    let why = match taken {
        Ok(Some(number)) => return Ok(Some(number)),
        Ok(None) => t("restore-helper didn't say which restore point it took", &[]),
        Err(ending) => ending.errors,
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
