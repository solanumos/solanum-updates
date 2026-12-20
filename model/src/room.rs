use std::ffi::CString;

use solanum_common::words::t;

const MEGABYTE: u64 = 1_000_000;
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

pub fn tight() -> Option<Place> {
    PLACES.into_iter().find_map(|(path, least)| {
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
