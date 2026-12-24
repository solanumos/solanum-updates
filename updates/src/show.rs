use std::process::ExitCode;

use serde_json::{Value, json};
use solanum_common::status::Status;
use solanum_common::words::t;
use solanum_common::{lock, print};
use updates_model::history::{History, Run, What};
use updates_model::looked::Old;
use updates_model::news::{self, News};
use updates_model::restart::{self, Restart};
use updates_model::waiting::{Part, Waiting, waits};
use updates_model::{Pending, allowed, firmware, later, pause, schedule, time};

pub const COUNTED: [Part; 3] = [Part::Debian, Part::Solanum, Part::Apps];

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
        Some(Ok([])) => match waiting.stale(part) {
            Some(old) => old.state(),
            None => t("Up to date", &[]),
        },
        Some(Ok(list)) => waits(list.len()),
    }
}

pub fn total(waiting: &Waiting) -> Option<usize> {
    let read = COUNTED.iter().all(|part| waiting.part(*part).is_some());
    read.then(|| COUNTED.iter().map(|part| waiting.count(*part)).sum())
}

pub fn unread(waiting: &Waiting) -> bool {
    let mut parts = COUNTED.iter().map(|part| waiting.part(*part));
    parts.any(|part| matches!(part, Some(Err(_))))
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
    if let Some(held) = allowed::held() {
        return held;
    }
    match schedule::time() {
        Some(at) => t(
            "Updates install on their own at %s, while the computer is plugged in",
            &[&at],
        ),
        None => t(
            "Updates install on their own, once a day, while the computer is plugged in",
            &[],
        ),
    }
}

