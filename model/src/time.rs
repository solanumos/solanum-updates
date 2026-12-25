use std::time::{SystemTime, UNIX_EPOCH};

pub use solanum_common::clock::when;
use solanum_common::words::t;

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

pub const DAY: i64 = 24 * 60 * 60;

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        })
}

fn local(at: i64) -> libc::tm {
    let time: libc::time_t = at;
    let mut parts: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&time, &mut parts) };
    parts
}

fn number(text: &str, least: i32, most: i32) -> Option<i32> {
    let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let number = digits.then(|| text.parse().ok())??;
    (least..=most).contains(&number).then_some(number)
}

pub fn parse(text: &str) -> Option<i64> {
    let mut words = text
        .split(|letter: char| letter == 'T' || letter.is_whitespace())
        .filter(|word| !word.is_empty());
    let (day, time) = (words.next()?, words.next()?);
    let mut day = day.split('-');
    let mut time = time.split(':');
    let mut parts: libc::tm = unsafe { std::mem::zeroed() };
    parts.tm_year = number(day.next()?, 1970, 9999)? - 1900;
    parts.tm_mon = number(day.next()?, 1, 12)? - 1;
    parts.tm_mday = number(day.next()?, 1, 31)?;
    parts.tm_hour = number(time.next()?, 0, 23)?;
    parts.tm_min = number(time.next()?, 0, 59)?;
    parts.tm_sec = number(time.next()?, 0, 60)?;
    parts.tm_isdst = -1;
    let seconds = unsafe { libc::mktime(&mut parts) };
    (seconds != -1).then_some(seconds)
}

pub fn recent(text: &str, now: i64) -> Option<i64> {
    if text.contains('-') {
        return parse(text);
    }
    let mut words = text.split_whitespace();
    let (month, day, clock) = (words.next()?, words.next()?, words.next()?);
    let month = 1 + MONTHS.iter().position(|name| name.starts_with(month))?;
    let year = local(now).tm_year + 1900;
    let in_year = |year: i32| parse(&format!("{year}-{month}-{day} {clock}"));
    in_year(year)
        .filter(|at| *at <= now + DAY)
        .or_else(|| in_year(year - 1))
}

pub fn stamp(at: i64) -> String {
    let parts = local(at);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        parts.tm_year + 1900,
        parts.tm_mon + 1,
        parts.tm_mday,
        parts.tm_hour,
        parts.tm_min,
        parts.tm_sec
    )
}

fn month(parts: &libc::tm) -> String {
    let at = usize::try_from(parts.tm_mon).unwrap_or(0).min(11);
    t(MONTHS[at], &[])
}

pub fn day(at: i64) -> String {
    let parts = local(at);
    format!("{} {}", parts.tm_mday, month(&parts))
}

pub fn lately(at: i64) -> String {
    let clock = solanum_common::clock::clock(at);
    let same = |day: i64| date(at) == date(day);
    match (same(now()), same(now() - DAY)) {
        (true, _) => t("today at %s", &[&clock]),
        (_, true) => t("yesterday at %s", &[&clock]),
        _ => t("on %s at %s", &[&day(at), &clock]),
    }
}

pub fn date(at: i64) -> String {
    let parts = local(at);
    format!(
        "{} {} {}",
        parts.tm_mday,
        month(&parts),
        parts.tm_year + 1900
    )
}
