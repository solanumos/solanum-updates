use std::fs;
use std::path::PathBuf;

use solanum_common::words::t;
use updates_model::history::History;
use updates_model::waiting::Waiting;
use updates_model::{allowed, apps, later, looked, pause, schedule, system, time};

use crate::show;

const UPGRADED: &str = "/var/lib/apt/periodic/upgrade-stamp";
const INSTALLED: &str = "/etc/machine-id";
const WEEK: i64 = 7 * time::DAY;
const STOPPED: i64 = 14 * time::DAY;
const SURE: i64 = time::DAY / 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    pub stopped: i64,
    pub waiting: i64,
    pub told: i64,
}

pub fn file() -> PathBuf {
    later::folder().join("waiting-seen")
}

impl Seen {
    fn read() -> Seen {
        let text = fs::read_to_string(file()).unwrap_or_default();
        let mut words = text.split_whitespace().map(|word| word.parse().ok());
        let mut next = || words.next().flatten().unwrap_or(0);
        Seen {
            stopped: next(),
            waiting: next(),
            told: next(),
        }
    }

    pub fn text(self) -> String {
        format!("{} {} {}\n", self.stopped, self.waiting, self.told)
    }
}

fn idle() -> Option<i64> {
    if !schedule::on() || pause::read().is_some() {
        return None;
    }
    let ran = looked::changed(UPGRADED).or_else(|| looked::changed(INSTALLED));
    let by_hand = show::last(&History::read()).map(|run| run.at);
    let last = ran.into_iter().chain(by_hand).max()?;
    Some(time::now() - last).filter(|idle| *idle > STOPPED)
}

fn count() -> usize {
    let waiting = Waiting {
        system: Some(system::planned()),
        apps: (!allowed::metered()).then(apps::waiting),
        ..Waiting::default()
    };
    show::COUNTED.iter().map(|part| waiting.count(*part)).sum()
}

fn since(noticed: i64, holds: bool, now: i64) -> i64 {
    match (holds, noticed) {
        (false, _) => 0,
        (true, 0) => now,
        (true, noticed) => noticed,
    }
}

pub fn look() -> (Seen, Option<(String, String)>) {
    let now = time::now();
    let old = Seen::read();
    let (idle, count) = (idle(), count());
    let seen = Seen {
        stopped: since(old.stopped, idle.is_some(), now),
        waiting: since(old.waiting, count > 0, now),
        told: old.told,
    };
    if now - seen.told < WEEK {
        return (seen, None);
    }
    let click = t("Click to open Updates.", &[]);
    if let Some(idle) = idle.filter(|_| now - seen.stopped > SURE) {
        let days = idle / time::DAY;
        let words = "This computer hasn't updated itself for %d days.";
        let why = allowed::held().map_or(String::new(), |why| format!(" {why}."));
        let body = format!("{}{why} {click}", t(words, &[&days]));
        return (seen, Some((t("Updates have stopped", &[]), body)));
    }
    if count > 0 && now - seen.waiting > WEEK {
        let title = match count {
            1 => t("1 update waits", &[]),
            _ => t("%d updates wait", &[&count]),
        };
        let body = t("Some of them don't install by themselves.", &[]);
        return (seen, Some((title, format!("{body} {click}"))));
    }
    (seen, None)
}
