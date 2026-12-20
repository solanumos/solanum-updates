use std::io::{self, BufRead, IsTerminal, Write};
use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use solanum_common::events::{self, Ending, Event, Events, Kind};
use solanum_common::privilege::{self, DISMISSED, NOT_ALLOWED, Root};
use solanum_common::words::t;
use updates_model::history::History;
use updates_model::time;

const LIMIT: Duration = Duration::from_secs(10 * 60 * 60);
const TICK: Duration = Duration::from_millis(200);
const INTERRUPTED: u8 = 130;

static ASKED: AtomicBool = AtomicBool::new(false);

extern "C" fn asked(_: libc::c_int) {
    ASKED.store(true, Ordering::SeqCst);
}

fn catch(on: bool) {
    let handler = match on {
        true => asked as extern "C" fn(libc::c_int) as libc::sighandler_t,
        false => libc::SIG_DFL,
    };
    unsafe { libc::signal(libc::SIGINT, handler) };
}

pub fn run(part: &str) -> Root {
    let root = privilege::root("updates").action("run");
    root.verb(part, &[]).within(LIMIT)
}

pub fn switch(verb: &str, value: &str) -> Root {
    privilege::root("updates").verb(verb, &[value])
}

pub fn start_failed(error: &io::Error) -> String {
    t("Can't start updates-helper: %s", &[error])
}

pub fn not_allowed(ending: &Ending) -> Option<String> {
    matches!(ending.code, Some(DISMISSED | NOT_ALLOWED))
        .then(|| t("No administrator allowed it, so nothing changed", &[]))
}

fn code(ending: &Ending) -> ExitCode {
    match ending.code {
        Some(0) if ending.ok() => ExitCode::SUCCESS,
        Some(code @ 1..=255) => ExitCode::from(code as u8),
        _ => ExitCode::FAILURE,
    }
}

struct Plain {
    live: bool,
    moving: bool,
    whole: bool,
}

impl Plain {
    fn line(&mut self, text: &str, aside: bool) {
        if self.moving {
            print!("\r\x1b[K");
            let _ = io::stdout().flush();
            self.moving = false;
        }
        match aside {
            true => eprintln!("{text}"),
            false => println!("{text}"),
        }
    }

    fn heard(&mut self, event: &Event) {
        match event.kind {
            Kind::Log | Kind::Done => {}
            Kind::Progress if self.live && event.total > 0 => {
                let percent = event.done * 100 / event.total;
                print!("\r\x1b[K{percent:>3} %  {}", event.text);
                let _ = io::stdout().flush();
                self.moving = true;
            }
            Kind::Progress => {}
            Kind::Result => {
                self.whole &= event.items.last().is_some_and(|word| word == "PASS");
                self.line(&event.text, false);
            }
            Kind::Warn | Kind::Fail => self.line(&event.text, true),
            _ => self.line(&event.text, false),
        }
    }

    fn asked(&mut self, event: &Event, started: &mut Events) {
        self.line(&event.text, false);
        for (at, item) in event.items.iter().enumerate() {
            self.line(&format!("  {}  {item}", at + 1), false);
        }
        print!("{} ", t("Type a number and press Enter:", &[]));
        let _ = io::stdout().flush();
        let mut line = String::new();
        catch(false);
        let _ = io::stdin().lock().read_line(&mut line);
        catch(true);
        let picked = line.trim().parse::<usize>().ok();
        let picked = picked.and_then(|at| event.items.get(at.checked_sub(1)?));
        match picked {
            Some(item) => {
                let _ = started.answer(item);
            }
            None => started.stop(),
        }
    }

    fn interrupted(&mut self, spoke: bool) {
        self.moving = self.live;
        if spoke {
            let words =
                "Stopping. Packages being changed now are finished first, so leave the computer on";
            self.line(&t(words, &[]), true);
        }
    }
}

fn told(mut started: Events) -> Option<(Ending, bool)> {
    let mut plain = Plain {
        live: io::stdout().is_terminal(),
        moving: false,
        whole: true,
    };
    let mut spoke = false;
    while !started.ended() {
        if ASKED.load(Ordering::SeqCst) {
            plain.interrupted(spoke);
            return None;
        }
        let Some(event) = started.wait(TICK) else {
            continue;
        };
        spoke = true;
        match event.kind.asks() {
            true => plain.asked(&event, &mut started),
            false => plain.heard(&event),
        }
    }
    Some((started.end(), plain.whole))
}

pub fn back(date: &str, relayed: bool) -> ExitCode {
    let history = History::read();
    let point = history
        .runs
        .iter()
        .find(|run| time::stamp(run.at) == date)
        .and_then(|run| run.point);
    let Some(point) = point else {
        let why = t(
            "No update of %s has a restore point to go back to",
            &[&date],
        );
        if relayed {
            events::send(&Event::new(Kind::Fail, &why));
        } else {
            eprintln!("solanum-updates: {why}");
        }
        return ExitCode::FAILURE;
    };
    let mut command = Command::new("solanum-restore");
    command.args(["back", &point.to_string()]);
    if relayed {
        command.arg("--events");
    }
    let error = command.exec();
    let why = t("solanum-restore can't start: %s", &[&error]);
    if relayed {
        events::send(&Event::new(Kind::Fail, &why));
    } else {
        eprintln!("solanum-updates: {why}");
    }
    ExitCode::FAILURE
}

pub fn update(part: &str, relayed: bool) -> ExitCode {
    if !relayed {
        catch(true);
    }
    act(run(part), relayed)
}

pub fn act(root: Root, relayed: bool) -> ExitCode {
    let started = match root.run() {
        Ok(started) => started,
        Err(error) => {
            eprintln!("solanum-updates: {}", start_failed(&error));
            return ExitCode::FAILURE;
        }
    };
    if relayed {
        return match events::relay(started) {
            Ok(()) => ExitCode::SUCCESS,
            Err(ending) => code(&ending),
        };
    }
    let Some((ending, whole)) = told(started) else {
        return ExitCode::from(INTERRUPTED);
    };
    match not_allowed(&ending) {
        Some(why) => eprintln!("{why}"),
        None if !ending.ok() && !ending.errors.trim().is_empty() => {
            eprintln!("{}", ending.errors.trim());
        }
        None => {}
    }
    match ending.ok() && !whole {
        true => ExitCode::FAILURE,
        false => code(&ending),
    }
}
