use std::fs;
use std::os::unix::fs::MetadataExt;

use solanum_common::words::t;

const GONE: &str = " (deleted)";
const DESKTOP: [(&str, &str); 19] = [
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
    ("nm-applet", "network menu"),
    ("pipewire", "sound"),
    ("pipewire-pulse", "sound"),
    ("wireplumber", "sound"),
    ("xdg-desktop-portal", "file chooser"),
    ("xdg-desktop-portal-gtk", "file chooser"),
    ("xdg-desktop-portal-wlr", "screen sharing"),
];

fn running(uid: u32) -> Vec<String> {
    let links = fs::read_dir("/proc").into_iter().flatten().flatten();
    links
        .filter(|entry| entry.metadata().is_ok_and(|info| info.uid() == uid))
        .filter_map(|entry| fs::read_link(entry.path().join("exe")).ok())
        .map(|path| path.to_string_lossy().into_owned())
        .collect()
}

pub fn replaced(uid: u32) -> Vec<String> {
    let old: Vec<String> = running(uid)
        .iter()
        .filter_map(|path| path.strip_suffix(GONE)?.rsplit('/').next())
        .map(str::to_string)
        .collect();
    let mut found: Vec<String> = Vec::new();
    for (name, word) in DESKTOP {
        let word = t(word, &[]);
        if old.iter().any(|old| old == name) && !found.contains(&word) {
            found.push(word);
        }
    }
    found
}
