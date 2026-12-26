mod apps;
mod firmware;
mod lists;
mod mirror;
mod needed;
mod note;
mod packages;
mod person;
mod point;
mod room;
mod run;
mod session;
mod switches;
mod work;

use std::process::ExitCode;
use std::time::Duration;

use solanum_common::privilege::Helper;
use solanum_common::words::{self, t};
use updates_model::mirror::PATTERN;

const LONGEST: Duration = Duration::from_secs(9 * 60 * 60);
const LOOKING: Duration = Duration::from_secs(60 * 60);
const CLOCK: &str = "any|([01][0-9]|2[0-3]):[0-5][0-9]";

fn main() -> ExitCode {
    words::start("solanum-updates");
    Helper::new("updates")
        .verb("all", "", run::all)
        .within(LONGEST)
        .action("run")
        .kept()
        .describe(
            &t("Update this computer", &[]),
            &t("Updating this computer needs an administrator", &[]),
        )
        .verb("look", "", run::look)
        .within(LOOKING)
        .action("run")
        .verb("system", "", run::only_system)
        .within(LONGEST)
        .action("run")
        .verb("apps", "", run::only_apps)
        .within(LONGEST)
        .action("run")
        .verb("firmware", "", run::only_firmware)
        .within(LONGEST)
        .action("run")
        .verb("auto", "on|off", switches::auto)
        .describe(
            &t("Turn automatic updates on or off", &[]),
            &t(
                "Turning automatic updates on or off needs an administrator",
                &[],
            ),
        )
        .verb("time", CLOCK, switches::time)
        .describe(
            &t("Choose when automatic updates install", &[]),
            &t(
                "Choosing when automatic updates install needs an administrator",
                &[],
            ),
        )
        .verb("pause", "off|[1-5]", switches::pause)
        .describe(
            &t("Pause automatic updates", &[]),
            &t("Pausing automatic updates needs an administrator", &[]),
        )
        .verb("mirror", PATTERN, mirror::set)
        .describe(
            &t("Change the mirror Debian's packages come from", &[]),
            &t("Changing Debian's mirror needs an administrator", &[]),
        )
        .serve()
}
