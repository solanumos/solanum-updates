use std::error::Error;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use solanum_common::events::{self, Ending, Event, Kind};
use solanum_common::lock::{self, Busy, Held};
use solanum_common::privilege::FAILED;
use solanum_common::run::Limit;
use solanum_common::words::t;

pub type Done = Result<(), Box<dyn Error>>;

const LIMIT: u64 = 120;
const WAITING: Duration = Duration::from_secs(10 * 60);
const PAUSE: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    Stopped,
    Told,
    Failed(String),
}

impl From<String> for Trouble {
    fn from(why: String) -> Trouble {
        Trouble::Failed(why)
    }
}

impl From<Trouble> for Box<dyn Error> {
    fn from(trouble: Trouble) -> Box<dyn Error> {
        match trouble {
            Trouble::Failed(why) => why.into(),
            Trouble::Told => Box::new(Ending {
                code: Some(FAILED),
                ..Ending::default()
            }),
            Trouble::Stopped => Box::new(Ending {
                stopped: true,
                ..Ending::default()
            }),
        }
    }
}

pub fn say(kind: Kind, text: &str) {
    events::send(&Event::new(kind, text));
}

pub fn hold() -> Result<Held, Trouble> {
    let started = Instant::now();
    let mut said = false;
    loop {
        let holder = match lock::changing("solanum-updates") {
            Ok(held) => {
                if said {
                    say(Kind::Done, "");
                }
                return Ok(held);
            }
            Err(Busy::Held(holder)) => holder,
            Err(busy) => return Err(busy.to_string().into()),
        };
        if !said {
            said = true;
            say(Kind::Busy, &t("Waiting for %s to finish", &[&holder]));
        }
        if events::stopped() {
            return Err(Trouble::Stopped);
        }
        if started.elapsed() >= WAITING {
            let long = "%s went on for 10 minutes, so nothing changed: try again once it ends";
            return Err(t(long, &[&holder]).into());
        }
        thread::sleep(PAUSE);
    }
}

pub fn started() -> bool {
    Path::new("/run/systemd/system").exists()
}

pub fn systemctl(args: &[&str]) -> Result<(), String> {
    let output = Limit::secs(LIMIT)
        .english()
        .capture("systemctl", args)
        .map_err(|error| t("systemctl can't start: %s", &[&error]))?;
    match output.ok() {
        true => Ok(()),
        false => Err(t(
            "systemctl %s didn't work: %s",
            &[&args.join(" "), &output.errors().trim()],
        )),
    }
}
