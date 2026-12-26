use std::thread;

use serde_json::{Map, Value, json};
use updates_model::history::History;
use updates_model::restart;
use updates_model::waiting::Waiting;

use crate::show::{self, me};
use crate::state::{self, Now, State};

pub fn told(state: &State) -> Value {
    let mut item = Map::new();
    item.insert("id".to_string(), json!("now"));
    item.insert("label".to_string(), json!(state.label));
    item.insert("detail".to_string(), json!(state.detail));
    item.insert("mark".to_string(), json!(state.mark.map(show::mark)));
    for does in &state.does {
        item.insert(does.word().to_string(), json!(true));
    }
    json!([item])
}

pub fn read(now: &Now) -> Value {
    let (mut waiting, mut history) = (Waiting::default(), History::default());
    let mut due = restart::Restart::default();
    thread::scope(|scope| {
        scope.spawn(|| waiting = Waiting::read());
        scope.spawn(|| history = History::read());
        scope.spawn(|| due = restart::read(me()));
    });
    let system = waiting.system.as_ref().and_then(|read| read.as_ref().ok());
    let solanum = system.map(|planned| show::listed(&planned.solanum));
    json!({
        "state": told(&state::read(now, &waiting, &history, &due)),
        "parts": show::parts(&waiting),
        "solanum": solanum.unwrap_or_default(),
    })
}
