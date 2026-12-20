mod act;
mod page;
mod show;
mod tell;

use std::env;
use std::io;
use std::process::ExitCode;

use solanum_common::words::{self, t};
use solanum_common::{log, run, tui};
use updates_model::schedule::{self, ANY};
use updates_model::{allowed, mirror, pause};

const USAGE: &str = "usage: solanum-updates [--tui]
       solanum-updates waiting [--json|--bar]
                                    what waits from Debian, Solanum, Flatpak and the firmware
       solanum-updates run [system|apps|firmware] [--events]
                                    update everything but the firmware, or one part
       solanum-updates history [--json]
                                    what was installed, updated and removed, and when
       solanum-updates back DATE [--events]
                                    go back to the restore point taken before that update
       solanum-updates notes [--json]
                                    what the last update of Solanum changed
       solanum-updates restart [--json|later]
                                    whether a restart would finish an update, and why
       solanum-updates auto [on|off] [--events]
       solanum-updates time [HH:MM|any] [--events]
                                    updates that install on their own, and when
       solanum-updates pause [WEEKS|off] [--events]
                                    hold them for 1 to 5 weeks
       solanum-updates mirror [URL] [--events]
                                    where Debian's packages come from
       solanum-updates allowed      whether an automatic update may start now";

pub fn usage() -> ExitCode {
    eprintln!("{}", t(USAGE, &[]));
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
        false => usage(),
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
        ["run"] => act::update("all", relayed),
        ["run", part @ ("system" | "apps" | "firmware")] => act::update(part, relayed),
        ["back", date] => act::back(date, relayed),
        [verb @ ("auto" | "time" | "pause" | "mirror"), value] => change(verb, value, relayed),
        _ if relayed => usage(),
        [] => none(),
        ["--tui"] => page::open(),
        ["-h" | "--help"] => said(&t(USAGE, &[])),
        ["waiting"] => show::waiting(),
        ["waiting", "--json"] => show::waiting_json(),
        ["waiting", "--bar"] => tell::bar(),
        ["history"] => show::history(),
        ["history", "--json"] => show::history_json(),
        ["notes"] => show::notes(),
        ["notes", "--json"] => show::notes_json(),
        ["restart"] => show::restart(),
        ["restart", "--json"] => show::restart_json(),
        ["restart", "later"] => show::restart_later(),
        [verb @ ("auto" | "time" | "pause" | "mirror")] => now(verb),
        ["allowed"] => allowed(),
        ["notice"] => tell::notice(),
        _ => usage(),
    }
}
