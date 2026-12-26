use std::fs;

use solanum_common::apt::Run;

const CRYPTTAB: &str = "/etc/crypttab";
const NAMES: [&str; 22] = [
    "sway",
    "swaybg",
    "swayidle",
    "swaylock",
    "waybar",
    "fuzzel",
    "dunst",
    "kitty",
    "solanum-auth",
    "xdg-desktop-portal-wlr",
    "pipewire",
    "wireplumber",
    "network-manager",
    "sddm",
    "polkitd",
    "pkexec",
    "sudo",
    "snapper",
    "btrfs-progs",
    "linux-image-amd64",
    "dracut",
    "initramfs-tools",
];
const UNLOCKS: [&str; 3] = ["cryptsetup", "cryptsetup-initramfs", "systemd-cryptsetup"];

fn encrypted() -> bool {
    let text = fs::read_to_string(CRYPTTAB).unwrap_or_default();
    text.lines()
        .any(|line| !line.trim_start().starts_with('#') && line.split_whitespace().count() > 1)
}

fn needed(name: &str) -> bool {
    NAMES.contains(&name)
        || name.starts_with("grub-efi")
        || name.starts_with("grub-pc")
        || (UNLOCKS.contains(&name) && encrypted())
}

pub fn kept(removed: &[String]) -> Vec<String> {
    let run = Run::new();
    let ours = |name: &&String| needed(name) || run.protected(name);
    removed.iter().filter(ours).cloned().collect()
}

pub fn lost(removed: &[String]) -> Result<Vec<String>, String> {
    if removed.is_empty() {
        return Ok(Vec::new());
    }
    let plan = Run::new().upgrade().simulate();
    let mut lost = plan.map_err(|error| error.to_string())?.refused;
    lost.extend(removed.iter().filter(|name| needed(name)).cloned());
    lost.sort();
    lost.dedup();
    Ok(lost)
}
