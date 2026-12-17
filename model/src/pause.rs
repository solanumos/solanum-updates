use std::io;
use std::path::Path;

use solanum_common::fs;

use crate::time;

pub const FILE: &str = "/etc/solanum/updates-paused";
pub const LONGEST: i64 = 5;
const WEEK: i64 = 7 * 24 * 60 * 60;
const MOST: u64 = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pause {
    pub weeks: i64,
    pub until: i64,
}

pub fn read() -> Option<Pause> {
    let text = fs::read_text(Path::new(FILE), MOST).ok()?;
    let mut words = text.split_whitespace().map(str::parse::<i64>);
    let (weeks, until) = (words.next()?.ok()?, words.next()?.ok()?);
    let left = until.checked_sub(time::now())?;
    let sound = (1..=LONGEST).contains(&weeks) && (1..=LONGEST * WEEK).contains(&left);
    sound.then_some(Pause { weeks, until })
}

pub fn write(weeks: i64) -> io::Result<Pause> {
    let until = time::now() + weeks.clamp(1, LONGEST) * WEEK;
    let path = Path::new(FILE);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    fs::install(path, format!("{weeks} {until}\n").as_bytes(), 0o644)?;
    Ok(Pause { weeks, until })
}

pub fn clear() -> io::Result<()> {
    match std::fs::remove_file(FILE) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        done => done,
    }
}
