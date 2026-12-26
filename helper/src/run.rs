use std::env;

use solanum_common::events::{self, Kind};
use solanum_common::privilege::Call;
use solanum_common::words::t;
use updates_model::failed::Failed;
use updates_model::restart;

use crate::work::{Done, Trouble, awake, result, say};
use crate::{apps, firmware, lists, note, packages, work};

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

fn outcome(failed: &Failed) -> String {
    match (failed.changed, failed.point) {
        (false, _) => t("Nothing was changed. You can try again", &[]),
        (true, Some(_)) => t(
            "The update didn't finish. Try again, or restore the system from before it",
            &[],
        ),
        (true, None) => t("The update didn't finish. Try again", &[]),
    }
}

fn restarts(words: &str, why: &[String]) {
    say(Kind::Rule, &t("To finish", &[]));
    result(words, why, "WARN");
}

fn ended(done: &[Result<(), Trouble>], uid: u32) -> Done {
    let failed = |one: &Result<(), Trouble>| matches!(one, Err(Trouble::Told | Trouble::Over));
    if done.iter().any(failed) {
        let failed = note::failed();
        note::ended(Some(&failed), false);
        result(&outcome(&failed), &[], "FAIL");
        return Err(Trouble::Told.into());
    }
    let stopped = done.contains(&Err(Trouble::Stopped));
    let early = stopped || done.contains(&Err(Trouble::Declined));
    note::ended(None, !early);
    let restart = restart::read(uid);
    match restart.words() {
        Some(words) => restarts(&words, &restart.why),
        None if early => {}
        None => {
            say(Kind::Rule, &t("Done", &[]));
            result(&t("No restart is needed", &[]), &[], "PASS");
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
    say(Kind::Rule, &t("Debian and SolanumOS", &[]));
    told(packages::update(&call.caller))
}

fn flatpaks(call: &Call) -> Result<(), Trouble> {
    say(Kind::Rule, &t("Apps", &[]));
    told(apps::update(&call.caller))
}

pub fn look(_: &Call) -> Done {
    packages::here()?;
    let held = work::hold()?;
    let missed = lists::refresh();
    drop(held);
    note::ended(None, false);
    if missed?.is_empty() {
        return Ok(());
    }
    let words = "Not every source answered. Look again when you're connected";
    result(&t(words, &[]), &[], "WARN");
    Ok(())
}

pub fn all(call: &Call) -> Done {
    packages::here()?;
    requested(call);
    awake();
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
    awake();
    ended(&[system(call)], call.caller.uid)
}

pub fn only_apps(call: &Call) -> Done {
    packages::here()?;
    awake();
    ended(&[flatpaks(call)], call.caller.uid)
}

pub fn only_firmware(_: &Call) -> Done {
    awake();
    let done = firmware::update();
    note::ended(None, false);
    let restart = match done {
        Ok(restart) => restart,
        Err(Trouble::Failed(why)) => {
            say(Kind::Fail, &why);
            result(&t("The firmware wasn't updated", &[]), &[], "FAIL");
            return Err(Trouble::Told.into());
        }
        Err(Trouble::Declined) => return Ok(()),
        Err(trouble) => return Err(trouble.into()),
    };
    match restart {
        true => {
            note::firmware();
            restarts(&t("Restart to finish updating the firmware.", &[]), &[]);
        }
        false => result(&t("The firmware needs no restart", &[]), &[], "PASS"),
    }
    Ok(())
}
