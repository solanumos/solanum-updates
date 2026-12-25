use std::fs;
use std::io;
use std::path::PathBuf;
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

use serde_json::json;
use solanum_common::bus::Bus;
use solanum_common::bus::dunst::{Answer, Dunst, Notice, Urgency};
use solanum_common::words::t;
use solanum_common::{fs as files, log, paths, run};
use updates_model::history::{History, What};
use updates_model::waiting::{Part, Waiting, waits};
use updates_model::{allowed, apps, firmware, later, restart, running, system, time, whats};

use crate::due;
use crate::show::me;

const APP: &str = "Updates";
const WAIT: Duration = Duration::from_secs(24 * 60 * 60);
const FRESH: i64 = 14 * time::DAY;
const AGAIN: Duration = Duration::from_secs(5);

pub fn bar() -> ExitCode {
    let waiting = Waiting {
        system: Some(system::planned()),
        apps: Some(apps::waiting()),
        ..Waiting::default()
    };
    let parts: Vec<(Part, usize)> = [Part::Debian, Part::Solanum, Part::Apps]
        .into_iter()
        .map(|part| (part, waiting.count(part)))
        .filter(|(_, count)| *count > 0)
        .collect();
    let all: usize = parts.iter().map(|(_, count)| count).sum();
    if all == 0 {
        return ExitCode::SUCCESS;
    }
    let word = t("UPDATES", &[]);
    let tooltip: Vec<String> = parts
        .iter()
        .map(|(part, count)| format!("{}: {}", part.label(), waits(*count)))
        .collect();
    println!(
        "{}",
        json!({"text": format!("{word} {all}"), "alt": format!("{word}\n{all}"),
            "class": "waiting", "tooltip": tooltip.join("\n")})
    );
    ExitCode::SUCCESS
}

fn marked(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn opened(place: &[&str]) {
    let words = [&["open", "updates"][..], place].concat();
    if let Err(error) = run::detach("solanum-settings", &words) {
        log::warn(format_args!("the Updates page can't be opened: {error}"));
    }
}

fn page() {
    opened(&[]);
}

fn told() -> PathBuf {
    later::folder().join("whats-new-told")
}

fn brought() -> Option<String> {
    let history = History::read();
    let (run, package) = whats::last(&history)?;
    let fresh = time::now() - run.at < FRESH;
    if run.what != What::Automatic || !fresh || whats::brought(package).is_empty() {
        return None;
    }
    let known = fs::read_to_string(told()).unwrap_or_default();
    let new = !known.lines().any(|line| line == package.to);
    new.then(|| package.to.clone())
}

fn news_notice(bus: &Bus, version: &str, programs: &[String]) {
    let mut body = t("It updated by itself. Click to see what's new.", &[]);
    if !programs.is_empty() {
        let out = t("All of it is there once you log out and in again.", &[]);
        body = format!("{body} {out}");
    }
    let title = t("SolanumOS is now %s", &[&marked(version)]);
    let notice = Notice::new(APP, &title, &body)
        .action("default", &t("What's new", &[]))
        .urgency(Urgency::Low);
    match Dunst::new(bus).ask(&notice, WAIT) {
        Ok(answer) => {
            let known = fs::read_to_string(told()).unwrap_or_default();
            kept(keep(told(), &format!("{known}{version}\n")));
            if !programs.is_empty() {
                kept(later::write(programs));
            }
            if matches!(answer, Answer::Clicked(_)) {
                opened(&["new"]);
            }
        }
        Err(error) => log::warn(format_args!("what's new can't be shown: {error}")),
    }
}

fn restarting() {
    let args = ["confirm", "Restart", "systemctl", "reboot"];
    if run::detach("solanum-launcher", &args).is_err() {
        page();
    }
}

fn log_out_notice(bus: &Bus, programs: &[String], words: &str) {
    if programs.is_empty() || later::told_already(programs) {
        return;
    }
    let hint = t("Save your work, then click to log out.", &[]);
    let notice = Notice::new(
        APP,
        &t("SolanumOS was updated", &[]),
        &format!("{words} {hint}"),
    )
    .action("default", &t("Log out", &[]))
    .seconds(0);
    match Dunst::new(bus).ask(&notice, WAIT) {
        Ok(answer) => {
            if let Err(error) = later::write(programs) {
                log::warn(format_args!("that you were told can't be kept: {error}"));
            }
            let args = ["confirm", "Log out", "swaymsg", "exit"];
            if matches!(answer, Answer::Clicked(_))
                && run::detach("solanum-launcher", &args).is_err()
            {
                page();
            }
        }
        Err(error) => log::warn(format_args!("the log out notice can't be shown: {error}")),
    }
}

fn restart_notice(bus: &Bus) {
    let restart = restart::read(me());
    if !restart.needed() {
        if let Some(version) = brought() {
            return news_notice(bus, &version, &restart.programs);
        }
        let words = restart.words().unwrap_or_default();
        return log_out_notice(bus, &restart.programs, &words);
    }
    if later::waits(&restart.why) {
        return;
    }
    let hint = t(
        "Save your work, then click to restart. Close this and it comes back tomorrow.",
        &[],
    );
    let body = format!("{} {hint}", marked(&restart.why.join(" ")));
    let notice = Notice::new(APP, &t("Restart to finish updating", &[]), &body)
        .action("default", &t("Restart", &[]))
        .seconds(0);
    match Dunst::new(bus).ask(&notice, WAIT) {
        Ok(Answer::Clicked(_)) => restarting(),
        Ok(Answer::Closed) => {
            if let Err(error) = later::write(&restart.why) {
                log::warn(format_args!("that you said later can't be kept: {error}"));
            }
        }
        Ok(Answer::Waited) => {}
        Err(error) => log::warn(format_args!("the restart notice can't be shown: {error}")),
    }
}

fn keep(path: PathBuf, text: &str) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    files::install(&path, text.as_bytes(), 0o600)
}

