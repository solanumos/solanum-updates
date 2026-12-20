mod switches;
mod work;

use std::process::ExitCode;

use solanum_common::privilege::Helper;
use solanum_common::words::{self, t};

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
        .serve()
}
