use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use solanum_common::events::{Event, Kind};
use solanum_common::{fs as files, log};
use updates_model::failed::{self, Failed};
use updates_model::history::History;
use updates_model::{restart, running, time};

static STEP: Mutex<String> = Mutex::new(String::new());
static WHY: Mutex<String> = Mutex::new(String::new());
static CHANGED: AtomicBool = AtomicBool::new(false);
static POINT: AtomicU32 = AtomicU32::new(0);

fn text(of: &'static Mutex<String>) -> MutexGuard<'static, String> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

fn put(path: &str, text: &str) {
    if let Err(error) = files::install(Path::new(path), text.as_bytes(), 0o644) {
        log::warn(format_args!("{path} can't be written: {error}"));
    }
}

fn gone(path: &str) {
    let _ = fs::remove_file(path);
}

fn step(words: &str, percent: Option<u64>) {
    let new = running::text(words, percent);
    let mut step = text(&STEP);
    if *step != new && files::install(Path::new(running::STEP), new.as_bytes(), 0o644).is_ok() {
        *step = new;
    }
}

pub fn heard(event: &Event) {
    match event.kind {
        Kind::Busy => step(&event.text, None),
        Kind::Progress if event.total > 0 => {
            let percent = event.done.min(event.total) * 100 / event.total;
            step(&event.text, Some(percent));
        }
        Kind::Fail if text(&WHY).is_empty() => text(&WHY).clone_from(&event.text),
        _ => {}
    }
}

pub fn point(number: u32) {
    POINT.store(number, Ordering::SeqCst);
}

pub fn changing() {
    CHANGED.store(true, Ordering::SeqCst);
}

pub fn firmware() {
    put(restart::FIRMWARE, "");
}

pub fn failed() -> Failed {
    let now = Failed {
        at: time::now(),
        why: text(&WHY).clone(),
        changed: CHANGED.load(Ordering::SeqCst),
        point: Some(POINT.load(Ordering::SeqCst)).filter(|point| *point > 0),
        other: false,
    };
    let first = failed::read(&History::read()).filter(|first| first.changed);
    match first.and_then(|first| first.point) {
        Some(point) => Failed {
            changed: true,
            point: Some(point),
            ..now
        },
        None => now,
    }
}

pub fn ended(outcome: Option<&Failed>, whole: bool) {
    gone(running::STEP);
    if fs::create_dir_all(failed::FOLDER).is_err() {
        return;
    }
    match outcome {
        Some(failed) => put(failed::FILE, &failed.text()),
        None if whole => gone(failed::FILE),
        None => {}
    }
    let last = if whole { time::now() } else { failed::whole() };
    put(failed::ENDED, &format!("{last}\n"));
}