fn kept(done: io::Result<()>) {
    if let Err(error) = done {
        log::warn(format_args!("a notice can't be noted: {error}"));
    }
}

fn first_today(name: &str) -> bool {
    let checked = paths::runtime().join("updates").join(name);
    let today = time::date(time::now());
    if fs::read_to_string(&checked).is_ok_and(|day| day == today) {
        return false;
    }
    kept(keep(checked, &today));
    true
}

fn waiting_notice(bus: &Bus) {
    if !first_today("waiting-checked") {
        return;
    }
    let (seen, words) = due::look();
    kept(keep(due::file(), &seen.text()));
    let Some((title, body)) = words else {
        return;
    };
    let notice = Notice::new(APP, &title, &marked(&body))
        .action("default", &t("See them", &[]))
        .seconds(0);
    let told = due::Seen {
        told: time::now(),
        ..seen
    };
    match Dunst::new(bus).ask(&notice, WAIT) {
        Ok(answer) => {
            kept(keep(due::file(), &told.text()));
            if matches!(answer, Answer::Clicked(_)) {
                page();
            }
        }
        Err(error) => log::warn(format_args!("the updates notice can't be shown: {error}")),
    }
}

fn firmware_notice(bus: &Bus) {
    let checked = paths::runtime().join("updates/firmware-checked");
    let today = time::date(time::now());
    let done = fs::read_to_string(&checked).is_ok_and(|day| day == today);
    if done || !firmware::here() || allowed::metered() {
        return;
    }
    let waiting = match firmware::waiting() {
        Ok(waiting) => waiting,
        Err(why) => return log::warn(format_args!("fwupd can't say what waits: {why}")),
    };
    kept(keep(checked, &today));
    let seen = later::folder().join("firmware-seen");
    let known = fs::read_to_string(&seen).unwrap_or_default();
    let all: Vec<String> = waiting
        .iter()
        .map(|one| format!("{} {}", one.name, one.to))
        .collect();
    if all.iter().all(|one| known.lines().any(|line| line == one)) {
        return;
    }
    let mut body = format!(
        "{}\n{}",
        marked(&all.join("\n")),
        t("Click to see it.", &[])
    );
    if firmware::tpm_unlocks() {
        let words = "The TPM may refuse after the update: have the disk password or the recovery key ready.";
        body = format!("{body}\n{}", t(words, &[]));
    }
    let notice = Notice::new(APP, &t("New firmware waits", &[]), &body)
        .action("default", &t("See it", &[]))
        .seconds(0);
    match Dunst::new(bus).ask(&notice, WAIT) {
        Ok(answer) => {
            kept(keep(seen, &format!("{}\n", all.join("\n"))));
            if matches!(answer, Answer::Clicked(_)) {
                page();
            }
        }
        Err(error) => log::warn(format_args!("the firmware notice can't be shown: {error}")),
    }
}

pub fn notice() -> ExitCode {
    let bus = match Bus::session() {
        Ok(bus) => bus,
        Err(error) => {
            log::error(format_args!("the session bus can't be reached: {error}"));
            return ExitCode::FAILURE;
        }
    };
    while running::changing() {
        thread::sleep(AGAIN);
    }
    thread::scope(|scope| {
        scope.spawn(|| restart_notice(&bus));
        scope.spawn(|| firmware_notice(&bus));
        scope.spawn(|| waiting_notice(&bus));
    });
    ExitCode::SUCCESS
}
