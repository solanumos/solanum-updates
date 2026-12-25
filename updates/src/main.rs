mod act;
mod due;
mod kept;
mod page;
mod sheet;
mod show;
mod state;
mod tell;

use std::env;
use std::io;
use std::process::ExitCode;

use solanum_common::words::{self, t};
use solanum_common::{log, print, run, tui};
use updates_model::schedule::{self, ANY};
use updates_model::{allowed, failed, mirror, pause};

const PROGRAM: &str = "solanum-updates";
const HELP: &str = "\
solanum-updates: what waits to be updated, updating it, and what updates changed

Usage: solanum-updates [COMMAND]

  (no command)            open the Updates page in Settings, or in the terminal
  --tui                   open it in this terminal

Look
  waiting                 what waits: Debian, SolanumOS, apps and firmware
  history                 what was installed, updated and removed, and when
  notes                   what's new in SolanumOS, and what its last update changed
  restart                 whether a restart would finish an update, and why

Update
  look                    look for updates, and change nothing
  run                     everything but the firmware, after a restore point
  run PART                only system, apps or firmware
  back DATE               restore the system from before the update of DATE
  back last               the same for one that didn't finish

Updates that come by themselves
  auto [on | off]         whether they do
  time [HH:MM | any]      when they install
  pause [WEEKS | off]     hold them for 1 to 5 weeks
  allowed                 whether one may start now
  unfinished              whether one was cut short and still is
  mirror [ADDRESS]        where Debian's packages come from

For other programs
  --json                  waiting, history, notes, restart, allowed as JSON
  page --json             how it stands and what waits, kept until it changes
  new --json              what's new in SolanumOS, before and after an update
  --events                what a change does as it goes, a line of JSON each";

fn misused(words: &[&str]) -> ExitCode {
    print::misused(PROGRAM, &t(HELP, &[]), words);
    ExitCode::from(2)
}

fn none() -> ExitCode {
    if env::var_os("WAYLAND_DISPLAY").is_some() {
        match run::detach("solanum-settings", &["open", "updates"]) {
            Ok(()) => return ExitCode::SUCCESS,
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                eprintln!("solanum-updates: {error}");
                return ExitCode::FAILURE;
            }
            Err(_) => {}
        }
    }
    match tui::usable() {
        true => page::open(),
        false => misused(&[]),
    }
}

fn refused(why: &str) -> ExitCode {
    eprintln!("solanum-updates: {why}");
    ExitCode::from(2)
}

fn said(text: &str) -> ExitCode {
    println!("{text}");
    ExitCode::SUCCESS
}

fn allowed() -> ExitCode {
    match allowed::waits() {
        Some(why) => {
            println!("{why}");
            ExitCode::from(allowed::HELD)
        }
        None => ExitCode::SUCCESS,
    }
}

fn unfinished() -> ExitCode {
    match failed::unfinished() {
        true => ExitCode::SUCCESS,
        false => ExitCode::FAILURE,
    }
}

fn now(verb: &str) -> ExitCode {
    let value = match verb {
        "auto" => (if schedule::on() { "yes" } else { "no" }).to_string(),
        "time" => schedule::time().unwrap_or_else(|| ANY.to_string()),
        "pause" => pause::read().map_or("off".to_string(), |pause| pause.weeks.to_string()),
        _ => match mirror::now() {
            Some(address) => address,
            None => {
                eprintln!("{}", t("No source in /etc/apt is Debian's", &[]));
                return ExitCode::FAILURE;
            }
        },
    };
    said(&value)
}

fn change(verb: &str, value: &str, relayed: bool) -> ExitCode {
    let weeks = value.parse::<i64>().ok();
    let fine = match verb {
        "auto" => matches!(value, "on" | "off" | "yes" | "no"),
        "time" => value == ANY || schedule::clock(value),
        "pause" => {
            value == "off" || weeks.is_some_and(|weeks| (1..=pause::LONGEST).contains(&weeks))
        }
        _ => mirror::address(value),
    };
    if !fine {
        return refused(&match verb {
            "auto" => t("auto takes on or off, not %s", &[&value]),
            "time" => t("time takes a time such as 03:00, or any, not %s", &[&value]),
            "pause" => t("pause takes 1 to 5 weeks, or off, not %s", &[&value]),
            _ => t(
                "%s isn't a mirror's address, such as https://deb.debian.org/debian",
                &[&value],
            ),
        });
    }
    let value = match value {
        "yes" => "on",
        "no" => "off",
        value => value,
    };
    act::act(act::switch(verb, value), relayed)
}

fn main() -> ExitCode {
    log::start("solanum-updates");
    words::start("solanum-updates");
    let args: Vec<String> = env::args().skip(1).collect();
    let mut words: Vec<&str> = args.iter().map(String::as_str).collect();
    let relayed = words.len() > 1 && words.last() == Some(&"--events");
    if relayed {
        words.pop();
    }
    if matches!(words.first(), Some(&("waiting" | "history" | "notes"))) {
        show::end_with_the_reader();
    }
    match words[..] {
        ["look"] => act::look(relayed),
        ["run"] => act::update("all", relayed),
        ["run", part @ ("system" | "apps" | "firmware")] => act::update(part, relayed),
        ["back", date] => act::back(date, relayed),
        [verb @ ("auto" | "time" | "pause" | "mirror"), value] => change(verb, value, relayed),
        _ if relayed => misused(&words),
        [] => none(),
        ["--tui"] => page::open(),
        ["-h" | "--help"] => {
            print::help(&t(HELP, &[]));
            ExitCode::SUCCESS
        }
        ["waiting"] => show::waiting(),
        ["waiting", "--json"] => show::waiting_json(),
        ["waiting", "--bar"] => tell::bar(),
        ["page", "--json"] => show::page_json(),
        ["new", "--json"] => show::news_json(),
        ["history"] => show::history(),
        ["history", "--json"] => show::history_json(),
        ["notes"] => show::notes(),
        ["notes", "--json"] => show::notes_json(),
        ["restart"] => show::restart(),
        ["restart", "--json"] => show::restart_json(),
        ["restart", "later"] => show::restart_later(),
        [verb @ ("auto" | "time" | "pause" | "mirror")] => now(verb),
        ["allowed"] => allowed(),
        ["allowed", "--json"] => show::held_json(),
        ["unfinished"] => unfinished(),
        ["notice"] => tell::notice(),
        _ => misused(&words),
    }
}
