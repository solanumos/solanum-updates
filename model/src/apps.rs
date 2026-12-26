use std::fs;
use std::path::Path;

use solanum_common::events::clean;
use solanum_common::run::Limit;
use solanum_common::words::t;

use crate::{Pending, there};

pub const FLATPAK: &str = "flatpak";
const LIMIT: u64 = 30;
const ANSWERING: u64 = 20;
const MOST: usize = 4 << 20;
const COLUMNS: &str = "--columns=name,application,version";

pub fn here() -> bool {
    there(FLATPAK)
}

pub fn yours(home: &Path) -> bool {
    let apps = home.join(".local/share/flatpak/app");
    !home.as_os_str().is_empty()
        && fs::read_dir(apps).is_ok_and(|mut entries| entries.next().is_some())
}

pub fn complaint(errors: &str) -> String {
    let last = errors.lines().map(str::trim).rfind(|line| !line.is_empty());
    let last = last.unwrap_or_default();
    last.strip_prefix("error: ").unwrap_or(last).to_string()
}

fn read(text: &str) -> Vec<Pending> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line
                .split('\t')
                .map(|field| clean(field.trim()).into_owned());
            let mut next = || fields.next().unwrap_or_default();
            let (name, id, to) = (next(), next(), next());
            let name = if name.is_empty() { id } else { name };
            (!name.is_empty()).then(|| Pending {
                name,
                from: String::new(),
                to,
            })
        })
        .collect()
}

fn listed(cached: bool) -> Result<Vec<Pending>, String> {
    let mut args = vec!["remote-ls", "--updates", COLUMNS];
    if cached {
        args.push("--cached");
    }
    let output = Limit::secs(if cached { LIMIT } else { ANSWERING })
        .most(MOST)
        .english()
        .capture(FLATPAK, &args)
        .map_err(|error| t("flatpak can't start: %s", &[&error]))?;
    match output.ok() {
        true => Ok(read(&output.text())),
        false if output.timed_out => Err(t("flatpak didn't answer in time", &[])),
        false => Err(complaint(&output.errors())),
    }
}

pub fn fresh() -> Result<Vec<Pending>, String> {
    match here() {
        true => listed(false),
        false => Ok(Vec::new()),
    }
}

pub fn waiting() -> Result<Vec<Pending>, String> {
    if !here() {
        return Ok(Vec::new());
    }
    listed(true).or_else(|_| listed(false))
}
