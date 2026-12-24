use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use solanum_common::words::t;

const GONE: &str = " (deleted)";
const COMPOSITOR: &str = "sway";
const LISTS: &str = "/var/lib/dpkg/info";
const PACKAGES: [(&str, &str); 8] = [
    ("solanum-desktop", "desktop"),
    ("solanum-bar", "bar"),
    ("solanum-notifications", "notifications"),
    ("solanum-idle", "idle times"),
    ("solanum-settings", "settings"),
    ("solanum-wellbeing", "screen time"),
    ("solanum-network", "network menu"),
    ("solanum-clipboard", "clipboard"),
];
const DESKTOP: [(&str, &str); 21] = [
    ("sway", "desktop"),
    ("waybar", "bar"),
    ("solanum-dock", "dock"),
    ("solanum-edges", "hot corners"),
    ("solanum-wallpaper", "wallpaper"),
    ("swaybg", "wallpaper"),
    ("dunst", "notifications"),
    ("crashes", "crash notices"),
    ("swayidle", "idle times"),
    ("kanshi", "screen layouts"),
    ("wlsunset", "night light"),
    ("password-agent", "password window"),
    ("solanum-settings", "settings"),
    ("solanum-wellbeing", "screen time"),
    ("nm-applet", "network menu"),
    ("pipewire", "sound"),
    ("pipewire-pulse", "sound"),
    ("wireplumber", "sound"),
    ("xdg-desktop-portal", "file chooser"),
    ("xdg-desktop-portal-gtk", "file chooser"),
    ("xdg-desktop-portal-wlr", "screen sharing"),
];

fn running(uid: u32) -> Vec<(PathBuf, String)> {
    let links = fs::read_dir("/proc").into_iter().flatten().flatten();
    links
        .filter(|entry| entry.metadata().is_ok_and(|info| info.uid() == uid))
        .filter_map(|entry| Some((entry.path(), fs::read_link(entry.path().join("exe")).ok()?)))
        .map(|(folder, path)| (folder, path.to_string_lossy().into_owned()))
        .collect()
}

fn started(process: &Path) -> Option<i64> {
    let text = fs::read_to_string(process.join("stat")).ok()?;
    let (_, rest) = text.rsplit_once(')')?;
    let ticks: i64 = rest.split_whitespace().nth(19)?.parse().ok()?;
    let second = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1);
    let system = fs::read_to_string("/proc/stat").ok()?;
    let boot = system
        .lines()
        .find_map(|line| line.strip_prefix("btime "))?;
    Some(boot.trim().parse::<i64>().ok()? + ticks / second)
}

fn session(running: &[(PathBuf, String)]) -> Option<i64> {
    let name = |path: &str| {
        let path = path.strip_suffix(GONE).unwrap_or(path);
        path.rsplit('/').next() == Some(COMPOSITOR)
    };
    let sway = running.iter().filter(|(_, path)| name(path));
    sway.filter_map(|(process, _)| started(process)).max()
}

fn since(session: i64, package: &str) -> bool {
    let list = Path::new(LISTS).join(format!("{package}.list"));
    fs::metadata(list).is_ok_and(|info| info.mtime() > session)
}

pub fn replaced(uid: u32) -> Vec<String> {
    let running = running(uid);
    let old: Vec<String> = running
        .iter()
        .filter_map(|(_, path)| path.strip_suffix(GONE)?.rsplit('/').next())
        .map(str::to_string)
        .collect();
    let programs = DESKTOP
        .into_iter()
        .filter(|(name, _)| old.iter().any(|old| old == name));
    let session = session(&running);
    let packages = PACKAGES
        .into_iter()
        .filter(|(name, _)| session.is_some_and(|session| since(session, name)));
    let mut found: Vec<String> = Vec::new();
    for (_, word) in programs.chain(packages) {
        let word = t(word, &[]);
        if !found.contains(&word) {
            found.push(word);
        }
    }
    found
}
