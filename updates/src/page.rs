use std::io;
use std::process::{Command, ExitCode};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use solanum_common::events::Ending;
use solanum_common::print;
use solanum_common::status::Status;
use solanum_common::tui::{self, Page, Row, Screen};
use solanum_common::words::t;
use updates_model::history::{History, Run};
use updates_model::restart::{self, Restart};
use updates_model::schedule::{self, ANY};
use updates_model::waiting::{Part, Waiting, waits};
use updates_model::whats::{self, Text};
use updates_model::{apps, firmware, later, looked, mirror, news, pause, running, system, time};

use crate::act;
use crate::show::{self, me};
use crate::state::{self, Does, Now, State};

const TICK: Duration = Duration::from_millis(400);
const TIMES: [&str; 5] = ["03:00", "06:00", "12:00", "18:00", "22:00"];
const BACK: &str = r#"solanum-restore back "$1"; printf '\n%s ' "$2"; read -r _"#;

#[derive(Default)]
struct Seen {
    now: Option<Now>,
    waiting: Waiting,
    next: Vec<Text>,
    restart: Option<Restart>,
    history: Option<History>,
    on: bool,
    held: Option<String>,
    time: Option<String>,
    mirror: Option<String>,
    looks: u64,
}

#[derive(Clone, Default)]
struct Look(Arc<Mutex<Seen>>);

impl Look {
    fn seen(&self) -> MutexGuard<'_, Seen> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn read<T: 'static>(
        &self,
        at: u64,
        read: impl FnOnce() -> T + Send + 'static,
        keep: impl FnOnce(&mut Seen, T) + Send + 'static,
    ) {
        let look = self.clone();
        thread::spawn(move || {
            let found = read();
            let mut seen = look.seen();
            if seen.looks == at {
                keep(&mut seen, found);
            }
        });
    }

    fn settings(&self) {
        let (on, time, mirror) = (schedule::on(), schedule::time(), mirror::now());
        let now = Now::read();
        let mut seen = self.seen();
        (seen.on, seen.time, seen.mirror) = (on, time, mirror);
        seen.held.clone_from(&now.held);
        seen.now = Some(now);
    }

    fn again(&self) {
        let at = {
            let mut seen = self.seen();
            seen.waiting = Waiting::default();
            seen.restart = None;
            seen.looks += 1;
            seen.looks
        };
        let look = self.clone();
        let system = move || {
            let read = system::planned();
            let solanum = read
                .as_ref()
                .map_or(Vec::new(), |read| read.solanum.clone());
            look.read(
                at,
                move || whats::next(&solanum),
                |seen, next| seen.next = next,
            );
            (read, looked::last())
        };
        self.read(at, system, |seen, (read, last)| {
            seen.waiting.system = Some(read);
            seen.waiting.looked = last;
            seen.waiting.old = looked::old(last);
        });
        self.read(at, apps::waiting, |seen, read| {
            seen.waiting.apps = Some(read);
        });
        self.read(at, firmware::waiting, |seen, read| {
            seen.waiting.firmware = Some(read);
        });
        self.read(
            at,
            || restart::read(me()),
            |seen, read| {
                seen.restart = Some(read);
            },
        );
        self.read(at, History::read, |seen, read| seen.history = Some(read));
    }
}

fn ended(screen: &mut Screen, done: io::Result<Ending>) {
    let notice = match done {
        Ok(ending) => act::not_allowed(&ending),
        Err(error) => Some(act::start_failed(&error)),
    };
    if let Some(notice) = notice {
        screen.told(Status::Fail, &notice);
    }
}

fn show(screen: &mut Screen, page: Page) {
    if let Err(error) = screen.open(page) {
        screen.told(Status::Fail, &t("The page can't be shown: %s", &[&error]));
    }
}

fn update(look: &Look, screen: &mut Screen, part: &str, title: &str) {
    let done = screen.follow_root(title, act::run(part));
    let whole = done.as_ref().is_ok_and(Ending::ok);
    ended(screen, done);
    if whole && part != "look" {
        let restart = restart::read(me());
        if restart.needed() {
            restart_now(screen, &restart.why.join(" "));
        }
    }
    look.settings();
    look.again();
}

