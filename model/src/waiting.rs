use std::thread;

use solanum_common::words::t;

use crate::looked::{self, Old};
use crate::system::Planned;
use crate::{Pending, apps, firmware, system};

pub type Read<T> = Result<T, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Debian,
    Solanum,
    Apps,
    Firmware,
}

#[derive(Clone, Debug, Default)]
pub struct Waiting {
    pub system: Option<Read<Planned>>,
    pub looked: Option<i64>,
    pub old: Option<Old>,
    pub apps: Option<Read<Vec<Pending>>>,
    pub firmware: Option<Read<Vec<Pending>>>,
}

impl Part {
    pub const ALL: [Part; 4] = [Part::Debian, Part::Solanum, Part::Apps, Part::Firmware];

    pub fn word(self) -> &'static str {
        match self {
            Part::Debian => "debian",
            Part::Solanum => "solanum",
            Part::Apps => "apps",
            Part::Firmware => "firmware",
        }
    }

    pub fn label(self) -> String {
        let words = match self {
            Part::Debian => "Debian",
            Part::Solanum => "SolanumOS",
            Part::Apps => "Apps",
            Part::Firmware => "Firmware",
        };
        t(words, &[])
    }
}

pub fn waits(count: usize) -> String {
    match count {
        1 => t("1 update", &[]),
        _ => t("%d updates", &[&count]),
    }
}

fn plain(version: &str) -> &str {
    match version.strip_prefix('v') {
        Some(rest) if rest.starts_with(|first: char| first.is_ascii_digit()) => rest,
        _ => version,
    }
}

impl Pending {
    pub fn change(&self) -> String {
        match (plain(&self.from), plain(&self.to)) {
            ("", "") => t("newer build", &[]),
            ("", to) => to.to_string(),
            (from, to) => format!("{from} → {to}"),
        }
    }
}

fn listed(read: &Option<Read<Vec<Pending>>>) -> Option<Result<&[Pending], &str>> {
    let read = read.as_ref()?;
    Some(read.as_deref().map_err(String::as_str))
}

impl Waiting {
    pub fn read() -> Waiting {
        let mut waiting = Waiting::default();
        thread::scope(|scope| {
            scope.spawn(|| waiting.system = Some(system::planned()));
            scope.spawn(|| waiting.looked = looked::last());
            scope.spawn(|| waiting.apps = Some(apps::waiting()));
            scope.spawn(|| waiting.firmware = Some(firmware::waiting()));
        });
        waiting.old = looked::old(waiting.looked);
        waiting
    }

    pub fn part(&self, part: Part) -> Option<Result<&[Pending], &str>> {
        let system = |pick: fn(&Planned) -> &[Pending]| {
            let read = self.system.as_ref()?;
            Some(read.as_ref().map(pick).map_err(String::as_str))
        };
        match part {
            Part::Debian => system(|planned| &planned.debian),
            Part::Solanum => system(|planned| &planned.solanum),
            Part::Apps => listed(&self.apps),
            Part::Firmware => listed(&self.firmware),
        }
    }

    pub fn stale(&self, part: Part) -> Option<Old> {
        let system = matches!(part, Part::Debian | Part::Solanum);
        let none = matches!(self.part(part), Some(Ok([])));
        self.old.filter(|_| system && none)
    }

    pub fn count(&self, part: Part) -> usize {
        match self.part(part) {
            Some(Ok(list)) => list.len(),
            _ => 0,
        }
    }
}
