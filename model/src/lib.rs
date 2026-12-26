use std::env;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

pub mod allowed;
pub mod apps;
pub mod aptlog;
pub mod failed;
pub mod firmware;
pub mod flatpaklog;
pub mod history;
pub mod kernels;
pub mod later;
pub mod length;
pub mod looked;
pub mod mirror;
pub mod news;
pub mod pause;
pub mod points;
pub mod power;
pub mod programs;
pub mod restart;
pub mod room;
pub mod running;
pub mod schedule;
pub mod system;
pub mod time;
pub mod version;
pub mod waiting;
pub mod whats;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pending {
    pub name: String,
    pub from: String,
    pub to: String,
}

pub fn ours(name: &str) -> bool {
    name == "solanum" || name.starts_with("solanum-")
}

fn runs(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|info| info.is_file() && info.permissions().mode() & 0o111 != 0)
}

pub fn there(program: &str) -> bool {
    let folders = env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin".into());
    env::split_paths(&folders).any(|folder| runs(&folder.join(program)))
}
