use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use solanum_common::run::Limit;
use solanum_common::words::t;

use crate::time;

const STAMPS: [&str; 2] = [
    "/var/lib/apt/periodic/update-success-stamp",
    "/var/lib/apt/periodic/update-stamp",
];
const LISTS: &str = "/var/lib/apt/lists";
const LONG: i64 = 3 * time::DAY;
const LIMIT: u64 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Old {
    Never,
    Since(i64),
}

fn folder() -> String {
    let asked = ["shell", "LISTS", "Dir::State::lists/d"];
    let said = Limit::secs(LIMIT).english().capture("apt-config", &asked);
    let said = said.map_or(String::new(), |output| output.text());
    let path = said.trim().strip_prefix("LISTS=");
    path.map(|path| path.trim_matches('\'').to_string())
        .filter(|path| !path.is_empty())
        .unwrap_or_else(|| LISTS.to_string())
}

pub fn changed(path: &str) -> Option<i64> {
    fs::metadata(path).ok().map(|info| info.mtime())
}

pub fn old() -> Option<Old> {
    let folder = folder();
    let read = |entry: fs::DirEntry| entry.file_name().to_string_lossy().contains("_Packages");
    let any = fs::read_dir(Path::new(&folder)).is_ok_and(|entries| entries.flatten().any(read));
    if !any {
        return Some(Old::Never);
    }
    let times = STAMPS.into_iter().chain([folder.as_str()]);
    let last = times.filter_map(changed).max()?;
    (time::now() - last > LONG).then_some(Old::Since(last))
}

impl Old {
    pub fn state(self) -> String {
        match self {
            Old::Never => t("Nobody has looked yet", &[]),
            Old::Since(at) => t("Nothing new on %s", &[&time::day(at)]),
        }
    }

    pub fn words(self) -> String {
        match self {
            Old::Never => t(
                "Nobody has looked for updates yet. Update now looks, and installs what waits",
                &[],
            ),
            Old::Since(at) => t(
                "Last looked on %s. Update now looks again, and installs what waits",
                &[&time::day(at)],
            ),
        }
    }
}
