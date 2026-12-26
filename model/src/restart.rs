use std::fs;
use std::path::Path;

use solanum_common::run::Limit;
use solanum_common::words::t;

use crate::{kernels, programs};

const TOOL: &str = "/usr/sbin/needrestart";
pub const FIRMWARE: &str = "/run/solanum/updates-firmware";
const REQUIRED: &str = "/run/reboot-required";
const PACKAGES: &str = "/run/reboot-required.pkgs";
const NVIDIA: &str = "/sys/module/nvidia/version";
const DRIVER: &str = "nvidia-driver";
const LIMIT: u64 = 60;
const SAME_VERSION: u32 = 2;
const NEWER_VERSION: u32 = 3;
const OLD_MICROCODE: u32 = 2;
const SHOWN: usize = 3;

#[derive(Clone, Debug, Default)]
struct Asked {
    kernel: Option<u32>,
    running: String,
    expected: String,
    microcode: u32,
}

#[derive(Clone, Debug, Default)]
struct Facts {
    asked: Asked,
    required: bool,
    packages: Vec<String>,
    driver: bool,
    firmware: bool,
    running: String,
    newest: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Restart {
    pub why: Vec<String>,
    pub programs: Vec<String>,
}

fn answers(text: &str) -> Asked {
    let mut asked = Asked::default();
    for line in text.lines() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match name.trim() {
            "NEEDRESTART-KSTA" => asked.kernel = Some(value.parse().unwrap_or(0)),
            "NEEDRESTART-KCUR" => asked.running = value.to_string(),
            "NEEDRESTART-KEXP" => asked.expected = value.to_string(),
            "NEEDRESTART-UCSTA" => asked.microcode = value.parse().unwrap_or(0),
            _ => {}
        }
    }
    asked
}

fn ask() -> Asked {
    let args = ["-b", "-k", "-w", "-r", "l"];
    match Limit::secs(LIMIT).english().capture(TOOL, &args) {
        Ok(output) => answers(&output.text()),
        Err(_) => Asked::default(),
    }
}

fn new_driver() -> bool {
    let loaded = fs::read_to_string(NVIDIA).unwrap_or_default();
    let loaded = loaded.trim();
    if loaded.is_empty() {
        return false;
    }
    let args = ["-W", "-f", "${Version}", DRIVER];
    let asked = Limit::secs(LIMIT).english().capture("dpkg-query", &args);
    let there = asked.map_or(String::new(), |output| output.text());
    let there = there.trim();
    !there.is_empty() && there != loaded && !there.starts_with(&format!("{loaded}-"))
}

fn facts() -> Facts {
    let running = kernels::running();
    let required = Path::new(REQUIRED).exists();
    let packages = match required {
        true => fs::read_to_string(PACKAGES).unwrap_or_default(),
        false => String::new(),
    };
    Facts {
        asked: ask(),
        required,
        packages: packages.lines().map(str::to_string).collect(),
        driver: new_driver(),
        firmware: Path::new(FIRMWARE).exists(),
        newest: kernels::newest(&running).unwrap_or_default(),
        running,
    }
}

fn linux(release: &str) -> String {
    let short = release.split('+').next().unwrap_or(release);
    format!("Linux {short}").trim_end().to_string()
}

fn first<'a>(one: &'a str, other: &'a str) -> &'a str {
    if one.is_empty() { other } else { one }
}

impl Facts {
    fn kernel_known(&self) -> bool {
        self.asked.kernel.is_some_and(|kernel| kernel > 0) || !self.newest.is_empty()
    }

    fn kernel(&self) -> Option<String> {
        let running = first(&self.running, &self.asked.running);
        let newer = |release: &str| t("The newer %s starts when you restart.", &[&linux(release)]);
        match self.asked.kernel {
            Some(SAME_VERSION) => Some(t(
                "An update to %s starts when you restart.",
                &[&linux(running)],
            )),
            Some(NEWER_VERSION) => Some(newer(first(&self.asked.expected, &self.newest))),
            Some(1..) => None,
            _ if self.newest.is_empty() || self.newest == running => None,
            _ => Some(newer(&self.newest)),
        }
    }

    fn named(&self) -> Vec<&str> {
        let known = self.kernel_known();
        let kernel =
            |name: &str| name.starts_with("linux-image-") || name.starts_with("linux-signed-");
        let mut named: Vec<&str> = Vec::new();
        for name in self.packages.iter().map(|name| name.trim()) {
            let skipped = name.is_empty() || (known && kernel(name));
            if !skipped && !named.contains(&name) {
                named.push(name);
            }
        }
        named
    }

    fn why(&self) -> Vec<String> {
        let mut why: Vec<String> = self.kernel().into_iter().collect();
        if self.asked.microcode == OLD_MICROCODE {
            why.push(t(
                "New microcode for the processor loads when you restart.",
                &[],
            ));
        }
        if self.driver {
            why.push(t(
                "NVIDIA's new driver works only once you restart, so restart before you log out.",
                &[],
            ));
        }
        if self.firmware {
            why.push(t("The new firmware is put in when you restart.", &[]));
        }
        let listed = self.packages.iter().any(|name| !name.trim().is_empty());
        match self.named().as_slice() {
            [] if self.required && !listed && why.is_empty() => {
                why.push(t("An update takes effect when you restart.", &[]));
            }
            [] => {}
            [name] => why.push(t("An update to %s takes effect when you restart.", &[name])),
            names => why.push(t(
                "Updates to %s take effect when you restart.",
                &[&spoken(names)],
            )),
        }
        why
    }
}

pub fn spoken(names: &[&str]) -> String {
    let more = names.len().saturating_sub(SHOWN);
    match names {
        [] => String::new(),
        [only] => (*only).to_string(),
        _ if more > 0 => t("%s and %d more", &[&names[..SHOWN].join(", "), &more]),
        [rest @ .., last] => t("%s and %s", &[&rest.join(", "), last]),
    }
}

pub fn read(uid: u32) -> Restart {
    Restart {
        why: facts().why(),
        programs: programs::replaced(uid),
    }
}

impl Restart {
    pub fn needed(&self) -> bool {
        !self.why.is_empty()
    }

    pub fn words(&self) -> Option<String> {
        if self.needed() {
            let start = t("Restart to finish updating.", &[]);
            return Some(format!("{start} {}", self.why.join(" ")));
        }
        let names: Vec<&str> = self.programs.iter().map(String::as_str).collect();
        (!names.is_empty()).then(|| t("Log out to use the new %s.", &[&spoken(&names)]))
    }
}
