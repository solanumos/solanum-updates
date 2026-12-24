use solanum_common::run::Limit;
use solanum_common::words::t;

use crate::apps::{self, FLATPAK};
use crate::history::{Change, Package, Run, What};
use crate::time;

const COLUMNS: &str = "--columns=time,change,application";
const LIMIT: u64 = 60;
const MOST: usize = 16 << 20;
const APART: i64 = 10 * 60;

fn changed(words: &str) -> Option<Change> {
    let has = |word: &str| words.split_whitespace().any(|each| each == word);
    if has("uninstall") {
        return Some(Change::Removed);
    }
    if has("update") {
        return Some(Change::Updated);
    }
    has("install").then_some(Change::Installed)
}

fn line(text: &str, now: i64) -> Option<(i64, Package)> {
    let mut fields = text.split('\t').map(str::trim);
    let at = time::recent(fields.next()?, now)?;
    let change = changed(fields.next()?)?;
    let name = fields.next().filter(|name| !name.is_empty())?;
    let package = Package {
        name: name.to_string(),
        change,
        from: String::new(),
        to: String::new(),
    };
    Some((at, package))
}

fn parse(text: &str, now: i64) -> Vec<Run> {
    let mut lines: Vec<(i64, Package)> = text.lines().filter_map(|each| line(each, now)).collect();
    lines.sort_by_key(|(at, _)| *at);
    let mut runs: Vec<Run> = Vec::new();
    for (at, package) in lines {
        match runs.last_mut() {
            Some(run) if at - run.ended.unwrap_or(run.at) <= APART => {
                run.ended = Some(at);
                if !run.packages.contains(&package) {
                    run.packages.push(package);
                }
            }
            _ => runs.push(Run {
                at,
                ended: Some(at),
                what: What::Apps,
                by: String::new(),
                failed: false,
                packages: vec![package],
                point: None,
            }),
        }
    }
    runs.reverse();
    runs
}

pub fn read() -> (Vec<Run>, Option<String>) {
    if !apps::here() {
        return (Vec::new(), None);
    }
    let output = Limit::secs(LIMIT)
        .most(MOST)
        .english()
        .capture(FLATPAK, &["history", COLUMNS]);
    let why = match output {
        Ok(output) if output.ok() => return (parse(&output.text(), time::now()), None),
        Ok(output) => apps::complaint(&output.errors()),
        Err(error) => error.to_string(),
    };
    let problem = t("Flatpak's history can't be read: %s", &[&why]);
    (Vec::new(), Some(problem))
}
