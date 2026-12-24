use std::ffi::CString;

use solanum_common::run::Limit;
use solanum_common::words::t;

use crate::system::Planned;

const MEGABYTE: u64 = 1_000_000;
const SPARE: u64 = 500;
const ASKING: u64 = 60;
const MOST: usize = 64 << 20;
const PLACES: [(&str, u64); 2] = [("/", 1500), ("/boot", 200)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub path: &'static str,
    pub least: u64,
    pub free: u64,
}

fn free(path: &str) -> Option<u64> {
    let path = CString::new(path).ok()?;
    let mut disk: libc::statvfs = unsafe { std::mem::zeroed() };
    let done = unsafe { libc::statvfs(path.as_ptr(), &mut disk) } == 0;
    (done && disk.f_blocks > 0).then(|| disk.f_bavail * disk.f_frsize / MEGABYTE)
}

pub fn wanted(planned: &Planned) -> u64 {
    let names = planned.debian.iter().chain(&planned.solanum);
    let mut args = vec!["show", "--no-all-versions"];
    args.extend(names.map(|one| one.name.as_str()));
    let asked = Limit::secs(ASKING)
        .most(MOST)
        .english()
        .capture("apt-cache", &args);
    let text = asked.map_or(String::new(), |output| output.text());
    let number = |line: &str, key: &str| line.strip_prefix(key)?.trim().parse::<u64>().ok();
    let bytes = text.lines().filter_map(|line| {
        let packed = number(line, "Size:");
        packed.or_else(|| Some(number(line, "Installed-Size:")?.saturating_mul(1024)))
    });
    bytes.fold(0, u64::saturating_add) / MEGABYTE + SPARE
}

pub fn tight(wanted: u64) -> Option<Place> {
    PLACES.into_iter().find_map(|(path, least)| {
        let least = if path == "/" {
            least.max(wanted)
        } else {
            least
        };
        let free = free(path)?;
        (free < least).then_some(Place { path, least, free })
    })
}

impl Place {
    pub fn words(&self) -> String {
        t(
            "%s has %d MB free, and an update needs %d MB there",
            &[&self.path, &self.free, &self.least],
        )
    }
}
