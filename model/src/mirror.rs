use std::path::{Path, PathBuf};

use solanum_common::fs;
use solanum_common::words::t;

pub const PATTERN: &str = r"https?://[A-Za-z0-9.-]+(:[0-9]{1,5})?(/[A-Za-z0-9._~%+-]+)*/?";
const LIST: &str = "/etc/apt/sources.list";
const FOLDER: &str = "/etc/apt/sources.list.d";
const KEYS: &str = "debian-archive-";
const OTHERS: [&str; 4] = ["", "debian-security", "debian-debug", "debian-ports"];
const MOST: u64 = 1 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub path: PathBuf,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Source {
    address: String,
    suites: Vec<String>,
    key: Option<String>,
    off: bool,
}

pub fn address(text: &str) -> bool {
    let Some(rest) = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"))
    else {
        return false;
    };
    let mut parts = rest.strip_suffix('/').unwrap_or(rest).split('/');
    let place = parts.next().unwrap_or_default();
    let (host, port) = place.split_once(':').unwrap_or((place, "80"));
    let name = |part: &str| {
        let plain = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-';
        !part.is_empty() && !part.starts_with('-') && part.bytes().all(plain)
    };
    let folder = |part: &str| {
        let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"._~%+-".contains(&byte);
        !part.is_empty() && part != "." && part != ".." && part.bytes().all(plain)
    };
    host.split('.').all(name) && port.parse::<u16>().is_ok_and(|port| port > 0) && parts.all(folder)
}

impl Source {
    fn debian(&self) -> bool {
        let path = self.address.trim_end_matches('/');
        let folder = path.rsplit('/').next().unwrap_or_default();
        let apart = |suite: &String| suite.ends_with("-security") || suite.ends_with("-debug");
        if path.starts_with("cdrom:") || OTHERS.contains(&folder) || self.suites.iter().any(apart) {
            return false;
        }
        match &self.key {
            Some(key) => key.contains(KEYS),
            None => folder == "debian",
        }
    }
}

fn stanza(lines: &[&str]) -> Source {
    let mut source = Source::default();
    let mut key = String::new();
    for line in lines.iter().filter(|line| !line.starts_with('#')) {
        let value = match line.split_once(':') {
            Some((name, value)) if !line.starts_with([' ', '\t']) => {
                key = name.trim().to_ascii_lowercase();
                value
            }
            _ => line,
        };
        let mut words = value.split_whitespace().map(str::to_string);
        match key.as_str() {
            "uris" if source.address.is_empty() => {
                source.address = words.next().unwrap_or_default();
            }
            "suites" => source.suites.extend(words),
            "signed-by" => source.key.get_or_insert_default().push_str(value.trim()),
            "enabled" => source.off = value.trim().eq_ignore_ascii_case("no"),
            _ => {}
        }
    }
    source
}

fn moved(lines: &[&str], to: &str) -> Vec<String> {
    let mut kept = Vec::new();
    let mut inside = false;
    for line in lines {
        let more = line.starts_with([' ', '\t']);
        if line.starts_with('#') || (more && !inside) {
            kept.push(line.to_string());
        } else if !more {
            let name = line.split_once(':').map_or("", |(name, _)| name.trim());
            inside = name.eq_ignore_ascii_case("uris");
            kept.push(match inside {
                true => format!("URIs: {to}"),
                false => line.to_string(),
            });
        }
    }
    kept
}

fn one_line(line: &str) -> Option<Source> {
    let rest = line.trim_start();
    let rest = rest
        .strip_prefix("deb-src")
        .or_else(|| rest.strip_prefix("deb"))?;
    let rest = rest.strip_prefix([' ', '\t'])?.trim_start();
    let (options, rest) = match rest.strip_prefix('[') {
        Some(rest) => rest.split_once(']')?,
        None => ("", rest),
    };
    let mut words = rest.split_whitespace();
    let key = options
        .split_whitespace()
        .find_map(|option| option.strip_prefix("signed-by="));
    Some(Source {
        address: words.next()?.to_string(),
        suites: words.next().into_iter().map(str::to_string).collect(),
        key: key.map(str::to_string),
        off: false,
    })
}

fn stanzas(text: &str) -> Vec<Vec<&str>> {
    let mut found: Vec<Vec<&str>> = vec![Vec::new()];
    for line in text.lines() {
        if line.trim().is_empty() {
            found.push(Vec::new());
        } else if let Some(last) = found.last_mut() {
            last.push(line);
        }
    }
    found
}

fn styled(path: &Path) -> bool {
    path.extension().is_some_and(|end| end == "sources")
}

fn sources(path: &Path, text: &str) -> Vec<Source> {
    let all: Vec<Source> = match styled(path) {
        true => stanzas(text).iter().map(|lines| stanza(lines)).collect(),
        false => text.lines().filter_map(one_line).collect(),
    };
    all.into_iter().filter(Source::debian).collect()
}

fn changed(path: &Path, text: &str, to: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    if styled(path) {
        for (at, part) in stanzas(text).iter().enumerate() {
            if at > 0 {
                lines.push(String::new());
            }
            match stanza(part).debian() {
                true => lines.extend(moved(part, to)),
                false => lines.extend(part.iter().map(|line| line.to_string())),
            }
        }
    } else {
        lines.extend(text.lines().map(|line| match one_line(line) {
            Some(source) if source.debian() => line.replacen(&source.address, to, 1),
            _ => line.to_string(),
        }));
    }
    let mut text = lines.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    text
}

fn files() -> Vec<(PathBuf, String)> {
    let folder = std::fs::read_dir(FOLDER).into_iter().flatten().flatten();
    let mut paths: Vec<PathBuf> = folder
        .map(|entry| entry.path())
        .filter(|path| styled(path) || path.extension().is_some_and(|end| end == "list"))
        .collect();
    paths.sort();
    std::iter::once(PathBuf::from(LIST))
        .chain(paths)
        .filter_map(|path| Some((path.clone(), fs::read_text(&path, MOST).ok()?)))
        .collect()
}

fn debian() -> Option<Source> {
    let mut all = files()
        .into_iter()
        .flat_map(|(path, text)| sources(&path, &text));
    all.find(|source| !source.off)
}

pub fn now() -> Option<String> {
    debian().map(|source| source.address)
}

pub fn suite() -> Option<String> {
    debian()?.suites.into_iter().next()
}

pub fn edits(to: &str) -> Result<Vec<Edit>, String> {
    let to = to.trim_end_matches('/');
    let mut any = false;
    let mut edits = Vec::new();
    for (path, before) in files() {
        any |= !sources(&path, &before).is_empty();
        let after = changed(&path, &before, to);
        if after.lines().ne(before.lines()) {
            edits.push(Edit {
                path,
                before,
                after,
            });
        }
    }
    match any {
        true => Ok(edits),
        false => Err(t(
            "No source in /etc/apt is Debian's, so there's no mirror to change",
            &[],
        )),
    }
}
