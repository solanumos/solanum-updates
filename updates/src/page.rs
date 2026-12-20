use std::process::{Command, ExitCode};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use solanum_common::privilege::Root;
use solanum_common::status::Status;
use solanum_common::tui::{self, Page, Row, Screen};
use solanum_common::words::t;
use updates_model::history::{History, Run};
use updates_model::restart::{self, Restart};
use updates_model::waiting::{Part, Waiting};
use updates_model::{apps, firmware, news, system, time};

use crate::act;
use crate::show::{self, me};

const TICK: Duration = Duration::from_millis(400);
const BACK: &str = r#"solanum-restore back "$1"; printf '\n%s ' "$2"; read -r _"#;

#[derive(Default)]
struct Seen {
    waiting: Waiting,
    restart: Restart,
    history: Option<History>,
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

    fn again(&self) {
        let at = {
            let mut seen = self.seen();
            seen.waiting = Waiting::default();
            seen.looks += 1;
            seen.looks
        };
        self.read(at, system::planned, |seen, read| {
            seen.waiting.system = Some(read);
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

fn follow(screen: &mut Screen, title: &str, root: Root) {
    if let Err(error) = screen.follow_root(title, root) {
        screen.notice(&act::start_failed(&error));
    }
}

fn show(screen: &mut Screen, page: Page) {
    if let Err(error) = screen.open(page) {
        screen.notice(&t("The screen didn't work: %s", &[&error]));
    }
}

fn update(look: &Look, screen: &mut Screen, part: &str, title: &str) {
    follow(screen, title, act::run(part));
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
    let mut rows = vec![start];
    rows.extend(list.iter().map(|one| Row::note(&one.name, &one.change())));
    if list.is_empty() {
        rows = vec![Row::note(&part.label(), &show::state(&seen.waiting, part))];
    }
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
        screen.notice(&t("solanum-restore can't start: %s", &[&error]));
    }
}

fn open_run(screen: &mut Screen, run: &Run) {
    let mut rows = Vec::new();
    if let Some(point) = run.point {
        rows.push(
            Row::button(
                &t("Go back to before this update", &[]),
                &t("Restore point %d", &[&point]),
            )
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
        rows.push(
            Row::button(&title, &t("Read", &[])).on_change(move |_, screen| {
                let _ = screen.view(&title, &lines);
            }),
        );
    }
    let packages = run.packages.iter();
    rows.extend(packages.map(|one| Row::note(&one.name, &one.changed())));
    let page = Page::new(&show::heading(run));
    show(screen, page.fill(move || rows.clone()));
}

fn open_history(look: &Look, screen: &mut Screen) {
    let mut rows = Vec::new();
    if let Some(history) = &look.seen().history {
        if let Some(why) = history.problems.first() {
            screen.notice(why);
        }
        for run in &history.runs {
            let label = format!("{}: {}", show::heading(run), run.summary());
            let run = run.clone();
            let row = Row::button(&label, &t("Open", &[]));
            rows.push(row.on_change(move |_, screen| open_run(screen, &run)));
        }
    }
    if rows.is_empty() {
        let none = "Nothing was installed, updated or removed yet";
        rows.push(Row::note(&t(none, &[]), ""));
    }
    let page = Page::new(&t("Update history", &[]));
    show(screen, page.fill(move || rows.clone()));
}

fn open_notes(look: &Look, screen: &mut Screen) {
    let notes = look.seen().history.as_ref().and_then(show::notes_lines);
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
        if let Err(error) = screen.hand(Command::new("systemctl").arg("reboot")) {
            screen.notice(&t("systemctl can't start: %s", &[&error]));
        }
    }
}

fn part_row(look: &Look, seen: &Seen, part: Part) -> Row {
    let state = show::state(&seen.waiting, part);
    match seen.waiting.part(part) {
        Some(Ok([])) | None => Row::note(&part.label(), &state),
        Some(Err(_)) => Row::note(&part.label(), &state).status(Some(Status::Warn)),
        Some(Ok(_)) => {
            let look = look.clone();
            let label = format!("{}: {state}", part.label());
            Row::button(&label, &t("Look", &[]))
                .on_change(move |_, screen| open_part(&look, screen, part))
        }
    }
}

fn rows(look: &Look) -> Vec<Row> {
    let seen = look.seen();
    let mut rows = Vec::new();
    if let Some(words) = seen.restart.words() {
        let row = match seen.restart.needed() {
            true => Row::button(&t("Restart to finish updating", &[]), &t("Restart", &[])),
            false => Row::note(&words, ""),
        };
        let row = row.help(&words).status(Some(Status::Warn));
        rows.push(row.on_change(move |_, screen| restart_now(screen, &words)));
    }
    let title = t("Update everything", &[]);
    let again = look.clone();
    rows.push(
        Row::button(&title, &t("Update", &[]))
            .help(&t(
                "A restore point is taken first, so you can go back. The firmware has its own.",
                &[],
            ))
            .on_change(move |_, screen| update(&again, screen, "all", &title)),
    );
    rows.extend(Part::ALL.map(|part| part_row(look, &seen, part)));
    let last = seen.history.as_ref().and_then(show::last);
    let last = last.map_or(String::new(), |run| {
        t("Last updated %s", &[&time::when(run.at)])
    });
    let (past, notes) = (look.clone(), look.clone());
    rows.push(
        Row::button(&t("Update history", &[]), &t("Open", &[]))
            .help(&last)
            .on_change(move |_, screen| open_history(&past, screen)),
    );
    rows.push(
        Row::button(&t("What the last update changed", &[]), &t("Read", &[]))
            .on_change(move |_, screen| open_notes(&notes, screen)),
    );
    rows
}

pub fn open() -> ExitCode {
    let look = Look::default();
    look.again();
    let (filled, pressed) = (look.clone(), look);
    let page = Page::new(&t("Updates", &[]))
        .fill(move || rows(&filled))
        .every(TICK)
        .key('r', &t("looks again", &[]), move |_| pressed.again());
    match tui::run(page) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{}", t("The screen didn't work: %s", &[&error]));
            ExitCode::FAILURE
        }
    }
}
