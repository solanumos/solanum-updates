use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use solanum_common::fs as files;
use solanum_common::run::Limit;
use solanum_common::words::t;

use crate::history::{Change, Package, Run, What};
use crate::system::bare;
use crate::time;

const FOLDER: &str = "/var/log/apt";
const LOG: &str = "history.log";
const MOST: usize = 64 << 20;
const LIMIT: u64 = 60;
const UPGRADES: [&str; 4] = ["upgrade", "dist-upgrade", "full-upgrade", "safe-upgrade"];
const UNATTENDED: [&str; 2] = ["unattended-upgrade", "unattended-upgrades"];

#[derive(Default)]
struct Entry {
    at: Option<i64>,
    ended: Option<i64>,
    command: String,
    by: String,
    failed: bool,
    packages: Vec<Package>,
}

fn changed(key: &str) -> Option<Change> {
    Some(match key {
        "Install" => Change::Installed,
        "Upgrade" => Change::Updated,
        "Downgrade" => Change::Downgraded,
        "Reinstall" => Change::Reinstalled,
        "Remove" | "Purge" => Change::Removed,
        _ => return None,
    })
}

fn listed(list: &str) -> Vec<&str> {
    let (mut found, mut depth, mut start) = (Vec::new(), 0usize, 0);
    for (at, letter) in list.char_indices() {
        match letter {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                found.push(list[start..at].trim());
                start = at + 1;
            }
            _ => {}
        }
    }
    found.push(list[start..].trim());
    found
}

fn package(change: Change, entry: &str) -> Option<Package> {
    let (name, versions) = entry.split_once(" (").unwrap_or((entry, ""));
    let name = bare(name.trim());
    if name.is_empty() {
        return None;
    }
    let mut versions = versions.trim_end_matches(')').split(',').map(str::trim);
    let mut next = || versions.next().unwrap_or_default().to_string();
    let (from, to) = match change {
        Change::Updated | Change::Downgraded => (next(), next()),
        Change::Removed => (next(), String::new()),
        Change::Installed | Change::Reinstalled => (String::new(), next()),
    };
    Some(Package {
        name: name.to_string(),
        change,
        from,
        to,
    })
}

fn what(command: &str, packages: &[Package]) -> What {
    let words: Vec<&str> = command.split_whitespace().collect();
    let program = |word: &str| UNATTENDED.contains(&word.rsplit('/').next().unwrap_or(word));
    if words.iter().any(|word| program(word)) {
        return What::Automatic;
    }
    if words.iter().any(|word| UPGRADES.contains(word)) {
        return What::Update;
    }
    let all = |change| packages.iter().all(|one| one.change == change);
    match packages {
        [] => What::Change,
        _ if all(Change::Installed) => What::Install,
        _ if all(Change::Removed) => What::Removal,
        _ if packages.iter().any(|one| one.change == Change::Updated) => What::Update,
        _ => What::Change,
    }
}

impl Entry {
    fn heard(&mut self, key: &str, value: &str) {
        match key {
            "Commandline" => self.command = value.to_string(),
            "Requested-By" => {
                let name = value.split_once(" (").map_or(value, |(name, _)| name);
                self.by = name.trim().to_string();
            }
            "Error" => self.failed = true,
            "End-Date" => self.ended = time::parse(value),
            _ => {
                if let Some(change) = changed(key) {
                    let found = listed(value)
                        .into_iter()
                        .filter_map(|one| package(change, one));
                    self.packages.extend(found);
                }
            }
        }
    }

    fn run(self) -> Option<Run> {
        let at = self.at?;
        (!self.packages.is_empty() || self.failed).then(|| Run {
            at,
            ended: self.ended,
            what: what(&self.command, &self.packages),
            by: self.by,
            failed: self.failed,
            packages: self.packages,
            point: None,
        })
    }
}

fn parse(text: &str) -> Vec<Run> {
    let mut runs = Vec::new();
    let mut entry = Entry::default();
    for line in text.lines() {
        let Some((key, value)) = line.split_once(": ") else {
            continue;
        };
        if key != "Start-Date" {
            entry.heard(key, value);
            continue;
        }
        let mut done = std::mem::take(&mut entry);
        done.failed |= done.ended.is_none();
        runs.extend(done.run());
        entry.at = time::parse(value);
    }
    runs.extend(entry.run());
    runs
}

fn rotated(name: &str) -> Option<u32> {
    let number = name.strip_prefix(LOG)?.strip_prefix('.')?;
    number
        .strip_suffix(".gz")
        .unwrap_or(number)
        .parse::<u32>()
        .ok()
}

fn logs() -> Vec<PathBuf> {
    let folder = Path::new(FOLDER);
    let mut old: Vec<(u32, PathBuf)> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| Some((rotated(entry.file_name().to_str()?)?, entry.path())))
        .collect();
    old.sort();
    let old = old.into_iter().map(|(_, path)| path);
    std::iter::once(folder.join(LOG)).chain(old).collect()
}

fn text(path: &Path) -> Result<String, String> {
    let failed = |error: &dyn std::fmt::Display| {
        let path = path.display();
        t("%s can't be read: %s", &[&path, &error])
    };
    if path.extension().is_none_or(|end| end != "gz") {
        return match files::read_text(path, MOST as u64) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
            read => read.map_err(|error| failed(&error)),
        };
    }
    let output = Limit::secs(LIMIT)
        .most(MOST)
        .english()
        .capture("gzip", &["-dc".as_ref(), path.as_os_str()])
        .map_err(|error| failed(&error))?;
    match output.ok() {
        true => Ok(output.text()),
        false => Err(failed(&output.errors().trim())),
    }
}

pub fn read(most: usize) -> (Vec<Run>, Option<String>) {
    let (mut runs, mut problem) = (Vec::new(), None);
    for path in logs() {
        if runs.len() >= most {
            break;
        }
        match text(&path) {
            Ok(text) => runs.extend(parse(&text).into_iter().rev()),
            Err(why) => problem = problem.or(Some(why)),
        }
    }
    runs.truncate(most);
    (runs, problem)
}
