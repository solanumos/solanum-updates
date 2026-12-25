use std::fs;
use std::io;
use std::path::Path;

use solanum_common::events::Kind;
use solanum_common::fs as files;
use solanum_common::privilege::Call;
use solanum_common::words::t;
use updates_model::schedule::{self, ANY, TIMER, TIMERS};
use updates_model::{pause, time};

use crate::work::{Done, say, started, systemctl};

pub fn auto(call: &Call) -> Done {
    let on = call.args[0] == "on";
    let mut args = vec![if on { "enable" } else { "disable" }];
    if started() {
        args.push("--now");
    }
    args.push(TIMER);
    systemctl(&args)?;
    say(
        Kind::Ok,
        &match on {
            true => t(
                "Updates install on their own, once a day, while the computer is plugged in",
                &[],
            ),
            false => t("Updates wait until you start them", &[]),
        },
    );
    Ok(())
}

fn keep(path: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    files::install(path, text.as_bytes(), 0o644)
}

fn clear(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    if let Some(folder) = path.parent() {
        let _ = fs::remove_dir(folder);
    }
    Ok(())
}

pub fn time(call: &Call) -> Done {
    let at = call.args[0].as_str();
    for timer in TIMERS {
        let path = schedule::path(timer);
        let done = match at {
            ANY => clear(&path),
            at => keep(&path, &schedule::text(at)),
        };
        done.map_err(|error| t("%s can't be changed: %s", &[&path.display(), &error]))?;
    }
    if started() {
        systemctl(&["daemon-reload"])?;
        systemctl(&["try-restart", TIMERS[0], TIMERS[1]])?;
    }
    say(
        Kind::Ok,
        &match schedule::time() {
            None => t("Updates install at any time of the day", &[]),
            Some(now) if now == at => {
                t("Updates install at %s, or within 15 minutes after", &[&now])
            }
            Some(now) => t(
                "Updates install on their own at %s, while the computer is plugged in",
                &[&now],
            ),
        },
    );
    Ok(())
}

pub fn pause(call: &Call) -> Done {
    let failed = |error: io::Error| t("%s can't be changed: %s", &[&pause::FILE, &error]);
    let words = match call.args[0].parse() {
        Ok(weeks) => {
            let pause = pause::write(weeks).map_err(failed)?;
            let until = time::date(pause.until);
            t("Automatic updates are paused until %s", &[&until])
        }
        Err(_) => {
            pause::clear().map_err(failed)?;
            t("Automatic updates aren't paused", &[])
        }
    };
    say(Kind::Ok, &words);
    Ok(())
}
