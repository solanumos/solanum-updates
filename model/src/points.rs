use serde_json::Value;
use solanum_common::run::Limit;

use crate::{there, time};

pub const RESTORE: &str = "solanum-restore";
const LIMIT: u64 = 60;
const MOST: usize = 16 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    pub number: u32,
    pub at: i64,
}

fn point(value: &Value) -> Option<Point> {
    Some(Point {
        number: value["number"].as_u64()?.try_into().ok()?,
        at: time::parse(value["date"].as_str()?)?,
    })
}

pub fn read() -> Vec<Point> {
    if !there(RESTORE) {
        return Vec::new();
    }
    let listed = Limit::secs(LIMIT)
        .most(MOST)
        .english()
        .capture(RESTORE, &["list", "--json"]);
    let text = listed.map_or(String::new(), |output| output.text());
    let found: Value = serde_json::from_str(&text).unwrap_or_default();
    let points = found["points"].as_array().into_iter().flatten();
    points.filter_map(point).collect()
}

pub fn before(points: &[Point], since: Option<i64>, start: i64) -> Option<u32> {
    let between = |point: &&Point| point.at <= start && since.is_none_or(|since| point.at > since);
    let newest = points.iter().filter(between);
    newest
        .max_by_key(|point| (point.at, point.number))
        .map(|point| point.number)
}
