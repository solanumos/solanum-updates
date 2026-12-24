use std::env;

use solanum_common::events::{self, Kind};
use solanum_common::privilege::Call;
use solanum_common::words::t;
use updates_model::restart;

use crate::work::{Done, Trouble, awake, result, say};
use crate::{apps, firmware, packages};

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

fn ended(done: &[Result<(), Trouble>], uid: u32) -> Done {
    let failed = |one: &Result<(), Trouble>| matches!(one, Err(Trouble::Told | Trouble::Over));
    if done.iter().any(failed) {
        result(&t("Not everything was updated", &[]), &[], "FAIL");
        return Err(Trouble::Told.into());
    }
    let stopped = done.contains(&Err(Trouble::Stopped));
    let early = stopped || done.contains(&Err(Trouble::Declined));
    let restart = restart::read(uid);
    match restart.words() {
        Some(words) => result(&words, &restart.why, "PASS"),
        None if early => {}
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

fn requested(call: &Call) {
    if call.caller.uid != 0 {
        unsafe { env::set_var(CALLER, call.caller.uid.to_string()) };
    }
}

fn system(call: &Call) -> Result<(), Trouble> {
    say(Kind::Rule, &t("Debian and Solanum", &[]));
    told(packages::update(&call.caller))
}

fn flatpaks(call: &Call) -> Result<(), Trouble> {
    say(Kind::Rule, &t("Apps", &[]));
    told(apps::update(&call.caller))
}

pub fn all(call: &Call) -> Done {
    packages::here()?;
    requested(call);
    let _awake = awake();
    let system = system(call);
    let apps = match system {
        Err(Trouble::Declined | Trouble::Stopped | Trouble::Over) => Ok(()),
        _ if events::stopped() => {
            say(Kind::Skip, &t("Stopped, so the apps wait", &[]));
            Err(Trouble::Stopped)
        }
        _ => flatpaks(call),
    };
    ended(&[system, apps], call.caller.uid)
}

pub fn only_system(call: &Call) -> Done {
    packages::here()?;
    requested(call);
    let _awake = awake();
    ended(&[system(call)], call.caller.uid)
}

pub fn only_apps(call: &Call) -> Done {
    packages::here()?;
    let _awake = awake();
    ended(&[flatpaks(call)], call.caller.uid)
}

pub fn only_firmware(_: &Call) -> Done {
    let _awake = awake();
    let restart = match firmware::update() {
        Ok(restart) => restart,
        Err(Trouble::Failed(why)) => {
            say(Kind::Fail, &why);
            result(&t("The firmware wasn't updated", &[]), &[], "FAIL");
            return Err(Trouble::Told.into());
        }
        Err(Trouble::Declined) => return Ok(()),
        Err(trouble) => return Err(trouble.into()),
    };
    let words = match restart {
        true => t("Restart to finish updating the firmware.", &[]),
        false => t("The firmware needs no restart", &[]),
    };
    result(&words, &[], "PASS");
    Ok(())
}
