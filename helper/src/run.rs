use std::env;

use solanum_common::events::{self, Event, Kind};
use solanum_common::privilege::Call;
use solanum_common::words::t;
use updates_model::restart;

use crate::packages;
use crate::work::{Done, Trouble, say};

const CALLER: &str = "PKEXEC_UID";

fn told(done: Result<(), Trouble>) -> Result<(), Trouble> {
    match done {
        Err(Trouble::Failed(why)) => {
            say(Kind::Fail, &why);
            Err(Trouble::Told)
        }
        done => done,
    }
}

fn result(words: &str, why: &[String], status: &str) {
    let mut items: Vec<&str> = why.iter().map(String::as_str).collect();
    items.push(status);
    events::send(&Event::new(Kind::Result, words).with(&items));
}

fn ended(done: &[Result<(), Trouble>], uid: u32) -> Done {
    let failed = |one: &Result<(), Trouble>| matches!(one, Err(Trouble::Told | Trouble::Over));
    if done.iter().any(failed) {
        result(&t("Not everything was updated", &[]), &[], "FAIL");
        return Err(Trouble::Told.into());
    }
    let stopped = done.contains(&Err(Trouble::Stopped));
    let restart = restart::read(uid);
    match restart.words() {
        Some(words) => result(&words, &restart.why, "PASS"),
        None if stopped => {}
        None => {
            let words = t("Everything that was updated is in use", &[]);
            result(&words, &[], "PASS");
        }
    }
    match stopped {
        true => Err(Trouble::Stopped.into()),
        false => Ok(()),
    }
}

fn system(call: &Call) -> Result<(), Trouble> {
    if call.caller.uid != 0 {
        unsafe { env::set_var(CALLER, call.caller.uid.to_string()) };
    }
    say(Kind::Rule, &t("Debian and Solanum", &[]));
    told(packages::update(&call.caller))
}

pub fn only_system(call: &Call) -> Done {
    packages::here()?;
    ended(&[system(call)], call.caller.uid)
}
