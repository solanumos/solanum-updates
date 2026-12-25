use std::env;
use std::time::Duration;

use solanum_common::apt::Run;
use solanum_common::events::{self, Kind};
use solanum_common::privilege::Caller;
use solanum_common::words::t;
use updates_model::system::{self, Planned};
use updates_model::{allowed, restart};

use crate::session::{self, Session};
use crate::work::{self, Trouble, agreed, changed, say, send};
use crate::{lists, needed, note, point, room};

const LIMIT: Duration = Duration::from_secs(4 * 60 * 60);
const FINISHING: Duration = Duration::from_secs(30 * 60);
const SETTINGS: &str = "APT_CONFIG";
const DOWNLOAD: &str = "/usr/share/solanum/updates/download.conf";
const FINISH: [&str; 5] = [
    "dpkg",
    "--force-confdef",
    "--force-confold",
    "--configure",
    "-a",
];

const MEND: [&str; 12] = [
    "apt-get",
    "-y",
    "-o",
    "Dpkg::Use-Pty=0",
    "-o",
    "DPkg::Lock::Timeout=600",
    "-o",
    "Dpkg::Options::=--force-confdef",
    "-o",
    "Dpkg::Options::=--force-confold",
    "--fix-broken",
    "install",
];

pub fn here() -> Result<(), Trouble> {
    if allowed::went_back() {
        let first = "You restored an earlier point, so restart before you update";
        say(Kind::Fail, &t(first, &[]));
        return Err(Trouble::Over);
    }
    Ok(())
}

fn mended() -> Result<bool, Trouble> {
    lists::refresh()?;
    let Ok(planned) = system::mending() else {
        return Ok(false);
    };
    let lost = needed::kept(&planned.removed);
    if !lost.is_empty() {
        return Err(t(
            "Finishing what dpkg left undone would remove %s, which this computer needs, so nothing was updated. apt-get -s --fix-broken install shows why",
            &[&lost.join(", ")],
        )
        .into());
    }
    if !planned.removed.is_empty() {
        let names: Vec<&str> = planned.removed.iter().map(String::as_str).collect();
        let ask = "Remove %s to finish what dpkg left undone?";
        agreed(&t(ask, &[&restart::spoken(&names)]), &t("Remove", &[]))?;
    }
    say(Kind::Busy, &t("Finishing what dpkg left undone", &[]));
    let mut done = changed(&MEND, FINISHING);
    let damaged = system::damaged();
    if !damaged.is_empty() {
        let unpacked = |names: Vec<&str>| {
            let mut again = MEND.to_vec();
            again.extend(["--no-remove", "--reinstall"]);
            again.extend(names);
            changed(&again, FINISHING)
        };
        let named = damaged.iter().filter_map(|name| name.split('=').next());
        done = unpacked(named.collect()) || unpacked(damaged.iter().map(String::as_str).collect());
    }
    Ok(done && !Run::new().interrupted())
}

fn finish() -> Result<(), Trouble> {
    if !Run::new().interrupted() {
        return Ok(());
    }
    say(Kind::Busy, &t("Finishing what dpkg left undone", &[]));
    if changed(&FINISH, FINISHING) && !Run::new().interrupted() || mended()? {
        say(Kind::Ok, &t("Finished what dpkg left undone", &[]));
        return Ok(());
    }
    if system::planned().is_ok_and(|planned| planned.count() > 0) {
        return Ok(());
    }
    let failed = "Finishing what dpkg left undone failed, so nothing was updated. sudo apt-get --fix-broken install says why";
    say(Kind::Fail, &t(failed, &[]));
    Err(Trouble::Over)
}

fn planned(known: Option<&Planned>, whole: bool) -> Result<Option<Planned>, Trouble> {
    let planned = system::planned()?;
    if known == Some(&planned) {
        return Ok(Some(planned));
    }
    if planned.count() == 0 && planned.removed.is_empty() {
        match whole {
            true => say(Kind::Ok, &t("Debian and SolanumOS are up to date", &[])),
            false => say(Kind::Skip, &t("Nothing waits in the lists apt has", &[])),
        }
        return Ok(None);
    }
    let lost = needed::lost(&planned.removed)?;
    if !lost.is_empty() {
        return Err(t(
            "This update would remove %s, which this computer needs, so nothing was updated. apt-get -s full-upgrade shows why",
            &[&lost.join(", ")],
        )
        .into());
    }
    let (debian, solanum) = (planned.debian.len(), planned.solanum.len());
    say(
        Kind::Ok,
        &t(
            "Waiting: %d from Debian, %d from SolanumOS",
            &[&debian, &solanum],
        ),
    );
    if !planned.removed.is_empty() {
        let names: Vec<&str> = planned.removed.iter().map(String::as_str).collect();
        let names = restart::spoken(&names);
        say(Kind::Warn, &t("This update removes %s", &[&names]));
        agreed(
            &t("Update, and let it remove %s?", &[&names]),
            &t("Update", &[]),
        )?;
    }
    Ok(Some(planned))
}

fn downloaded() -> Result<(), Trouble> {
    unsafe { env::set_var(SETTINGS, DOWNLOAD) };
    let mut why = String::new();
    let later =
        ["Updating every package", "Every package is up to date"].map(|words| t(words, &[]));
    let done = Run::new().upgrade().within(LIMIT).run(
        |event| match event.kind {
            Kind::Fail => why = event.text,
            Kind::Ok => {}
            _ if later.contains(&event.text) => {}
            _ => send(&event),
        },
        events::stopped,
    );
    unsafe { env::remove_var(SETTINGS) };
    match done {
        Ok(()) => Ok(()),
        Err(ending) if ending.stopped => Err(Trouble::Stopped),
        Err(_) => {
            let failed = "The packages couldn't be downloaded, so nothing changed: %s";
            Err(t(failed, &[&why]).into())
        }
    }
}

fn upgrade(caller: &Caller, point: Option<u32>) -> Result<(), Trouble> {
    let before = Session::read(caller);
    if let Some(point) = point {
        point::handed(point);
        note::point(point);
    }
    note::changing();
    let run = Run::new().upgrade().within(LIMIT);
    let done = run.run(|event| send(&event), events::stopped);
    if done.as_ref().is_err_and(|ending| ending.stopped) {
        return Err(Trouble::Stopped);
    }
    session::check(&before, caller, point)?;
    if done.is_ok() {
        return Ok(());
    }
    if let Some(point) = point {
        let back = "Your files are as they were. Restore point %d is from before this update";
        say(Kind::Warn, &t(back, &[&point]));
    }
    Err(Trouble::Told)
}

pub fn update(caller: &Caller) -> Result<(), Trouble> {
    let held = work::hold()?;
    here()?;
    finish()?;
    let whole = lists::refresh()?.is_empty();
    let Some(known) = planned(None, whole)? else {
        return Ok(());
    };
    room::enough(&known)?;
    room::charged()?;
    downloaded()?;
    match point::ready() {
        Ok(None) => {}
        Ok(Some(why)) => {
            say(Kind::Skip, &why);
            return upgrade(caller, None);
        }
        Err(why) => {
            say(Kind::Warn, &why);
            point::without()?;
            return upgrade(caller, None);
        }
    }
    drop(held);
    let point = point::take(known.count())?;
    let _held = work::hold()?;
    here()?;
    match planned(Some(&known), whole)? {
        Some(_) => upgrade(caller, point),
        None => Ok(()),
    }
}
