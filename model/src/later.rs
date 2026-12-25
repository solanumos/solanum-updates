use std::fs;
use std::io;
use std::path::PathBuf;

use solanum_common::{fs as files, paths};

use crate::time;

const BOOT: &str = "/proc/sys/kernel/random/boot_id";
const DAY: i64 = 24 * 60 * 60;

pub fn folder() -> PathBuf {
    paths::state().join("updates")
}

pub fn file() -> PathBuf {
    folder().join("restart-later")
}

fn told(why: &[String]) -> String {
    let boot = fs::read_to_string(BOOT).unwrap_or_default();
    format!("{}\n{}\n", boot.trim(), why.join("\n"))
}

pub fn write(why: &[String]) -> io::Result<()> {
    fs::create_dir_all(folder())?;
    let text = format!("{}\n{}", time::now(), told(why));
    files::install(&file(), text.as_bytes(), 0o600)
}

pub fn told_already(why: &[String]) -> bool {
    let text = fs::read_to_string(file()).unwrap_or_default();
    text.split_once('\n')
        .is_some_and(|(_, rest)| rest == told(why))
}

pub fn waits(why: &[String]) -> bool {
    let text = fs::read_to_string(file()).unwrap_or_default();
    let Some((at, rest)) = text.split_once('\n') else {
        return false;
    };
    let since = at.parse().map(|at: i64| time::now() - at);
    rest == told(why) && since.is_ok_and(|since| (0..DAY).contains(&since))
}
