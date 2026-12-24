use std::path::{Path, PathBuf};

use solanum_common::fs;
use solanum_common::run::Limit;

pub const TIMER: &str = "apt-daily-upgrade.timer";
pub const APPS_TIMER: &str = "solanum-flatpak-update.timer";
pub const TIMERS: [&str; 2] = [TIMER, APPS_TIMER];
pub const ANY: &str = "any";
const UNITS: &str = "/etc/systemd/system";
const FILE: &str = "solanum.conf";
const DAILY: &str = "OnCalendar=*-*-* ";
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
        "[Timer]\nOnCalendar=\n{DAILY}{hour}{HOURLY}:{minute}\nRandomizedDelaySec=15m\nPersistent=true\n"
    )
}

pub fn time() -> Option<String> {
    let text = fs::read_text(&path(TIMER), MOST).ok()?;
    let last = text
        .lines()
        .filter_map(|line| line.strip_prefix(DAILY))
        .last()?;
    let time = last.replacen(HOURLY, "", 1);
    clock(&time).then_some(time)
}

pub fn on() -> bool {
    Limit::secs(LIMIT)
        .english()
        .capture("systemctl", &["is-enabled", "--quiet", TIMER])
        .is_ok_and(|output| output.ok())
}
