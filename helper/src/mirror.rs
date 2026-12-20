use std::fs;
use std::io;
use std::path::Path;

use solanum_common::events::Kind;
use solanum_common::fs as files;
use solanum_common::privilege::Call;
use solanum_common::run::Limit;
use solanum_common::words::t;
use updates_model::mirror::{self, Edit};

use crate::lists;
use crate::work::{self, Done, Trouble, say};

const APT: &str = "/usr/lib/apt/apt-helper";
const ANSWER: &str = "/run/solanum/mirror";
const LIMIT: u64 = 90;
const MOST: u64 = 4 << 20;

fn unchanged(address: &str, why: &str) -> String {
    t(
        "%s didn't answer as a Debian mirror, so nothing was changed: %s",
        &[&address, &why],
    )
}

fn reason(errors: &str) -> &str {
    let first = errors.lines().find_map(|line| line.strip_prefix("E: "));
    first.unwrap_or(errors).trim()
}

fn answers(address: &str) -> Result<(), String> {
    let suite = mirror::suite().unwrap_or_else(|| "stable".to_string());
    let release = format!("{address}/dists/{suite}/InRelease");
    let output = Limit::secs(LIMIT)
        .english()
        .capture(APT, &["download-file", &release, ANSWER])
        .map_err(|error| t("apt-helper can't start: %s", &[&error]))?;
    let text = files::read_text(Path::new(ANSWER), MOST).unwrap_or_default();
    let _ = fs::remove_file(ANSWER);
    if !output.ok() {
        return Err(unchanged(address, reason(&output.errors())));
    }
    match text.lines().any(|line| line == "Origin: Debian") {
        true => Ok(()),
        false => Err(unchanged(address, &t("%s isn't Debian's", &[&release]))),
    }
}

fn write(edits: &[Edit], text: fn(&Edit) -> &str) -> Result<(), String> {
    for edit in edits {
        let failed = |error: io::Error| {
            let path = edit.path.display();
            t("%s can't be changed: %s", &[&path, &error])
        };
        files::write(&edit.path, text(edit).as_bytes()).map_err(failed)?;
    }
    Ok(())
}

fn back(edits: &[Edit]) {
    if let Err(why) = write(edits, |edit| &edit.before) {
        say(Kind::Warn, &why);
    }
}

pub fn set(call: &Call) -> Done {
    let address = call.args[0].trim_end_matches('/');
    if !mirror::address(address) {
        return Err(t(
            "%s isn't a mirror's address, such as https://deb.debian.org/debian",
            &[&address],
        )
        .into());
    }
    let _held = work::hold()?;
    let edits = mirror::edits(address)?;
    let comes = t("Debian's packages come from %s", &[&address]);
    if edits.is_empty() {
        say(Kind::Ok, &comes);
        return Ok(());
    }
    say(Kind::Busy, &t("Asking %s for Debian's lists", &[&address]));
    answers(address)?;
    if let Err(why) = write(&edits, |edit| &edit.after) {
        back(&edits);
        return Err(why.into());
    }
    let missed = match lists::refresh() {
        Ok(missed) => missed,
        Err(trouble) => {
            back(&edits);
            return Err(trouble.into());
        }
    };
    if missed.iter().any(|line| line.contains(address)) {
        back(&edits);
        let why = t("apt couldn't read every list there", &[]);
        return Err(Trouble::Failed(unchanged(address, &why)).into());
    }
    say(Kind::Ok, &comes);
    Ok(())
}
