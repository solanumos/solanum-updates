use std::time::Duration;

use solanum_common::apt::Run;
use solanum_common::events::{self, Kind};
use solanum_common::words::t;
use updates_model::{allowed, system};

use crate::lists;
use crate::work::{self, Trouble, changed, say};

const LIMIT: Duration = Duration::from_secs(4 * 60 * 60);
const FINISHING: Duration = Duration::from_secs(30 * 60);
const FINISH: [&str; 5] = [
    "dpkg",
    "--force-confdef",
    "--force-confold",
    "--configure",
    "-a",
];

pub fn here() -> Result<(), Trouble> {
    if allowed::went_back() {
        let first = "You went back to an earlier restore point, so restart before you update";
        say(Kind::Fail, &t(first, &[]));
        return Err(Trouble::Over);
    }
    Ok(())
}

fn finish() {
    if !Run::new().interrupted() {
        return;
    }
    say(Kind::Busy, &t("Finishing what dpkg left undone", &[]));
    match changed(&FINISH, FINISHING) {
        true => say(Kind::Ok, &t("Finished what dpkg left undone", &[])),
        false => say(
            Kind::Warn,
            &t(
                "Finishing what dpkg left undone failed, so apt-get tries anyway",
                &[],
            ),
        ),
    }
}

fn planned(whole: bool) -> Result<bool, Trouble> {
    let planned = system::planned()?;
    if planned.count() == 0 && planned.removed.is_empty() {
        match whole {
            true => say(Kind::Ok, &t("Debian and Solanum are up to date", &[])),
            false => say(Kind::Skip, &t("Nothing waits in the lists apt has", &[])),
        }
        return Ok(false);
    }
    let (debian, solanum) = (planned.debian.len(), planned.solanum.len());
    say(
        Kind::Ok,
        &t(
            "Waiting: %d from Debian, %d from Solanum",
            &[&debian, &solanum],
        ),
    );
    Ok(true)
}

fn upgrade() -> Result<(), Trouble> {
    let run = Run::new().upgrade().within(LIMIT);
    match run.run(|event| events::send(&event), events::stopped) {
        Ok(()) => Ok(()),
        Err(ending) if ending.stopped => Err(Trouble::Stopped),
        Err(_) => Err(Trouble::Told),
    }
}

pub fn update() -> Result<(), Trouble> {
    let _held = work::hold()?;
    here()?;
    finish();
    let whole = lists::refresh()?.is_empty();
    if !planned(whole)? {
        return Ok(());
    }
    upgrade()
}
