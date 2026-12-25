use solanum_common::words::t;

use crate::history::{History, Run, What};
use crate::system::Planned;

const LEAST: usize = 5;
const RUNS: usize = 5;
const USUAL: i64 = 3;
const SLOWEST: i64 = 20;
const APP: i64 = 20;
const KERNEL: i64 = 60;
const AROUND: i64 = 30;
const EXACT: i64 = 10;
const STEP: i64 = 5;

fn each(history: &History) -> i64 {
    let took = |run: &Run| {
        let known = matches!(run.what, What::Update | What::Automatic) && !run.failed;
        let count = i64::try_from(run.packages.len()).ok()?;
        let took = run.ended? - run.at;
        (known && run.packages.len() >= LEAST && took > 0).then(|| took / count)
    };
    let mut took: Vec<i64> = history.runs.iter().filter_map(took).take(RUNS).collect();
    took.sort_unstable();
    let middle = took.get(took.len() / 2).copied();
    middle.unwrap_or(USUAL).clamp(1, SLOWEST)
}

fn kernel(planned: &Planned) -> bool {
    let mut names = planned.debian.iter().map(|one| one.name.as_str());
    names.any(|name| name.starts_with("linux-image-"))
}

pub fn restarts(planned: &Planned) -> bool {
    let mut names = planned.debian.iter().map(|one| one.name.as_str());
    kernel(planned)
        || names.any(|name| name.ends_with("-microcode") || name.starts_with("nvidia-driver"))
}

pub fn minutes(planned: &Planned, apps: usize, history: &History) -> i64 {
    let (packages, apps) = (planned.count() as i64, apps as i64);
    let mut seconds = apps * APP;
    if packages > 0 {
        seconds += AROUND + packages * each(history);
    }
    if kernel(planned) {
        seconds += KERNEL;
    }
    let minutes = (seconds + 59) / 60;
    match minutes {
        ..=EXACT => minutes.max(1),
        _ => (minutes + STEP - 1) / STEP * STEP,
    }
}

pub fn words(minutes: i64) -> String {
    match minutes {
        1 => t("It takes about a minute once it's downloaded", &[]),
        _ => t(
            "It takes about %d minutes once it's downloaded",
            &[&minutes],
        ),
    }
}
