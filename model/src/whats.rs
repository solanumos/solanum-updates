use std::fs;
use std::path::Path;

use solanum_common::events::clean;
use solanum_common::run::Limit;
use solanum_common::{fs as files, paths};

use crate::history::{Change, History, Package, Run};
use crate::{Pending, version};

pub const PACKAGE: &str = "solanum";
const FOLDER: &str = "/usr/share/solanum/whats-new";
const MOST: u64 = 64 << 10;
const LINES: usize = 40;
const LETTERS: usize = 300;
const LONGEST: usize = 40;
const LIMIT: u64 = 8;
const FETCH: &str = r#"cd "$1" && apt-get -qq download "solanum=$2" &&
dpkg-deb --fsys-tarfile ./*.deb >all.tar && rm ./*.deb || exit 1
tar -xf all.tar --strip-components=5 ./usr/share/solanum/whats-new
rm all.tar"#;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text {
    pub version: String,
    pub lines: Vec<String>,
}

fn sound(name: &str) -> bool {
    let fits = |letter: char| letter.is_ascii_alphanumeric() || ".~+-".contains(letter);
    name.len() <= LONGEST
        && name.starts_with(|first: char| first.is_ascii_digit())
        && name.chars().all(fits)
}

fn cut(line: &str) -> String {
    match line.char_indices().nth(LETTERS) {
        Some((at, _)) => format!("{}…", line[..at].trim_end()),
        None => line.to_string(),
    }
}

fn sentences(text: &str) -> Vec<String> {
    let lines = text.lines().map(|line| cut(clean(line).trim()));
    lines.filter(|line| !line.is_empty()).take(LINES).collect()
}

fn between(folder: &Path, from: &str, to: &str) -> Vec<Text> {
    let names = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut versions: Vec<String> = names
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| sound(name) && version::newer(name, from) && !version::newer(name, to))
        .collect();
    versions.sort_by(|a, b| version::compare(b, a));
    let read = |version: String| {
        let text = files::read_text(&folder.join(&version), MOST).ok()?;
        let lines = sentences(&text);
        (!lines.is_empty()).then_some(Text { version, lines })
    };
    versions.into_iter().filter_map(read).collect()
}

pub fn update(run: &Run) -> Option<&Package> {
    let ours = |one: &&Package| one.name == PACKAGE && one.change == Change::Updated;
    run.packages.iter().find(ours)
}

pub fn last(history: &History) -> Option<(&Run, &Package)> {
    let mut runs = history.runs.iter();
    runs.find_map(|run| Some((run, update(run)?)))
}

pub fn brought(package: &Package) -> Vec<Text> {
    between(Path::new(FOLDER), &package.from, &package.to)
}

pub fn came(history: &History) -> Vec<Text> {
    last(history).map_or(Vec::new(), |(_, package)| brought(package))
}

pub fn comes(from: &str, to: &str) -> Vec<Text> {
    if from.is_empty() || !sound(from) || !sound(to) {
        return Vec::new();
    }
    let all = paths::cache().join("updates/whats-new");
    let kept = all.join(to);
    if !kept.is_dir() {
        let new = all.join("new");
        let _ = fs::remove_dir_all(&all);
        if fs::create_dir_all(&new).is_err() {
            return Vec::new();
        }
        let args = ["-c", FETCH, "sh", &new.to_string_lossy(), to];
        let read = Limit::secs(LIMIT).english().capture("sh", &args);
        if !read.is_ok_and(|output| output.ok()) || fs::rename(&new, &kept).is_err() {
            return Vec::new();
        }
    }
    between(&kept, from, to)
}

pub fn next(solanum: &[Pending]) -> Vec<Text> {
    let next = solanum.iter().find(|one| one.name == PACKAGE);
    next.map_or(Vec::new(), |one| comes(&one.from, &one.to))
}

impl Text {
    pub fn sentences(&self) -> String {
        let whole = |line: &String| match line.ends_with(['.', '!', '?', ':', '…']) {
            true => line.clone(),
            false => format!("{line}."),
        };
        let lines: Vec<String> = self.lines.iter().map(whole).collect();
        lines.join("\n")
    }
}
