mod switches;
mod work;

use std::process::ExitCode;

use solanum_common::privilege::Helper;
use solanum_common::words::{self, t};

const CLOCK: &str = "any|([01][0-9]|2[0-3]):[0-5][0-9]";

fn main() -> ExitCode {
    words::start("solanum-updates");
    Helper::new("updates")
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
        .serve()
}
