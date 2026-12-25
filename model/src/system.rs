use solanum_common::run::Limit;
use solanum_common::words::t;

use crate::{Pending, ours};

const LIMIT: u64 = 120;
const MOST: usize = 16 << 20;
const STATES: &str =
    "${db:Status-Eflag} ${db:Status-Want} ${db:Status-Status} ${binary:Package}=${Version}\n";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Planned {
    pub debian: Vec<Pending>,
    pub solanum: Vec<Pending>,
    pub removed: Vec<String>,
}

impl Planned {
    pub fn count(&self) -> usize {
        self.debian.len() + self.solanum.len()
    }
}

pub fn bare(name: &str) -> &str {
    name.split_once(':').map_or(name, |(bare, _)| bare)
}

pub fn complaint(errors: &str) -> String {
    let said = errors.lines().rev().find_map(|line| {
        line.strip_prefix("E:")
            .or_else(|| line.strip_prefix("Error:"))
    });
    said.unwrap_or(errors).trim().to_string()
}

fn installed(line: &str) -> Option<Pending> {
    let (name, rest) = line.strip_prefix("Inst ")?.split_once(' ')?;
    let (from, rest) = match rest.strip_prefix('[') {
        Some(rest) => rest.split_once("] ")?,
        None => ("", rest),
    };
    let to = rest.strip_prefix('(')?.split([' ', ')']).next()?;
    Some(Pending {
        name: bare(name).to_string(),
        from: from.to_string(),
        to: to.to_string(),
    })
}

fn read(text: &str) -> Planned {
    let mut planned = Planned::default();
    for line in text.lines() {
        if let Some(name) = line.strip_prefix("Remv ") {
            let name = name.split(' ').next().unwrap_or(name);
            planned.removed.push(bare(name).to_string());
        } else if let Some(item) = installed(line) {
            match ours(&item.name) {
                true => planned.solanum.push(item),
                false => planned.debian.push(item),
            }
        }
    }
    for part in [&mut planned.debian, &mut planned.solanum] {
        part.sort_by(|a, b| a.name.cmp(&b.name));
        part.dedup();
    }
    planned.removed.sort();
    planned.removed.dedup();
    planned
}

pub fn planned() -> Result<Planned, String> {
    plan(&["-s", "full-upgrade"])
}

pub fn mending() -> Result<Planned, String> {
    plan(&["-s", "--fix-broken", "install"])
}

pub fn damaged() -> Vec<String> {
    let asked = Limit::secs(LIMIT)
        .most(MOST)
        .english()
        .capture("dpkg-query", &["-W", "-f", STATES]);
    let known = asked.map(|output| output.text()).unwrap_or_default();
    let names = known.lines().filter_map(|line| {
        let mut words = line.split_whitespace();
        let (flag, wanted, state) = (words.next()?, words.next()?, words.next()?);
        let broken = flag == "reinstreq" || state == "half-installed";
        words
            .next()
            .filter(|_| broken && matches!(wanted, "install" | "hold"))
    });
    names
        .map(|name| name.trim_end_matches('=').to_string())
        .collect()
}

fn plan(args: &[&str]) -> Result<Planned, String> {
    let output = Limit::secs(LIMIT)
        .most(MOST)
        .english()
        .capture("apt-get", args)
        .map_err(|error| t("apt-get can't start: %s", &[&error]))?;
    if output.timed_out {
        return Err(t("apt-get took longer than two minutes", &[]));
    }
    if !output.ok() {
        return Err(complaint(&output.errors()));
    }
    Ok(read(&output.text()))
}
