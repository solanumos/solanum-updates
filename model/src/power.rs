use solanum_common::bus::Bus;
use solanum_common::bus::upower::Upower;

fn upower() -> Option<Upower> {
    Bus::system().ok().map(|bus| Upower::new(&bus))
}

pub fn on_battery() -> bool {
    upower().is_some_and(|upower| upower.on_battery().unwrap_or(false))
}

pub fn left() -> Option<u64> {
    let upower = upower()?;
    let battery = upower.display().ok()??;
    let alone = upower.on_battery().unwrap_or(false);
    alone.then(|| battery.percent.round() as u64)
}
