use std::path::Path;

use solanum_common::fs;
use solanum_common::words::t;

use crate::history::{Change, History, Package, Run};
use crate::{ours, time, version};

const DOCS: &str = "/usr/share/doc";
const FILE: &str = "NEWS";
const MOST: u64 = 4 << 20;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub version: String,
    pub date: String,
    pub lines: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct News {
    pub names: Vec<String>,
    pub from: String,
    pub to: String,
    pub entries: Vec<Entry>,
}

fn heading(line: &str) -> Option<Entry> {
    if !line.starts_with(|first: char| first.is_ascii_digit()) {
        return None;
    }
    let mut words = line.split_whitespace();
    Some(Entry {
        version: words.next()?.to_string(),
        date: words.next().unwrap_or_default().to_string(),
        lines: Vec::new(),
    })
}

fn trimmed(mut entry: Entry) -> Entry {
    let start = entry.lines.iter().take_while(|line| line.is_empty());
    entry.lines.drain(..start.count());
    while entry.lines.last().is_some_and(String::is_empty) {
        entry.lines.pop();
    }
    entry
}

fn parse(text: &str) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    for line in text.lines() {
        if let Some(entry) = heading(line) {
            entries.push(entry);
        } else if let Some(entry) = entries.last_mut() {
            let line = line.strip_prefix("  ").unwrap_or(line);
            entry.lines.push(line.trim_end().to_string());
        }
    }
    entries.into_iter().map(trimmed).collect()
}

fn between(package: &Package) -> Vec<Entry> {
    let path = Path::new(DOCS).join(&package.name).join(FILE);
    let text = fs::read_text(&path, MOST).unwrap_or_default();
    let wanted = |entry: &Entry| {
        version::newer(&entry.version, &package.from)
            && !version::newer(&entry.version, &package.to)
    };
    parse(&text).into_iter().filter(wanted).collect()
}

fn brought(run: &Run) -> impl Iterator<Item = &Package> {
    let updated = |one: &&Package| one.change == Change::Updated && ours(&one.name);
    run.packages.iter().filter(updated)
}

pub fn of(run: &Run) -> Vec<News> {
    let mut found: Vec<News> = Vec::new();
    for package in brought(run) {
        let news = News {
            names: vec![package.name.clone()],
            from: package.from.clone(),
            to: package.to.clone(),
            entries: between(package),
        };
        let same = |other: &&mut News| {
            (&other.from, &other.to, &other.entries) == (&news.from, &news.to, &news.entries)
        };
        match found.iter_mut().find(same) {
            Some(other) => other.names.extend(news.names),
            None => found.push(news),
        }
    }
    found
}

pub fn last(history: &History) -> Option<(&Run, Vec<News>)> {
    let run = history
        .runs
        .iter()
        .find(|run| brought(run).next().is_some())?;
    Some((run, of(run)))
}

impl Entry {
    fn heading(&self) -> String {
        match time::parse(&format!("{} 00:00:00", self.date)) {
            Some(at) => format!("{}, {}", self.version, time::date(at)),
            None => self.version.clone(),
        }
    }
}

impl News {
    pub fn lines(&self) -> Vec<String> {
        let names = self.names.join(", ");
        let mut lines = vec![format!("{names}  {} → {}", self.from, self.to)];
        if self.entries.iter().all(|entry| entry.lines.is_empty()) {
            lines.push(format!("  {}", t("It came with no notes", &[])));
            return lines;
        }
        for entry in &self.entries {
            lines.push(format!("  {}", entry.heading()));
            lines.extend(entry.lines.iter().map(|line| match line.as_str() {
                "" => String::new(),
                line => format!("    {line}"),
            }));
        }
        lines
    }
}