fn runs(part: Part) -> (&'static str, String) {
    match part {
        Part::Debian | Part::Solanum => ("system", t("Debian and SolanumOS", &[])),
        Part::Apps => ("apps", part.label()),
        Part::Firmware => ("firmware", part.label()),
    }
}

fn part_rows(look: &Look, part: Part) -> Vec<Row> {
    let seen = look.seen();
    let shown: Vec<Part> = match part {
        Part::Debian | Part::Solanum => vec![Part::Solanum, Part::Debian],
        part => vec![part],
    };
    let count: usize = shown.iter().map(|part| seen.waiting.count(*part)).sum();
    let (word, title) = runs(part);
    if count == 0 {
        return vec![Row::note(&title, &show::state(&seen.waiting, part))];
    }
    let again = look.clone();
    let mut rows = vec![
        Row::button(&waits(count), &t("Update", &[]))
            .on_change(move |_, screen| update(&again, screen, word, &title)),
    ];
    for part in shown {
        let Some(Ok(list)) = seen.waiting.part(part) else {
            continue;
        };
        if !list.is_empty() {
            rows.push(Row::heading(&part.label()));
            rows.extend(list.iter().map(|one| Row::note(&one.name, &one.change())));
        }
    }
    rows
}

fn open_part(look: &Look, screen: &mut Screen, part: Part) {
    let look = look.clone();
    let page = Page::new(&runs(part).1).every(TICK);
    show(screen, page.fill(move || part_rows(&look, part)));
}

fn go_back(screen: &mut Screen, point: u32) {
    let mut command = Command::new("sh");
    let close = t("Press Enter to go back to the page", &[]);
    command.args(["-c", BACK, "sh", &point.to_string(), &close]);
    if let Err(error) = screen.hand(&mut command) {
        screen.told(
            Status::Fail,
            &t("solanum-restore can't start: %s", &[&error]),
        );
    }
}

fn open_run(screen: &mut Screen, run: &Run) {
    let mut rows = Vec::new();
    if let Some(point) = run.point {
        rows.push(
            Row::button(
                &t("Restore the system from before this", &[]),
                &t("Restore", &[]),
            )
            .detail(&t("Restore point %d", &[&point]))
            .help(&t(
                "solanum-restore shows what would change, and asks first",
                &[],
            ))
            .on_change(move |_, screen| go_back(screen, point)),
        );
    }
    let found = news::of(run);
    if found.iter().any(|one| !one.entries.is_empty()) {
        let lines: Vec<String> = found.iter().flat_map(|one| one.lines()).collect();
        let title = t("What it changed in SolanumOS", &[]);
        rows.push(Row::opens(&title).on_change(move |_, screen| {
            let _ = screen.view(&title, &lines);
        }));
    }
    rows.push(Row::heading(&run.summary()));
    let packages = run.packages.iter();
    rows.extend(packages.map(|one| Row::note(&one.name, &one.changed())));
    let page = Page::new(&show::heading(run));
    show(screen, page.fill(move || rows.clone()));
}

fn past_rows(look: &Look) -> Vec<Row> {
    let seen = look.seen();
    let Some(history) = &seen.history else {
        return vec![Row::note(&t("Looking", &[]), "")];
    };
    if history.runs.is_empty() {
        let none = "Nothing was installed, updated or removed yet";
        return vec![Row::note(&t(none, &[]), "")];
    }
    let row = |run: &Run| {
        let what = format!("{}: {}", run.label(), run.summary());
        let run = run.clone();
        let row = Row::opens(&what).detail(&print::when(run.at));
        row.on_change(move |_, screen| open_run(screen, &run))
    };
    history.runs.iter().map(row).collect()
}

fn open_history(look: &Look, screen: &mut Screen) {
    let problem = look.seen().history.as_ref().and_then(|history| {
        let why = history.problems.first();
        why.cloned()
    });
    if let Some(why) = problem {
        screen.told(Status::Warn, &why);
    }
    let look = look.clone();
    let page = Page::new(&t("Past updates", &[])).every(TICK);
    show(screen, page.fill(move || past_rows(&look)));
}

fn open_notes(look: &Look, screen: &mut Screen) {
    let (mut lines, notes) = {
        let seen = look.seen();
        let notes = match &seen.history {
            Some(history) => show::notes_lines(history),
            None => return screen.notice(&t("Still looking. Try again in a moment", &[])),
        };
        (show::told(&seen.next, true), notes)
    };
    if let Some((title, more)) = notes {
        lines.extend([title, String::new()]);
        lines.extend(more);
    }
    match lines.is_empty() {
        true => screen.notice(&t("No update has changed SolanumOS yet", &[])),
        false => {
            let _ = screen.view(&t("What's new", &[]), &lines);
        }
    }
}

