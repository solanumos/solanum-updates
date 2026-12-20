use std::process::ExitCode;

use serde_json::json;
use solanum_common::words::t;
use updates_model::waiting::{Part, Waiting};
use updates_model::{apps, system};

pub fn bar() -> ExitCode {
    let waiting = Waiting {
        system: Some(system::planned()),
        apps: Some(apps::waiting()),
        firmware: None,
    };
    let parts: Vec<(Part, usize)> = [Part::Debian, Part::Solanum, Part::Apps]
        .into_iter()
        .map(|part| (part, waiting.count(part)))
        .filter(|(_, count)| *count > 0)
        .collect();
    let all: usize = parts.iter().map(|(_, count)| count).sum();
    if all == 0 {
        return ExitCode::SUCCESS;
    }
    let word = t("UPDATES", &[]);
    let tooltip: Vec<String> = parts
        .iter()
        .map(|(part, count)| format!("{}: {}", part.label(), t("%d wait", &[count])))
        .collect();
    println!(
        "{}",
        json!({"text": format!("{word} {all}"), "alt": format!("{word}\n{all}"),
            "class": "waiting", "tooltip": tooltip.join("\n")})
    );
    ExitCode::SUCCESS
}
