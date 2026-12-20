mod show;

use std::env;
use std::process::ExitCode;

use solanum_common::log;
use solanum_common::words::{self, t};

const USAGE: &str = "usage: solanum-updates [--tui]
       solanum-updates waiting [--json]
                                    what waits from Debian, Solanum, Flatpak and the firmware";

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
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    if matches!(words.first(), Some(&"waiting")) {
        show::end_with_the_reader();
    }
    match words[..] {
        ["-h" | "--help"] => said(&t(USAGE, &[])),
        ["waiting"] => show::waiting(),
        ["waiting", "--json"] => show::waiting_json(),
        _ => usage(),
    }
}
