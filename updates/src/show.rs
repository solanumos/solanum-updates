use std::process::ExitCode;

use serde_json::{Value, json};
use solanum_common::lock;
use solanum_common::words::t;
use updates_model::history::{History, Run, What};
use updates_model::restart::{self, Restart};
use updates_model::waiting::{Part, Waiting};
use updates_model::{Pending, firmware, later, pause, schedule, time};

pub fn me() -> u32 {
    unsafe { libc::getuid() }
}

pub fn end_with_the_reader() {
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
}

fn print(value: &Value) -> ExitCode {
    println!("{value}");
    ExitCode::SUCCESS
}

pub fn state(waiting: &Waiting, part: Part) -> String {
    match waiting.part(part) {
        None => t("Looking", &[]),
        Some(Err(why)) => t("Couldn't be read: %s", &[&why]),
        Some(Ok([])) => t("Up to date", &[]),
        Some(Ok(list)) => t("%d wait", &[&list.len()]),
    }
}

pub fn last(history: &History) -> Option<&Run> {
    let updates = |run: &&Run| matches!(run.what, What::Update | What::Automatic);
    history.runs.iter().find(updates)
}

pub fn automatic() -> String {
    if !schedule::on() {
        return t("Automatic updates are off", &[]);
    }
    if let Some(pause) = pause::read() {
        let until = time::date(pause.until);
        return t("Automatic updates are paused until %s", &[&until]);
    }
    match schedule::time() {
        Some(at) => t("Updates install on their own at %s", &[&at]),
        None => t("Updates install on their own, once a day", &[]),
    }
}

pub fn waiting() -> ExitCode {
    let waiting = Waiting::read();
    for part in Part::ALL {
        println!("{}: {}", part.label(), state(&waiting, part));
        for one in waiting.part(part).into_iter().flatten().flatten() {
            let line = format!("  {}  {}", one.name, one.change());
            println!("{}", line.trim_end());
        }
    }
    if let Some(run) = last(&History::read()) {
        println!("{}", t("Last updated %s", &[&time::when(run.at)]));
    }
    println!("{}", automatic());
    if let Some(words) = restart::read(me()).words() {
        println!("{words}");
    }
    let unread = |part: &Part| matches!(waiting.part(*part), Some(Err(_)));
    match Part::ALL.iter().any(unread) {
        true => ExitCode::FAILURE,
        false => ExitCode::SUCCESS,
    }
}

fn listed(list: &[Pending]) -> Value {
    let one = |one: &Pending| json!({"name": one.name, "from": one.from, "to": one.to});
    list.iter().map(one).collect()
}

fn restarts(restart: &Restart) -> Value {
    let show = restart.needed() && !later::waits(&restart.why);
    json!({
        "needed": restart.needed(), "why": restart.why, "programs": restart.programs,
        "words": restart.words(), "show": show,
    })
}

pub fn waiting_json() -> ExitCode {
    let waiting = Waiting::read();
    let mut shown = json!({"unread": {}});
    for part in Part::ALL {
        let read = waiting.part(part).unwrap_or(Ok(&[]));
        shown[part.word()] = listed(read.unwrap_or_default());
        if let Err(why) = read {
            shown["unread"][part.word()] = json!(why);
        }
    }
    let removed = waiting.system.and_then(Result::ok);
    shown["removed"] = json!(removed.map(|planned| planned.removed).unwrap_or_default());
    shown["last"] = json!(last(&History::read()).map(|run| time::stamp(run.at)));
    shown["restart"] = restarts(&restart::read(me()));
    shown["busy"] = json!(lock::holder().map(|holder| holder.to_string()));
    shown["tpm"] = json!(firmware::tpm_unlocks());
    shown["automatic"] = json!({
        "on": schedule::on(),
        "time": schedule::time().unwrap_or_else(|| schedule::ANY.to_string()),
        "paused": pause::read().map(|pause| time::stamp(pause.until)),
        "words": automatic(),
    });
    print(&shown)
}
