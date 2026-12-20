use solanum_common::words::t;

use crate::points::{self, Point};
use crate::{aptlog, flatpaklog};

const SHOWN: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Installed,
    Updated,
    Downgraded,
    Reinstalled,
    Removed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Automatic,
    Update,
    Install,
    Removal,
    Change,
    Apps,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    pub change: Change,
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub at: i64,
    pub ended: Option<i64>,
    pub what: What,
    pub by: String,
    pub failed: bool,
    pub packages: Vec<Package>,
    pub point: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    pub runs: Vec<Run>,
    pub problems: Vec<String>,
}

impl Change {
    pub fn word(self) -> &'static str {
        match self {
            Change::Installed => "installed",
            Change::Updated => "updated",
            Change::Downgraded => "downgraded",
            Change::Reinstalled => "reinstalled",
            Change::Removed => "removed",
        }
    }

    fn counted(self, count: usize) -> String {
        let words = match self {
            Change::Installed => "%d installed",
            Change::Updated => "%d updated",
            Change::Downgraded => "%d made older",
            Change::Reinstalled => "%d installed again",
            Change::Removed => "%d removed",
        };
        t(words, &[&count])
    }
}

impl What {
    pub fn word(self) -> &'static str {
        match self {
            What::Automatic => "automatic",
            What::Update => "update",
            What::Install => "install",
            What::Removal => "removal",
            What::Change => "change",
            What::Apps => "apps",
        }
    }

    pub fn label(self) -> String {
        let words = match self {
            What::Automatic => "Automatic update",
            What::Update => "Update",
            What::Install => "Install",
            What::Removal => "Removal",
            What::Change => "Change",
            What::Apps => "Flatpak apps",
        };
        t(words, &[])
    }
}

impl Package {
    pub fn changed(&self) -> String {
        let (from, to) = (&self.from, &self.to);
        match self.change {
            Change::Updated | Change::Downgraded if !from.is_empty() && !to.is_empty() => {
                format!("{from} → {to}")
            }
            Change::Updated => t("updated", &[]),
            Change::Downgraded => t("made older", &[]),
            Change::Installed if to.is_empty() => t("installed", &[]),
            Change::Installed => t("installed %s", &[to]),
            Change::Reinstalled => t("installed again", &[]),
            Change::Removed => t("removed", &[]),
        }
    }
}

impl Run {
    pub fn label(&self) -> String {
        match self.by.as_str() {
            "" => self.what.label(),
            by => t("%s by %s", &[&self.what.label(), &by]),
        }
    }

    pub fn summary(&self) -> String {
        let kinds = [
            Change::Updated,
            Change::Installed,
            Change::Reinstalled,
            Change::Downgraded,
            Change::Removed,
        ];
        let count = |kind| {
            self.packages
                .iter()
                .filter(|one| one.change == kind)
                .count()
        };
        let mut parts: Vec<String> = kinds
            .into_iter()
            .map(|kind| (kind, count(kind)))
            .filter(|(_, count)| *count > 0)
            .map(|(kind, count)| kind.counted(count))
            .collect();
        if self.failed {
            parts.push(t("ended with an error", &[]));
        }
        parts.join(", ")
    }
}

fn name_points(runs: &mut [Run], points: &[Point]) {
    for at in 0..runs.len() {
        let before = runs.get(at + 1);
        let since = before.map(|run| run.ended.unwrap_or(run.at));
        runs[at].point = points::before(points, since, runs[at].at);
    }
}

impl History {
    pub fn read() -> History {
        let (mut runs, problem) = aptlog::read(SHOWN + 1);
        name_points(&mut runs, &points::read());
        let (apps, other) = flatpaklog::read();
        runs.extend(apps);
        runs.sort_by_key(|run| std::cmp::Reverse(run.at));
        runs.truncate(SHOWN);
        History {
            runs,
            problems: problem.into_iter().chain(other).collect(),
        }
    }
}
