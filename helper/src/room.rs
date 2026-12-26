use std::time::Duration;

use solanum_common::events::Kind;
use solanum_common::run::Limit;
use solanum_common::words::t;
use updates_model::kernels;
use updates_model::power;
use updates_model::room::{self, Place};
use updates_model::system::{Planned, bare};

use crate::work::{Trouble, agreed, changed, choose, say};

const LITTLE: u64 = 25;
const ASKING: u64 = 120;
const REMOVING: Duration = Duration::from_secs(30 * 60);
const PURGE: [&str; 9] = [
    "env",
    "SOLANUM_POINT=no",
    "apt-get",
    "-y",
    "-o",
    "Dpkg::Use-Pty=0",
    "-o",
    "DPkg::Lock::Timeout=600",
    "purge",
];

fn asked(program: &str, args: &[&str]) -> String {
    let output = Limit::secs(ASKING).english().capture(program, args);
    output.map_or(String::new(), |output| match output.ok() {
        true => output.text(),
        false => String::new(),
    })
}

fn packages(release: &str) -> Vec<String> {
    let owner = asked("dpkg-query", &["-S", &kernels::image(release)]);
    let Some((image, _)) = owner.lines().find_map(|line| line.split_once(": ")) else {
        return Vec::new();
    };
    if image.contains([' ', ',']) {
        return Vec::new();
    }
    let mut names = vec![bare(image).to_string()];
    let headers = format!("linux-headers-{release}");
    let state = asked("dpkg-query", &["-W", "-f", "${db:Status-Abbrev}", &headers]);
    if state.starts_with("ii") {
        names.push(headers);
    }
    names
}

fn alone(names: &[String]) -> bool {
    let mut args = vec!["-s", "purge"];
    args.extend(names.iter().map(String::as_str));
    let plan = asked("apt-get", &args);
    let gone = plan.lines().filter_map(|line| {
        let rest = line.strip_prefix("Purg ").or(line.strip_prefix("Remv "))?;
        rest.split_whitespace().next().map(bare)
    });
    let gone: Vec<&str> = gone.collect();
    !gone.is_empty()
        && gone
            .iter()
            .all(|name| names.iter().any(|each| each == name))
}

fn cleared(place: &Place) -> Result<(), Trouble> {
    let spare = kernels::spare();
    let names: Vec<String> = spare.iter().flat_map(|release| packages(release)).collect();
    if names.is_empty() || !alone(&names) {
        return Ok(());
    }
    say(Kind::Warn, &place.words());
    let (remove, keep) = (t("Remove them", &[]), t("Keep them", &[]));
    let ask = t("Remove %d old kernels to make room?", &[&spare.len()]);
    if choose(&ask, &[&remove, &keep])? == keep {
        return Ok(());
    }
    let mut args = PURGE.to_vec();
    args.extend(names.iter().map(String::as_str));
    say(Kind::Busy, &t("Removing old kernels", &[]));
    match changed(&args, REMOVING) {
        true => say(Kind::Ok, &t("The old kernels are gone", &[])),
        false => say(Kind::Warn, &t("Removing the old kernels failed", &[])),
    }
    Ok(())
}

pub fn charged() -> Result<(), Trouble> {
    let Some(left) = power::left().filter(|left| *left < LITTLE) else {
        return Ok(());
    };
    let risk = "The battery is at %d %%, and the charger isn't in. If it runs out halfway, packages stay half set up";
    say(Kind::Warn, &t(risk, &[&left]));
    let anyway = t("Update anyway", &[]);
    agreed(&t("Update on this little battery?", &[]), &anyway)
}

pub fn enough(planned: &Planned) -> Result<(), Trouble> {
    let wanted = room::wanted(planned);
    let Some(place) = room::tight(wanted) else {
        return Ok(());
    };
    cleared(&place)?;
    let Some(place) = room::tight(wanted) else {
        return Ok(());
    };
    let risk = t(
        "With less, an update can stop halfway and leave packages half set up",
        &[],
    );
    say(Kind::Warn, &format!("{}. {risk}", place.words()));
    let anyway = t("Update anyway", &[]);
    agreed(&t("Update with less room than it needs?", &[]), &anyway)
}
