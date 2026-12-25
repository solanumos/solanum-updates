use solanum_common::status::Status;
use solanum_common::words::t;
use updates_model::failed::Failed;
use updates_model::history::History;
use updates_model::restart::Restart;
use updates_model::running::{Running, Step};
use updates_model::waiting::{Part, Waiting};
use updates_model::{allowed, failed, later, length, power, running, schedule, time};

use crate::show;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    Restart,
    LogOut,
    Network,
    Again,
    Update,
    Firmware,
    Look,
    Back,
    Later,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub label: String,
    pub detail: String,
    pub mark: Option<Status>,
    pub does: Vec<Does>,
    pub point: Option<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct Now {
    pub running: Option<Running>,
    pub restored: bool,
    pub offline: bool,
    pub battery: bool,
    pub held: Option<String>,
}

impl Does {
    pub fn word(self) -> &'static str {
        match self {
            Does::Restart => "restart",
            Does::LogOut => "logout",
            Does::Network => "network",
            Does::Again => "again",
            Does::Update => "update",
            Does::Firmware => "firmware",
            Does::Look => "look",
            Does::Back => "back",
            Does::Later => "later",
        }
    }

    pub fn press(self) -> String {
        let words = match self {
            Does::Restart => "Restart",
            Does::LogOut => "Log out",
            Does::Network => "Open",
            Does::Again | Does::Update | Does::Firmware => "Update",
            Does::Look => "Look",
            Does::Back => "Restore",
            Does::Later => "Later",
        };
        t(words, &[])
    }

    pub fn label(self) -> String {
        let words = match self {
            Does::Restart => "Restart now",
            Does::LogOut => "Log out",
            Does::Network => "Open Network",
            Does::Again => "Try again",
            Does::Update => "Update now",
            Does::Firmware => "Update the firmware",
            Does::Look => "Look again",
            Does::Back => "Restore from before it",
            Does::Later => "Remind me tomorrow",
        };
        t(words, &[])
    }
}

impl Now {
    pub fn read() -> Now {
        Now {
            running: running::now(),
            restored: allowed::went_back(),
            offline: allowed::offline(),
            battery: schedule::on() && power::on_battery(),
            held: allowed::held(),
        }
    }
}

impl State {
    fn new(label: String, detail: String) -> State {
        State {
            label,
            detail: detail.trim_end_matches('.').to_string(),
            ..State::default()
        }
    }

    fn mark(self, mark: Status) -> State {
        State {
            mark: Some(mark),
            ..self
        }
    }

    fn does(mut self, does: Does) -> State {
        self.does.push(does);
        self
    }
}

pub fn going(running: &Running) -> State {
    let stay = t("Leave the computer on until it's done.", &[]);
    let (label, detail) = match running {
        Running::Other => (
            t("Another change to the system is running", &[]),
            t("Updates can start once it's done.", &[]),
        ),
        Running::Update(Step { words, percent }) => {
            let step = match (words.as_str(), percent) {
                ("", None) => String::new(),
                ("", Some(percent)) => format!("{}. ", t("%d %% done", &[percent])),
                (words, None) => format!("{words}. "),
                (words, Some(percent)) => format!("{}. ", t("%s, %d %%", &[&words, percent])),
            };
            (t("An update is running", &[]), format!("{step}{stay}"))
        }
    };
    State::new(label, detail).mark(Status::Running)
}

fn broken(failed: &Failed) -> State {
    if failed.other {
        let detail = t(
            "Nothing of yours is lost. Update now and it's finished first.",
            &[],
        );
        return State::new(
            t("The last change to the system didn't finish", &[]),
            detail,
        )
        .mark(Status::Fail)
        .does(Does::Update);
    }
    let mut detail = failed.why.trim_end_matches('.').to_string();
    if !detail.is_empty() {
        detail.push_str(". ");
    }
    detail.push_str(&match (failed.changed, failed.point) {
        (false, _) => t("Nothing was changed, so you can try again.", &[]),
        (true, Some(_)) => t(
            "Nothing of yours is lost. Try again, or restore the system from before it.",
            &[],
        ),
        (true, None) => t("Nothing of yours is lost, so you can try again.", &[]),
    });
    let state = State::new(t("The last update didn't finish", &[]), detail)
        .mark(Status::Fail)
        .does(Does::Again);
    match failed.point.filter(|_| failed.changed) {
        Some(point) => State {
            point: Some(point),
            ..state.does(Does::Back)
        },
        None => state,
    }
}

