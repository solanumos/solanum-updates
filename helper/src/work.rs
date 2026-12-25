use std::error::Error;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use solanum_common::bus::Bus;
use solanum_common::bus::zbus::zvariant::OwnedFd;
use solanum_common::events::{self, Answer, Ending, Event, Events, Kind};
use solanum_common::lock::{self, Busy, Held};
use solanum_common::log;
use solanum_common::privilege::FAILED;
use solanum_common::run::Limit;
use solanum_common::words::t;

use crate::note;

pub type Done = Result<(), Box<dyn Error>>;

const LIMIT: u64 = 120;
const WAITING: Duration = Duration::from_secs(10 * 60);
const PAUSE: Duration = Duration::from_secs(2);
const UNASKED: [&str; 5] = [
    "LC_ALL=C.UTF-8",
    "LANGUAGE=",
    "DEBIAN_FRONTEND=noninteractive",
    "NEEDRESTART_SUSPEND=1",
    "APT_LISTCHANGES_FRONTEND=none",
];
const LOGIND: &str = "org.freedesktop.login1";
const LOGIND_PATH: &str = "/org/freedesktop/login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";
static AWAKE: Mutex<Option<OwnedFd>> = Mutex::new(None);
const HELD_OFF: &str = "sleep:shutdown:handle-lid-switch";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    Declined,
    Stopped,
    Told,
    Over,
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
            Trouble::Told | Trouble::Over => Box::new(Ending {
                code: Some(FAILED),
                ..Ending::default()
            }),
            Trouble::Declined | Trouble::Stopped => Box::new(Ending {
                stopped: true,
                ..Ending::default()
            }),
        }
    }
}

pub fn send(event: &Event) {
    note::heard(event);
    events::send(event);
}

pub fn say(kind: Kind, text: &str) {
    send(&Event::new(kind, text));
}

pub fn result(words: &str, why: &[String], status: &str) {
    let mut items: Vec<&str> = why.iter().map(String::as_str).collect();
    items.push(status);
    events::send(&Event::new(Kind::Result, words).with(&items));
}

pub fn changed(command: &[&str], limit: Duration) -> bool {
    let _changing = events::hold();
    let mut args = UNASKED.to_vec();
    args.extend(command);
    let done = Events::spawn("env", &args, limit).map(|mut started| {
        started.by_ref().for_each(|event| send(&event));
        started.end()
    });
    done.is_ok_and(|ending| ending.ok())
}

pub fn stopped() -> Trouble {
    result(&t("Stopped, nothing was updated", &[]), &[], "NOT RUN");
    Trouble::Stopped
}

pub fn choose(question: &str, items: &[&str]) -> Result<String, Trouble> {
    let held = hands().take().is_some();
    let answer = events::ask(&Event::new(Kind::Choose, question).with(items));
    if held {
        awake();
    }
    match answer {
        Answer::Given(item) => Ok(item),
        Answer::Stopped => Err(stopped()),
    }
}

pub fn agreed(question: &str, yes: &str) -> Result<(), Trouble> {
    let stop = t("Stop", &[]);
    if choose(question, &[yes, &stop])? == yes {
        return Ok(());
    }
    stopped();
    Err(Trouble::Declined)
}

fn hands() -> MutexGuard<'static, Option<OwnedFd>> {
    AWAKE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn awake() {
    let why = t("Updating this computer", &[]);
    let body = (HELD_OFF, "solanum-updates", why.as_str(), "block");
    let held =
        Bus::system().and_then(|bus| bus.call(LOGIND, LOGIND_PATH, MANAGER, "Inhibit", &body));
    match held {
        Ok(held) => *hands() = Some(held),
        Err(error) => log::warn(format_args!(
            "the computer may sleep while it updates: {error}"
        )),
    }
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
            return Err(stopped());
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
