use std::process::ExitCode;

use serde_json::{Value, json};
use solanum_common::status::Status;
use solanum_common::words::t;
use solanum_common::{lock, print};
use updates_model::history::{Change, History, Package, Run, What};
use updates_model::news::{self, News};
use updates_model::restart::{self, Restart};
use updates_model::waiting::{Part, Waiting, waits};
use updates_model::whats::{self, Text};
use updates_model::{Pending, allowed, firmware, later, pause, schedule, system, time};

use crate::kept;
use crate::state::{self, Now};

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

pub fn counted(waiting: &Waiting) -> usize {
    COUNTED.iter().map(|part| waiting.count(*part)).sum()
}

pub fn unread(waiting: &Waiting) -> Option<String> {
    COUNTED.iter().find_map(|part| match waiting.part(*part) {
        Some(Err(why)) => Some(t("%s couldn't be read: %s", &[&part.label(), &why])),
        _ => None,
    })
}

pub fn mark(status: Status) -> &'static str {
    match status {
        Status::Pass => "pass",
        Status::Warn => "warn",
        Status::Fail => "fail",
        Status::Running => "running",
        Status::NotRun => "not-run",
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
    let history = History::read();
    let restart = restart::read(me());
    let stands = state::read(&Now::read(), &waiting, &history, &restart);
    print::strong(&stands.label);
    if !stands.detail.is_empty() {
        print::line(0, &stands.detail);
    }
    println!();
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
    if let Some(run) = last(&history) {
        print::line(0, &t("Last updated %s", &[&time::when(run.at)]));
    }
    print::line(0, &automatic());
    if counted(&waiting) > 0 {
        let words = "solanum-updates run installs what waits, after a restore point";
        print::line(0, &t(words, &[]));
    }
    let unread = |part: &Part| matches!(waiting.part(*part), Some(Err(_)));
    match Part::ALL.iter().any(unread) {
        true => ExitCode::FAILURE,
        false => ExitCode::SUCCESS,
    }
}

pub fn listed(list: &[Pending]) -> Value {
    let one = |one: &Pending| json!({"name": one.name, "from": one.from, "to": one.to});
    list.iter().map(one).collect()
}

const SHOWN: usize = 4;

fn names(all: &[&str]) -> String {
    let first = all[..all.len().min(SHOWN)].join(", ");
    match all.len().saturating_sub(SHOWN) {
        0 => first,
        more => t("%s and %d more", &[&first, &more]),
    }
}

fn part(id: &str, label: String, list: &[&Pending]) -> Option<Value> {
    if list.is_empty() {
        return None;
    }
    let all: Vec<&str> = list.iter().map(|one| one.name.as_str()).collect();
    let mut detail = names(&all);
    if id == Part::Firmware.word() {
        let apart = t("Started by itself, with the charger in", &[]);
        detail = format!("{detail}. {apart}");
    }
    let count = list.len();
    Some(json!({"id": id, "label": label, "detail": detail, "count": count, "waits": waits(count)}))
}

pub fn parts(waiting: &Waiting) -> Value {
    let read = |part| waiting.part(part).and_then(Result::ok).unwrap_or_default();
    let system: Vec<&Pending> = read(Part::Debian)
        .iter()
        .chain(read(Part::Solanum))
        .collect();
    let apps: Vec<&Pending> = read(Part::Apps).iter().collect();
    let firmware: Vec<&Pending> = read(Part::Firmware).iter().collect();
    let all = [
        part("system", t("Debian and SolanumOS", &[]), &system),
        part("apps", t("Your apps", &[]), &apps),
        part("firmware", t("Firmware", &[]), &firmware),
    ];
    Value::Array(all.into_iter().flatten().collect())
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
    shown["looked"] = json!(waiting.looked.map(time::stamp));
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

pub fn page_json() -> ExitCode {
    print(&kept::page())
}

fn version(text: &Text, state: &str) -> Value {
    json!({"id": text.version, "label": t("SolanumOS %s", &[&text.version]),
        "detail": text.paragraph(), "state": state, "lines": text.lines})
}

pub fn news_json() -> ExitCode {
    let page = kept::page();
    let word = |of: &Value, key: &str| of[key].as_str().unwrap_or_default().to_string();
    let waiting = page["solanum"].as_array().into_iter().flatten();
    let waiting = waiting.map(|one| Pending {
        name: word(one, "name"),
        from: word(one, "from"),
        to: word(one, "to"),
    });
    let next = whats::next(&waiting.collect::<Vec<Pending>>());
    let came = whats::came(&History::read());
    let comes = t("Comes with the next update", &[]);
    let next = next.iter().map(|text| version(text, &comes));
    let came = came.iter().map(|text| version(text, ""));
    print(&json!({"versions": next.chain(came).collect::<Vec<Value>>()}))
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

fn changes(run: &Run, pointed: bool) -> String {
    let mut packages: Vec<&Package> = run.packages.iter().collect();
    packages.sort_by_key(|one| one.change != Change::Updated);
    let all: Vec<&str> = packages.iter().map(|one| one.name.as_str()).collect();
    let mut said = match all.is_empty() {
        true => run.summary(),
        false => format!("{}: {}", run.summary(), names(&all)),
    };
    if pointed && run.point.is_none() && run.what != What::Apps {
        let none = t("No restore point from before it", &[]);
        said = format!("{said}. {none}");
    }
    said
}

pub fn history_json() -> ExitCode {
    let history = History::read();
    let pointed = history.runs.iter().any(|run| run.point.is_some());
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
                "changes": changes(run, pointed),
                "by": run.by, "failed": run.failed, "point": run.point, "packages": packages})
        })
        .collect();
    print(&json!({"runs": runs, "problems": history.problems}))
}

pub fn told(texts: &[Text], next: bool) -> Vec<String> {
    let mut lines = Vec::new();
    for text in texts {
        lines.push(match next {
            true => t(
                "SolanumOS %s, which the next update brings",
                &[&text.version],
            ),
            false => t("SolanumOS %s", &[&text.version]),
        });
        lines.extend(text.lines.iter().map(|line| format!("  {line}")));
        lines.push(String::new());
    }
    lines
}

pub fn notes_lines(history: &History) -> Option<(String, Vec<String>)> {
    let (run, found) = news::last(history)?;
    let mut lines = told(&whats::came(history), false);
    if !lines.is_empty() {
        lines.push(t("Every package", &[]));
    }
    for (at, one) in found.iter().enumerate() {
        if at > 0 {
            lines.push(String::new());
        }
        lines.extend(one.lines());
    }
    let title = t("What the update of %s changed", &[&time::date(run.at)]);
    Some((title, lines))
}

pub fn notes() -> ExitCode {
    let waiting = system::planned().map_or(Vec::new(), |planned| planned.solanum);
    for line in told(&whats::next(&waiting), true) {
        print::line(0, &line);
    }
    match notes_lines(&History::read()) {
        Some((title, lines)) => {
            print::strong(&title);
            lines.iter().for_each(|line| print::line(0, line));
        }
        None => println!("{}", t("No update has changed SolanumOS yet", &[])),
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
            let texts: Vec<Value> = whats::came(&history)
                .iter()
                .map(|text| json!({"version": text.version, "lines": text.lines}))
                .collect();
            json!({"date": time::stamp(run.at), "versions": texts, "notes": notes})
        }
        None => json!({"date": null, "versions": [], "notes": []}),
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
