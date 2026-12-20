mod act;
mod show;

use std::env;
use std::process::ExitCode;

use solanum_common::log;
use solanum_common::words::{self, t};

const USAGE: &str = "usage: solanum-updates [--tui]
       solanum-updates waiting [--json]
                                    what waits from Debian, Solanum, Flatpak and the firmware
       solanum-updates run [system|apps|firmware] [--events]
                                    update everything but the firmware, or one part
       solanum-updates history [--json]
                                    what was installed, updated and removed, and when
       solanum-updates notes [--json]
                                    what the last update of Solanum changed
       solanum-updates restart [--json|later]
                                    whether a restart would finish an update, and why";

pub fn usage() -> ExitCode {
    eprintln!("{}", t(USAGE, &[]));
    ExitCode::from(2)
}

fn said(text: &str) -> ExitCode {
    println!("{text}");
    ExitCode::SUCCESS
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
        ["run"] => act::act(act::run("all"), relayed),
        ["run", part @ ("system" | "apps" | "firmware")] => act::act(act::run(part), relayed),
        _ if relayed => usage(),
        ["-h" | "--help"] => said(&t(USAGE, &[])),
        ["waiting"] => show::waiting(),
        ["waiting", "--json"] => show::waiting_json(),
        ["history"] => show::history(),
        ["history", "--json"] => show::history_json(),
        ["notes"] => show::notes(),
        ["notes", "--json"] => show::notes_json(),
        ["restart"] => show::restart(),
        ["restart", "--json"] => show::restart_json(),
        ["restart", "later"] => show::restart_later(),
        _ => usage(),
    }
}
