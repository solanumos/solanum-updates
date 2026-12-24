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
use updates_model::{allowed, apps, firmware, looked, mirror, news, pause, system, time};

use crate::act;
use crate::show::{self, me};

const TICK: Duration = Duration::from_millis(400);
const TIMES: [&str; 5] = ["03:00", "06:00", "12:00", "18:00", "22:00"];
const BACK: &str = r#"solanum-restore back "$1"; printf '\n%s ' "$2"; read -r _"#;

#[derive(Default)]
struct Seen {
    waiting: Waiting,
    restart: Restart,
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
        let held = allowed::held();
        let mut seen = self.seen();
        (seen.on, seen.time, seen.mirror, seen.held) = (on, time, mirror, held);
    }

    fn again(&self) {
        let at = {
            let mut seen = self.seen();
            seen.waiting = Waiting::default();
            seen.looks += 1;
            seen.looks
        };
        let system = || (system::planned(), looked::old());
        self.read(at, system, |seen, (read, old)| {
            seen.waiting.system = Some(read);
            seen.waiting.old = old;
        });
        self.read(at, apps::waiting, |seen, read| {
            seen.waiting.apps = Some(read);
        });
        self.read(at, firmware::waiting, |seen, read| {
            seen.waiting.firmware = Some(read);
        });
        self.read(at, || restart::read(me()), |seen, read| seen.restart = read);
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
    ended(screen, done);
    look.again();
}

fn runs(part: Part) -> (&'static str, String) {
    match part {
        Part::Debian | Part::Solanum => ("system", t("Update Debian and Solanum", &[])),
        Part::Apps => ("apps", t("Update the apps", &[])),
        Part::Firmware => ("firmware", t("Update the firmware", &[])),
    }
}

fn part_rows(look: &Look, part: Part) -> Vec<Row> {
    let (word, title) = runs(part);
    let seen = look.seen();
    let Some(Ok(list)) = seen.waiting.part(part) else {
        return vec![Row::note(&part.label(), &show::state(&seen.waiting, part))];
    };
    let again = look.clone();
    let heading = title.clone();
    let start = Row::button(&title, &t("Update", &[]))
        .on_change(move |_, screen| update(&again, screen, word, &heading));
    let state = show::state(&seen.waiting, part);
    if list.is_empty() {
        return vec![Row::note(&part.label(), &state)];
    }
    let mut rows = vec![start, Row::heading(&state)];
    rows.extend(list.iter().map(|one| Row::note(&one.name, &one.change())));
    rows
}

fn open_part(look: &Look, screen: &mut Screen, part: Part) {
    let look = look.clone();
    let page = Page::new(&part.label()).every(TICK);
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
        let title = t("What it changed in Solanum", &[]);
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
    let notes = match &look.seen().history {
        Some(history) => show::notes_lines(history),
        None => return screen.notice(&t("Still looking. Try again in a moment", &[])),
    };
    match notes {
        Some((title, lines)) => {
            let _ = screen.view(&title, &lines);
        }
        None => screen.notice(&t("No update has changed Solanum yet", &[])),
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
    let about = "Security fixes, Solanum and the apps, once a day while the computer is plugged in, after a restore point";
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

fn everything(seen: &Seen) -> String {
    match show::total(&seen.waiting) {
        None => t("Looking", &[]),
        Some(0) if show::unread(&seen.waiting) => t("Not known", &[]),
        Some(0) => match seen.waiting.stale(Part::Debian) {
            Some(old) => old.state(),
            None => t("Nothing waits", &[]),
        },
        Some(count) => waits(count),
    }
}

fn rows(look: &Look) -> Vec<Row> {
    let seen = look.seen();
    let mut rows = Vec::new();
    if let Some(words) = seen.restart.words() {
        let row = match seen.restart.needed() {
            true => Row::button(&t("Restart to finish updating", &[]), &t("Restart", &[]))
                .help(&seen.restart.why.join(" ")),
            false => Row::note(&words, ""),
        };
        let row = row.status(Some(Status::Warn));
        rows.push(row.on_change(move |_, screen| restart_now(screen, &words)));
    }
    let title = t("Update everything", &[]);
    let again = look.clone();
    rows.push(
        Row::button(&title, &t("Update", &[]))
            .detail(&everything(&seen))
            .help(&t(
                "A restore point comes first, so you can go back. The firmware has its own",
                &[],
            ))
            .on_change(move |_, screen| update(&again, screen, "all", &title)),
    );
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
        Row::opens(&t("What the last one changed", &[]))
            .on_change(move |_, screen| open_notes(&notes, screen)),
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
    let about = "What waits, installing it, and what past updates changed";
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
