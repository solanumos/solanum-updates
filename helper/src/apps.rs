use std::time::Duration;

use solanum_common::events::{self, Event, Events, Kind};
use solanum_common::privilege::Caller;
use solanum_common::words::t;
use updates_model::apps::{self, FLATPAK};

use crate::work::{self, Trouble, say, send};
use crate::{note, packages, person};

const LIMIT: Duration = Duration::from_secs(4 * 60 * 60);
const TICK: Duration = Duration::from_millis(200);
const UPDATE: [&str; 4] = [FLATPAK, "update", "--noninteractive", "--assumeyes"];

struct Seen {
    done: u64,
    total: u64,
}

fn named(line: &str) -> Option<&str> {
    let app = line
        .strip_prefix("Updating ")
        .or_else(|| line.strip_prefix("Installing "))?
        .trim();
    match app.split('/').collect::<Vec<_>>()[..] {
        ["app" | "runtime", name, ..] | [name, ..] if name.contains('.') => Some(name),
        _ => None,
    }
}

impl Seen {
    fn heard(&mut self, event: &Event) {
        send(event);
        let Some(name) = named(&event.text) else {
            return;
        };
        note::changing();
        let text = t("Updating %s", &[&name]);
        self.total = self.total.max(self.done + 1);
        send(&Event::progress(&text, self.done, self.total));
        self.done += 1;
    }

    fn finished(&self) {
        if self.done > 0 {
            let text = t("The apps are up to date", &[]);
            send(&Event::progress(&text, self.total, self.total));
        }
    }
}

fn followed(person: Option<&Caller>, whose: &str, total: usize) -> Result<(), Trouble> {
    let mut command = UPDATE.to_vec();
    command.push(whose);
    let line = person::line(person, &command);
    let args: Vec<&str> = line[1..].iter().map(String::as_str).collect();
    let mut started = Events::spawn(&line[0], &args, LIMIT)
        .map_err(|error| t("flatpak can't start: %s", &[&error]))?;
    let mut seen = Seen {
        done: 0,
        total: total as u64,
    };
    loop {
        if events::stopped() {
            started.stop();
        }
        match started.wait(TICK) {
            Some(event) => seen.heard(&event),
            None if started.ended() => break,
            None => {}
        }
    }
    let ending = started.end();
    match (ending.stopped && !ending.timed_out, ending.ok()) {
        (true, _) => {
            say(Kind::Skip, &t("Stopped, so the rest of the apps wait", &[]));
            Err(Trouble::Stopped)
        }
        (false, true) => {
            seen.finished();
            Ok(())
        }
        (false, false) => {
            let why = match ending.errors.is_empty() {
                true => ending.to_string(),
                false => apps::complaint(&ending.errors),
            };
            Err(t("Updating the apps failed: %s", &[&why]).into())
        }
    }
}

fn everyones() -> Result<(), Trouble> {
    say(Kind::Busy, &t("Updating the apps", &[]));
    let total = apps::waiting().map_or(0, |waiting| waiting.len());
    followed(None, "--system", total)
}

fn yours(person: &Caller) -> Result<(), Trouble> {
    say(
        Kind::Busy,
        &t("Updating the apps only %s has", &[&person.name]),
    );
    followed(Some(person), "--user", 0)
}

pub fn update(caller: &Caller) -> Result<(), Trouble> {
    if !apps::here() {
        say(
            Kind::Skip,
            &t("Flatpak isn't installed, so it has no apps to update", &[]),
        );
        return Ok(());
    }
    let _held = work::hold()?;
    packages::here()?;
    let done = everyones();
    if done == Err(Trouble::Stopped) {
        return done;
    }
    if let Some(person) = person::of(caller).filter(|one| apps::yours(&one.home)) {
        yours(person)?;
    }
    done?;
    say(Kind::Ok, &t("The apps are up to date", &[]));
    Ok(())
}