fn restart_now(screen: &mut Screen, words: &str) {
    let lines = [
        words,
        &t(
            "Apps close when the computer restarts, so save your work first.",
            &[],
        ),
    ];
    let yes = t("Restart now", &[]);
    if let Ok(true) = screen.confirm(&t("Restart the computer?", &[]), &lines, &yes) {
        let why = match screen.hand(Command::new("systemctl").arg("reboot")) {
            Ok(status) if status.success() => return,
            Ok(_) => t(
                "The computer can't restart now. systemctl reboot in a terminal says why",
                &[],
            ),
            Err(error) => t("systemctl can't start: %s", &[&error]),
        };
        screen.told(Status::Fail, &why);
    }
}

fn set(look: &Look, screen: &mut Screen, verb: &str, value: &str) {
    let done = screen.change(&t("Updates", &[]), act::switch(verb, value));
    ended(screen, done);
    look.settings();
}

fn pairs(list: &[(String, String)]) -> Vec<(&str, &str)> {
    list.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect()
}

fn times(now: &str) -> Vec<(String, String)> {
    let mut all = vec![(ANY.to_string(), t("Any time", &[]))];
    let same = |time: &str| (time.to_string(), time.to_string());
    all.extend(TIMES.map(same));
    if !all.iter().any(|(value, _)| value == now) {
        all.push(same(now));
    }
    all
}

fn pauses() -> Vec<(String, String)> {
    let mut all = vec![("off".to_string(), t("Off", &[]))];
    all.push(("1".to_string(), t("A week", &[])));
    all.extend((2..=pause::LONGEST).map(|weeks| (weeks.to_string(), t("%d weeks", &[&weeks]))));
    all
}

fn switches(look: &Look, seen: &Seen) -> Vec<Row> {
    let change = |verb: &'static str| {
        let look = look.clone();
        move |value: &str, screen: &mut Screen| set(&look, screen, verb, value)
    };
    let time = seen.time.as_deref().unwrap_or(ANY);
    let paused = pause::read();
    let weeks = paused.map_or("off".to_string(), |pause| pause.weeks.to_string());
    let held = match paused {
        Some(pause) => t("Paused until %s", &[&time::date(pause.until)]),
        None => t("Updates you start yourself still run", &[]),
    };
    let about = "Once a day while the computer is plugged in: Debian's security fixes and SolanumOS, after a restore point, and the apps";
    let mut rows = vec![
        Row::toggle(&t("Update automatically", &[]), seen.on)
            .help(&seen.held.clone().unwrap_or_else(|| t(about, &[])))
            .on_change({
                let change = change("auto");
                move |value, screen| change(if value == "yes" { "on" } else { "off" }, screen)
            }),
        Row::choice(&t("Install them at", &[]), &pairs(&times(time)), time)
            .on_change(change("time")),
        Row::choice(&t("Pause them", &[]), &pairs(&pauses()), &weeks)
            .help(&held)
            .on_change(change("pause")),
    ];
    if let Some(address) = &seen.mirror {
        rows.push(
            Row::text(&t("Debian mirror", &[]), address)
                .help(&t("Where Debian's packages come from", &[]))
                .on_change(change("mirror")),
        );
    }
    rows
}

fn part_row(look: &Look, seen: &Seen, part: Part) -> Row {
    let state = show::state(&seen.waiting, part);
    match seen.waiting.part(part) {
        Some(Ok([])) | None => Row::note(&part.label(), &state),
        Some(Err(_)) => Row::note(&part.label(), &state).status(Some(Status::Warn)),
        Some(Ok(_)) => {
            let look = look.clone();
            Row::opens(&part.label())
                .detail(&state)
                .on_change(move |_, screen| open_part(&look, screen, part))
        }
    }
}

fn log_out(screen: &mut Screen) {
    let save = t("Apps close when you log out, so save your work first.", &[]);
    let yes = t("Log out", &[]);
    if let Ok(true) = screen.confirm(&t("Log out?", &[]), &[&save], &yes) {
        if let Err(error) = screen.hand(Command::new("swaymsg").arg("exit")) {
            screen.told(Status::Fail, &t("swaymsg can't start: %s", &[&error]));
        }
    }
}