pub fn waiting() -> ExitCode {
    let waiting = Waiting::read();
    for part in Part::ALL {
        let head = format!("{}: {}", part.label(), state(&waiting, part));
        let list = waiting.part(part).into_iter().flatten().flatten();
        let rows: Vec<Vec<String>> = list
            .map(|one| vec![one.name.clone(), one.change()])
            .collect();
        match rows.is_empty() {
            true => print::line(0, &head),
            false => print::strong(&head),
        }
        print::columns(2, &rows);
    }
    println!();
    if let Some(run) = last(&History::read()) {
        print::line(0, &t("Last updated %s", &[&time::when(run.at)]));
    }
    print::line(0, &automatic());
    if let Some(words) = restart::read(me()).words() {
        match print::lit() {
            true => print::marked(Status::Warn, &words),
            false => println!("{words}"),
        }
    }
    if total(&waiting).is_some_and(|total| total > 0) {
        let words = "solanum-updates run installs what waits, after a restore point";
        print::line(0, &t(words, &[]));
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

const SHOWN: usize = 4;

fn part(id: &str, label: String, list: &[&Pending]) -> Option<Value> {
    if list.is_empty() {
        return None;
    }
    let names: Vec<&str> = list
        .iter()
        .take(SHOWN)
        .map(|one| one.name.as_str())
        .collect();
    let mut detail = names.join(", ");
    if list.len() > SHOWN {
        detail = t("%s and %d more", &[&detail, &(list.len() - SHOWN)]);
    }
    Some(json!({"id": id, "label": label, "detail": detail, "count": list.len()}))
}

fn parts(waiting: &Waiting) -> Value {
    let read = |part| waiting.part(part).and_then(Result::ok).unwrap_or_default();
    let system: Vec<&Pending> = read(Part::Debian)
        .iter()
        .chain(read(Part::Solanum))
        .collect();
    let apps: Vec<&Pending> = read(Part::Apps).iter().collect();
    let firmware: Vec<&Pending> = read(Part::Firmware).iter().collect();
    let all = [
        part("system", t("From Debian and Solanum", &[]), &system),
        part("apps", t("Your apps", &[]), &apps),
        part("firmware", t("Firmware", &[]), &firmware),
    ];
    Value::Array(all.into_iter().flatten().collect())
}

fn why(waiting: &Waiting) -> Option<String> {
    let unread = |part: &Part| match waiting.part(*part) {
        Some(Err(why)) => Some(t("%s couldn't be read: %s", &[&part.label(), &why])),
        _ => None,
    };
    let nothing = Part::ALL.iter().all(|part| waiting.count(*part) == 0);
    let old = || waiting.stale(Part::Debian).map(Old::words);
    nothing
        .then(|| COUNTED.iter().find_map(unread).or_else(old))
        .flatten()
}

fn notices(restart: &Restart) -> Value {
    let show = restart.needed() && !later::waits(&restart.why);
    match restart.words().filter(|_| show) {
        Some(words) => json!([{"id": "restart", "label": words}]),
        None => json!([]),
    }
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
    shown["parts"] = parts(&waiting);
    shown["why"] = json!(why(&waiting));
    let removed = waiting.system.and_then(Result::ok);
    shown["removed"] = json!(removed.map(|planned| planned.removed).unwrap_or_default());
    shown["last"] = json!(last(&History::read()).map(|run| time::stamp(run.at)));
    let restart = restart::read(me());
    shown["restart"] = restarts(&restart);
    shown["notices"] = notices(&restart);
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

pub fn held_json() -> ExitCode {
    let held = allowed::held().map(|why| json!({"id": "held", "label": why}));
    print(&json!({"held": held.into_iter().collect::<Vec<Value>>()}))
}

pub fn heading(run: &Run) -> String {
    format!("{}  {}", time::when(run.at), run.label())
}

pub fn back(point: u32) -> String {
    t(
        "solanum-restore back %d restores the system from before this",
        &[&point],
    )
}

pub fn history() -> ExitCode {
    let history = History::read();
    for why in &history.problems {
        eprintln!("{why}");
    }
    if history.runs.is_empty() {
        println!(
            "{}",
            t("Nothing was installed, updated or removed yet", &[])
        );
    }
    for (at, run) in history.runs.iter().enumerate() {
        if at > 0 {
            println!();
        }
        print::strong(&format!("{}: {}", heading(run), run.summary()));
        let packages = run.packages.iter();
        let rows: Vec<Vec<String>> = packages
            .map(|one| vec![one.name.clone(), one.changed()])
            .collect();
        print::columns(2, &rows);
        if let Some(point) = run.point {
            print::aside(2, &back(point));
        }
    }
    ExitCode::SUCCESS
}

pub fn history_json() -> ExitCode {
    let history = History::read();
    let runs: Vec<Value> = history
        .runs
        .iter()
        .map(|run| {
            let packages: Vec<Value> = run
                .packages
                .iter()
                .map(|one| {
                    json!({"name": one.name, "change": one.change.word(),
                        "from": one.from, "to": one.to})
                })
                .collect();
            json!({"date": time::stamp(run.at), "when": time::when(run.at),
                "what": run.what.word(), "label": run.label(), "summary": run.summary(),
                "by": run.by, "failed": run.failed, "point": run.point, "packages": packages})
        })
        .collect();
    print(&json!({"runs": runs, "problems": history.problems}))
}

pub fn notes_lines(history: &History) -> Option<(String, Vec<String>)> {
    let (run, found) = news::last(history)?;
    let mut lines = Vec::new();
    for one in &found {
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.extend(one.lines());
    }
    let title = t("What the update of %s changed", &[&time::date(run.at)]);
    Some((title, lines))
}

pub fn notes() -> ExitCode {
    match notes_lines(&History::read()) {
        Some((title, lines)) => {
            print::strong(&title);
            lines.iter().for_each(|line| print::line(0, line));
        }
        None => println!("{}", t("No update has changed Solanum yet", &[])),
    }
    ExitCode::SUCCESS
}

fn entries(news: &News) -> Value {
    let entries: Vec<Value> = news
        .entries
        .iter()
        .map(|entry| json!({"version": entry.version, "date": entry.date, "lines": entry.lines}))
        .collect();
    json!({"packages": news.names, "from": news.from, "to": news.to, "entries": entries})
}

pub fn notes_json() -> ExitCode {
    let history = History::read();
    let shown = match news::last(&history) {
        Some((run, found)) => {
            let notes: Vec<Value> = found.iter().map(entries).collect();
            json!({"date": time::stamp(run.at), "notes": notes})
        }
        None => json!({"date": null, "notes": []}),
    };
    print(&shown)
}

pub fn restart() -> ExitCode {
    let none = "No restart is needed: everything that was updated is in use";
    let words = restart::read(me()).words();
    print::line(0, &words.unwrap_or_else(|| t(none, &[])));
    ExitCode::SUCCESS
}

pub fn restart_json() -> ExitCode {
    print(&restarts(&restart::read(me())))
}

pub fn restart_later() -> ExitCode {
    match later::write(&restart::read(me()).why) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("solanum-updates: {error}");
            ExitCode::FAILURE
        }
    }
}
