use solanum_common::events::Kind;
use solanum_common::privilege::Call;
use solanum_common::words::t;
use updates_model::schedule::TIMER;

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
            true => t("Updates install on their own, once a day", &[]),
            false => t("Updates wait until you start them", &[]),
        },
    );
    Ok(())
}
