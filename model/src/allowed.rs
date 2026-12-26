use std::fs;
use std::path::Path;

use solanum_common::bus::Bus;
use solanum_common::bus::network::{NetworkManager, State};
use solanum_common::words::t;

use crate::room::Place;
use crate::{kernels, pause, power, room, schedule, time};

pub const HELD: u8 = 75;
pub const WENT_BACK: &str = "/run/solanum/restore-point";
const MOUNTS: &str = "/proc/self/mountinfo";
const ROUTES: &str = "/proc/net/route";
const MANAGER: &str = "org.freedesktop.NetworkManager";
const MANAGER_PATH: &str = "/org/freedesktop/NetworkManager";
const MANAGER_PROGRAM: &str = "/usr/sbin/NetworkManager";

fn swapped(mounts: &str) -> bool {
    let root = mounts.lines().rev().find_map(|line| {
        let mut fields = line.split(' ').skip(3);
        let (root, target) = (fields.next()?, fields.next()?);
        (target == "/").then_some(root)
    });
    root.is_some_and(|root| root.starts_with("/@-"))
}

pub fn went_back() -> bool {
    Path::new(WENT_BACK).exists() || fs::read_to_string(MOUNTS).is_ok_and(|mounts| swapped(&mounts))
}

pub fn metered() -> bool {
    let metered = Bus::system()
        .and_then(|bus| bus.property::<u32>(MANAGER, MANAGER_PATH, MANAGER, "Metered"));
    match metered {
        Ok(value) => matches!(value, 1 | 3),
        Err(_) => Path::new(MANAGER_PROGRAM).exists(),
    }
}

fn routed() -> bool {
    let routes = fs::read_to_string(ROUTES).unwrap_or_default();
    let mut routes = routes.lines().skip(1);
    routes.any(|line| line.split_whitespace().nth(1) == Some("00000000"))
}

pub fn offline() -> bool {
    if routed() {
        return false;
    }
    let state = Bus::system().and_then(|bus| NetworkManager::new(&bus).state());
    matches!(
        state,
        Ok(State::Asleep | State::Off | State::Disconnecting | State::Local)
    )
}

pub fn held() -> Option<String> {
    if !schedule::on() {
        return None;
    }
    waits().or_else(|| {
        let wait = "Updates wait until the computer is plugged in";
        power::on_battery().then(|| t(wait, &[]))
    })
}

pub fn waits() -> Option<String> {
    if went_back() {
        return Some(t(
            "Updates wait: you restored an earlier point, so restart first",
            &[],
        ));
    }
    if let Some(pause) = pause::read() {
        let until = time::date(pause.until);
        return Some(t("Updates wait: they're paused until %s", &[&until]));
    }
    if metered() {
        return Some(t("Updates wait: this connection is metered", &[]));
    }
    let clears = |place: &Place| place.path == "/boot" && !kernels::spare().is_empty();
    let tight = room::tight(0).filter(|place| !clears(place))?;
    Some(t("Updates wait: %s", &[&tight.words()]))
}
