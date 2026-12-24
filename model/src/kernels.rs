use std::fs;
use std::path::Path;

use crate::version;

const BOOT: &str = "/boot";
const RELEASE: &str = "/proc/sys/kernel/osrelease";

pub fn running() -> String {
    let release = fs::read_to_string(RELEASE).unwrap_or_default();
    release.trim().to_string()
}

pub fn all() -> Vec<String> {
    let kernel = |name: String| {
        let release = name.strip_prefix("vmlinuz-")?;
        let plain = release.starts_with(|first: char| first.is_ascii_digit());
        (plain && !release.contains(".dpkg-")).then(|| release.to_string())
    };
    let mut kernels: Vec<String> = fs::read_dir(BOOT)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok().and_then(kernel))
        .collect();
    kernels.sort_by(|a, b| version::compare(a, b));
    kernels
}

pub fn image(release: &str) -> String {
    format!("{BOOT}/vmlinuz-{release}")
}

pub fn newest(running: &str) -> Option<String> {
    let starts = |release: &String| {
        Path::new(BOOT)
            .join(format!("initrd.img-{release}"))
            .exists()
    };
    let mut kernels = all();
    kernels.retain(starts);
    match kernels.iter().any(|kernel| kernel == running) {
        true => kernels.pop(),
        false => None,
    }
}

pub fn spare() -> Vec<String> {
    let running = running();
    let mut kernels = all();
    if running.is_empty() {
        return Vec::new();
    }
    kernels.truncate(kernels.len().saturating_sub(2));
    kernels.retain(|kernel| *kernel != running);
    kernels
}
