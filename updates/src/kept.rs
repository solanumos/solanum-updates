use std::env;
use std::fs::{self, File, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

use serde_json::{Value, json};
use solanum_common::{fs as files, log, paths};
use updates_model::{allowed, failed, later, pause, restart, running, schedule, time};

use crate::sheet;
use crate::state::{self, Now};

const LONGEST: i64 = 10 * 60;
const MOST: u64 = 8 << 20;
const WATCHED: [&str; 14] = [
    "/var/lib/dpkg/status",
    "/var/lib/dpkg/updates",
    "/var/lib/apt/lists",
    "/var/lib/apt/periodic/update-success-stamp",
    "/var/log/apt/history.log",
    "/var/lib/flatpak/.changed",
    "/run/reboot-required",
    "/etc/systemd/system/apt-daily-upgrade.timer.d/solanum.conf",
    restart::FIRMWARE,
    allowed::WENT_BACK,
    failed::ENDED,
    failed::FILE,
    failed::FINISHED,
    pause::FILE,
];

fn folder() -> PathBuf {
    paths::runtime().join("updates")
}

fn changed(path: PathBuf) -> String {
    fs::metadata(path).map_or(String::new(), |info| {
        format!("{}.{}", info.mtime(), info.mtime_nsec())
    })
}

fn sign(now: &Now) -> Value {
    let mut signs: Vec<String> = WATCHED.map(|path| changed(path.into())).into();
    signs.push(changed(later::file()));
    signs.push(schedule::on().to_string());
    signs.push(format!("{} {}", now.offline, now.battery));
    signs.push(now.held.clone().unwrap_or_default());
    signs.push(
        ["LANGUAGE", "LC_ALL", "LANG"]
            .map(|name| env::var(name).unwrap_or_default())
            .join(" "),
    );
    json!(signs)
}

fn alone() -> Option<File> {
    fs::create_dir_all(folder()).ok()?;
    let mut options = OpenOptions::new();
    let file = options
        .write(true)
        .create(true)
        .truncate(false)
        .open(folder().join("page.lock"));
    let file = file.ok()?;
    unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) };
    Some(file)
}

pub fn page() -> Value {
    let _alone = alone();
    let now = Now::read();
    let path = folder().join("page.json");
    let text = files::read_text(&path, MOST).unwrap_or_default();
    let mut kept: Value = serde_json::from_str(&text).unwrap_or_default();
    if let Some(running) = now.running.as_ref().filter(|_| kept["page"].is_object()) {
        kept["page"]["state"] = sheet::told(&state::going(running));
        return kept["page"].take();
    }
    let sign = sign(&now);
    let age = kept["at"].as_i64().map(|at| time::now() - at);
    if kept["sign"] == sign && age.is_some_and(|age| (0..LONGEST).contains(&age)) {
        return kept["page"].take();
    }
    let page = sheet::read(&now);
    if running::now().is_none() {
        let text = json!({"at": time::now(), "sign": sign, "page": page}).to_string();
        if let Err(error) = files::install(&path, text.as_bytes(), 0o600) {
            log::warn(format_args!("what waits can't be kept: {error}"));
        }
    }
    page
}