fn network(screen: &mut Screen) {
    let mut command = Command::new("solanum-settings");
    command.args(["--tui", "open", "network"]);
    if let Err(error) = screen.hand(&mut command) {
        screen.told(Status::Fail, &t("Settings can't start: %s", &[&error]));
    }
}

fn press(look: &Look, screen: &mut Screen, does: Does, state: &State) {
    match does {
        Does::Restart => restart_now(screen, &state.detail),
        Does::LogOut => log_out(screen),
        Does::Network => {
            network(screen);
            look.settings();
        }
        Does::Again | Does::Update => update(look, screen, "all", &t("Update", &[])),
        Does::Firmware => update(look, screen, "firmware", &does.label()),
        Does::Look => update(look, screen, "look", &t("Look for updates", &[])),
        Does::Back => {
            if let Some(point) = state.point {
                go_back(screen, point);
            }
        }
        Does::Later => {
            let why = look.seen().restart.clone().unwrap_or_default().why;
            if let Err(error) = later::write(&why) {
                screen.told(Status::Fail, &error.to_string());
            }
        }
    }
}

fn stands(seen: &Seen) -> Option<State> {
    if let Some(running) = running::now() {
        return Some(state::going(&running));
    }
    let (now, history) = (seen.now.as_ref()?, seen.history.as_ref()?);
    let read = show::COUNTED
        .iter()
        .all(|part| seen.waiting.part(*part).is_some());
    let restart = seen.restart.as_ref().filter(|_| read)?;
    let now = Now {
        running: None,
        ..now.clone()
    };
    Some(state::read(&now, &seen.waiting, history, restart))
}

fn state_rows(look: &Look, seen: &Seen) -> Vec<Row> {
    let Some(state) = stands(seen) else {
        return vec![Row::note(&t("Looking", &[]), "")];
    };
    let Some((first, more)) = state.does.split_first() else {
        let row = Row::note(&state.label, "").status(state.mark);
        return vec![row.help(&state.detail)];
    };
    let button = |label: &str, press_word: &str, does: Does| {
        let (look, state) = (look.clone(), state.clone());
        Row::button(label, press_word)
            .on_change(move |_, screen| press(&look, screen, does, &state))
    };
    let row = button(&state.label, &first.label(), *first);
    let mut rows = vec![row.status(state.mark).help(&state.detail)];
    rows.extend(
        more.iter()
            .map(|does| button(&does.label(), &does.press(), *does)),
    );
    rows
}

fn rows(look: &Look) -> Vec<Row> {
    let seen = look.seen();
    let mut rows = state_rows(look, &seen);
    rows.push(Row::heading(&t("What waits", &[])));
    rows.extend(Part::ALL.map(|part| part_row(look, &seen, part)));
    rows.push(Row::heading(&t("Automatic updates", &[])));
    rows.extend(switches(look, &seen));
    rows.push(Row::heading(&t("History", &[])));
    let (past, notes) = (look.clone(), look.clone());
    rows.push(
        Row::opens(&t("Past updates", &[]))
            .keywords(&["history"])
            .on_change(move |_, screen| open_history(&past, screen)),
    );
    rows.push(
        Row::opens(&t("What's new", &[])).on_change(move |_, screen| open_notes(&notes, screen)),
    );
    rows
}

fn state(look: &Look) -> String {
    let seen = look.seen();
    let last = seen.history.as_ref().and_then(show::last);
    last.map_or(String::new(), |run| {
        t("Last updated %s", &[&time::when(run.at)])
    })
}

pub fn open() -> ExitCode {
    let look = Look::default();
    look.settings();
    look.again();
    let (filled, stated, pressed) = (look.clone(), look.clone(), look);
    let about = "Debian, SolanumOS, your apps and the firmware";
    let page = Page::new(&t("Updates", &[]))
        .about(&t(about, &[]))
        .state(move || state(&stated))
        .fill(move || rows(&filled))
        .every(TICK)
        .key('r', &t("look again", &[]), move |_| pressed.again());
    match tui::run(page) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{}", t("The screen didn't work: %s", &[&error]));
            ExitCode::FAILURE
        }
    }
}