fn due(restart: &Restart, more: bool) -> State {
    let detail = format!(
        "{} {}",
        restart.why.join(" "),
        t("You can go on working", &[])
    );
    let mut state = State::new(t("Restart to finish updating", &[]), detail)
        .mark(Status::Warn)
        .does(Does::Restart);
    if more {
        state = state.does(Does::Update);
    }
    match later::waits(&restart.why) {
        true => state,
        false => state.does(Does::Later),
    }
}

fn counted(count: usize, one: &str, many: &str) -> String {
    match count {
        1 => t(one, &[]),
        _ => t(many, &[&count]),
    }
}

fn length(waiting: &Waiting, history: &History) -> String {
    let none = Default::default();
    let planned = match &waiting.system {
        Some(Ok(planned)) => planned,
        _ => &none,
    };
    let minutes = length::minutes(planned, waiting.count(Part::Apps), history);
    let after = match length::restarts(planned) {
        true => t("A restart finishes it", &[]),
        false => t("It needs no restart", &[]),
    };
    format!("{}. {after}.", length::words(minutes))
}

fn ready(now: &Now, waiting: &Waiting, history: &History, count: usize) -> State {
    if now.offline {
        let label = counted(
            count,
            "1 update waits for a network",
            "%d updates wait for a network",
        );
        let detail = t("Connect to one, then they can be downloaded.", &[]);
        return State::new(label, detail).does(Does::Network);
    }
    let length = length(waiting, history);
    let missing = show::unread(waiting).map_or(String::new(), |why| format!(" {why}."));
    if now.battery {
        let label = counted(
            count,
            "1 update waits for the charger",
            "%d updates wait for the charger",
        );
        let why = t(
            "Automatic updates go on once it's in. You can also start now.",
            &[],
        );
        return State::new(label, format!("{why} {length}{missing}")).does(Does::Update);
    }
    let label = counted(count, "1 update is ready", "%d updates are ready");
    State::new(label, format!("{length}{missing}")).does(Does::Update)
}

fn quiet(waiting: &Waiting, history: &History) -> State {
    let mut said = Vec::new();
    if let Some(at) = waiting.looked.filter(|at| *at > 0) {
        said.push(t("Last looked %s.", &[&time::lately(at)]));
    }
    if let Some(run) = show::last(history) {
        said.push(t("Last updated %s.", &[&time::lately(run.at)]));
    }
    State::new(t("Everything is up to date", &[]), said.join(" ")).does(Does::Look)
}

pub fn read(now: &Now, waiting: &Waiting, history: &History, restart: &Restart) -> State {
    if let Some(running) = &now.running {
        return going(running);
    }
    if now.restored {
        let detail = t(
            "You restored an earlier point. Updates wait until the computer has started from it.",
            &[],
        );
        return State::new(t("Restart to finish restoring", &[]), detail)
            .mark(Status::Warn)
            .does(Does::Restart);
    }
    if let Some(failed) = failed::read(history) {
        return broken(&failed);
    }
    let count = show::counted(waiting);
    if restart.needed() {
        return due(restart, count > 0 && !now.offline);
    }
    if count > 0 {
        return ready(now, waiting, history, count);
    }
    if waiting.count(Part::Firmware) > 0 && !now.offline {
        let detail = t(
            "It's started by itself, with the charger in. Leave the computer on until it's done.",
            &[],
        );
        return State::new(t("New firmware is ready", &[]), detail).does(Does::Firmware);
    }
    let looked = waiting.looked.filter(|at| *at > 0);
    if now.offline {
        let detail = match looked {
            Some(at) => t(
                "Last looked %s. Connect to look again.",
                &[&time::lately(at)],
            ),
            None => t("Nobody has looked yet. Connect to look.", &[]),
        };
        return State::new(t("No network, so new updates can't be found", &[]), detail)
            .does(Does::Network);
    }
    if let Some(why) = show::unread(waiting) {
        return State::new(
            t("Not everything could be looked up", &[]),
            format!("{why}."),
        )
        .mark(Status::Warn)
        .does(Does::Look);
    }
    if let Some(old) = waiting.old {
        let mut detail = t("Look now to find what's new.", &[]);
        if let Some(held) = &now.held {
            detail = format!("{held}. {detail}");
        }
        return State::new(old.words(), detail)
            .mark(Status::Warn)
            .does(Does::Look);
    }
    if let Some(words) = restart.words() {
        let detail = t("Everything else is up to date. Save your work first.", &[]);
        return State::new(words.trim_end_matches('.').to_string(), detail).does(Does::LogOut);
    }
    quiet(waiting, history)
}
