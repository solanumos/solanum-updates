use std::collections::BTreeMap;

use solanum_common::events::Kind;
use solanum_common::privilege::Caller;
use solanum_common::run::Limit;
use solanum_common::words::t;
use updates_model::kernels;

use crate::person;
use crate::work::{Trouble, say};

const LIMIT: u64 = 60;
const SHOWN: usize = 3;
const MISTAKE: &str = "[ERROR] [sway/config";
const CHECK: &str = r#"folder="$(mktemp -d)" || exit 1
XDG_RUNTIME_DIR="$folder" sway --unsupported-gpu -C -c /usr/share/solanum/desktop/config
code=$?
rm -rf "$folder"
exit "$code""#;
const HEADLESS: [&str; 3] = [
    "WLR_BACKENDS=headless",
    "WLR_RENDERER=pixman",
    "WLR_LIBINPUT_NO_DEVICES=1",
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Session {
    refused: Option<String>,
    unbuilt: Vec<String>,
}

fn refused(caller: &Caller) -> Option<String> {
    if !updates_model::there("sway") {
        return None;
    }
    let mut command = HEADLESS.to_vec();
    command.extend(["sh", "-c", CHECK]);
    let line = person::line(person::of(caller), &command);
    let output = Limit::secs(LIMIT).capture(&line[0], &line[1..]).ok()?;
    let said = output.errors();
    let errors: Vec<&str> = said
        .lines()
        .filter_map(|line| line.split_once(MISTAKE)?.1.split_once("] "))
        .map(|(_, why)| why)
        .filter(|why| !why.starts_with("Error(s) "))
        .take(SHOWN)
        .collect();
    match (errors.is_empty(), output.ok()) {
        (true, true) => None,
        (true, false) => Some(said.trim().to_string()),
        (false, _) => Some(errors.join("; ")),
    }
}

fn unbuilt() -> Vec<String> {
    let all = kernels::all();
    let (Some(newest), true) = (all.last(), updates_model::there("dkms")) else {
        return Vec::new();
    };
    let output = Limit::secs(LIMIT).english().capture("dkms", &["status"]);
    let text = output.map_or(String::new(), |output| output.text());
    let mut modules: BTreeMap<&str, bool> = BTreeMap::new();
    for line in text.lines() {
        let Some((name, rest)) = line.split_once('/') else {
            continue;
        };
        let built = rest.contains(&format!(", {newest},")) && rest.contains(": installed");
        *modules.entry(name).or_default() |= built;
    }
    let missing = modules.into_iter().filter(|(_, built)| !built);
    missing.map(|(name, _)| name.to_string()).collect()
}

impl Session {
    pub fn read(caller: &Caller) -> Session {
        Session {
            refused: refused(caller),
            unbuilt: unbuilt(),
        }
    }

    fn worse(&self, before: &Session) -> Option<String> {
        let sway = self.refused.as_ref().filter(|_| before.refused.is_none());
        if let Some(why) = sway {
            return Some(t(
                "Sway doesn't take its configuration after this update: %s",
                &[why],
            ));
        }
        let mut new = self.unbuilt.clone();
        new.retain(|name| !before.unbuilt.contains(name));
        let newest = kernels::all().pop().unwrap_or_default();
        (!new.is_empty()).then(|| {
            t(
                "These drivers aren't built for the newest kernel, %s: %s. dkms status shows why",
                &[&newest, &new.join(", ")],
            )
        })
    }
}

pub fn check(before: &Session, caller: &Caller, point: Option<u32>) -> Result<(), Trouble> {
    let Some(why) = Session::read(caller).worse(before) else {
        return Ok(());
    };
    say(Kind::Fail, &why);
    let stay = t("Don't log out or restart yet.", &[]);
    let out = match point {
        Some(point) => t(
            "Restore the system from before this update first: point %d",
            &[&point],
        ),
        None => t(
            "Settings, Restore points shows the points you can restore",
            &[],
        ),
    };
    say(Kind::Warn, &format!("{stay} {out}"));
    Err(Trouble::Over)
}
