use std::time::Duration;

use solanum_common::apt::Run;
use solanum_common::events::{self, Event, Kind};
use solanum_common::words::t;
use updates_model::time;

use crate::work::{Trouble, say};

const LIMIT: Duration = Duration::from_secs(60 * 60);
const MISSED: &str = "Err:";
const EARLY: &str = "is not valid yet";

pub fn refresh() -> Result<Vec<String>, Trouble> {
    let mut missed: Vec<String> = Vec::new();
    let mut early = false;
    let done = Run::new().update().within(LIMIT).run(
        |event: Event| {
            if event.kind == Kind::Log && event.text.starts_with(MISSED) {
                missed.push(event.text.clone());
            }
            early |= event.text.contains(EARLY);
            match event.kind {
                Kind::Fail => say(Kind::Warn, &event.text),
                Kind::Ok | Kind::Progress if !missed.is_empty() => {}
                _ => events::send(&event),
            }
        },
        events::stopped,
    );
    match done {
        Err(ending) if ending.stopped => return Err(Trouble::Stopped),
        Err(_) if missed.is_empty() => missed.push(String::new()),
        _ => {}
    }
    if !missed.is_empty() {
        say(
            Kind::Warn,
            &t(
                "apt couldn't read every source, so it keeps the lists it has for the rest",
                &[],
            ),
        );
    }
    if early {
        let clock = "This computer's clock may be behind: it says %s. Choose Set the clock now in Settings, then try again";
        say(Kind::Warn, &t(clock, &[&time::when(time::now())]));
    }
    Ok(missed)
}
