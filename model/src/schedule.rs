use std::path::{Path, PathBuf};

use solanum_common::fs;
use solanum_common::run::Limit;

pub const TIMER: &str = "apt-daily-upgrade.timer";
pub const APPS_TIMER: &str = "solanum-flatpak-update.timer";
pub const TIMERS: [&str; 2] = [TIMER, APPS_TIMER];
pub const ANY: &str = "any";
const UNITS: &str = "/etc/systemd/system";
const FILE: &str = "solanum.conf";
const CALENDAR: &str = "OnCalendar";
const DAILY: &str = "*-*-*";
const HOURLY: &str = "..23";
const LIMIT: u64 = 20;
const MOST: u64 = 64 << 10;

pub fn clock(text: &str) -> bool {
    let two = |part: &str, most: u8| {
        part.len() == 2
            && part.bytes().all(|byte| byte.is_ascii_digit())
            && part.parse::<u8>().is_ok_and(|number| number <= most)
    };
    text.split_once(':')
        .is_some_and(|(hours, minutes)| two(hours, 23) && two(minutes, 59))
}

pub fn path(timer: &str) -> PathBuf {
    Path::new(UNITS).join(format!("{timer}.d")).join(FILE)
}

pub fn text(time: &str) -> String {
    let (hour, minute) = time.split_once(':').unwrap_or((time, "00"));
    format!(
        "[Timer]\nOnCalendar=\nOnCalendar={DAILY} {hour}{HOURLY}:{minute}\nRandomizedDelaySec=15m\nPersistent=true\n"
    )
}

fn files() -> Vec<PathBuf> {
    let folder = Path::new(UNITS).join(format!("{TIMER}.d"));
    let found = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut files: Vec<PathBuf> = found
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ending| ending == "conf"))
        .collect();
    files.sort();
    files
}

fn hour(calendar: &str) -> Option<String> {
    let time = calendar.trim_start_matches(DAILY).trim();
    let time = time.replacen(HOURLY, "", 1);
    let parts: Result<Vec<u8>, _> = time.split(':').map(str::parse).collect();
    match parts.ok()?[..] {
        [hour, minute] | [hour, minute, 0] if hour < 24 && minute < 60 => {
            Some(format!("{hour:02}:{minute:02}"))
        }
        _ => None,
    }
}

pub fn time() -> Option<String> {
    let shipped = String::new();
    let mut times = vec![shipped];
    for path in files() {
        let text = fs::read_text(&path, MOST).unwrap_or_default();
        let set = text.lines().filter_map(|line| line.split_once('='));
        for (_, value) in set.filter(|(key, _)| key.trim() == CALENDAR) {
            match value.trim() {
                "" => times.clear(),
                value => times.push(value.to_string()),
            }
        }
    }
    match &times[..] {
        [one] => hour(one),
        _ => None,
    }
}

pub fn on() -> bool {
    Limit::secs(LIMIT)
        .english()
        .capture("systemctl", &["is-enabled", "--quiet", TIMER])
        .is_ok_and(|output| output.ok())
}
