//! Each running app owns one independent reader. The generic I/O layer can
//! also feed a separate reference reducer when diagnostics are explicitly on.
mod codex;
mod doubao;
mod dsh;
mod kimi;
mod lines;
mod reader;
mod workbuddy;
use crate::model::*;
pub use reader::{root, Batch, Reader};
use serde_json::Value as V;
use std::collections::{HashSet, VecDeque};

pub trait Fold: Clone + Send + 'static {
    fn new(app: App, sid: String) -> Self;
    fn excluded(&self) -> bool;
    fn apply(&mut self, v: &V, mtime: i64);
    fn job(&self) -> Option<Job>;
}
pub fn string(v: &V) -> &str {
    v.as_str().unwrap_or("")
}
pub fn id(v: &V) -> String {
    if let Some(s) = v.as_str().filter(|s| s.len() <= 512) {
        s.to_owned()
    } else if v.is_i64() || v.is_u64() {
        v.to_string()
    } else {
        String::new()
    }
}
pub fn parsed(v: &V) -> std::borrow::Cow<'_, V> {
    if let Some(s) = v.as_str().filter(|s| s.len() <= 262144) {
        std::borrow::Cow::Owned(serde_json::from_str(s).unwrap_or(V::Null))
    } else {
        std::borrow::Cow::Borrowed(v)
    }
}
pub fn timestamp(v: &V) -> i64 {
    v.as_f64()
        .filter(|n| n.is_finite() && *n > 0. && *n <= 32_503_680_000_000.)
        .unwrap_or_default()
        .round() as i64
}
pub fn iso(v: &V) -> i64 {
    chrono::DateTime::parse_from_rfc3339(string(v))
        .map(|t| t.timestamp_millis())
        .unwrap_or_default()
}
pub fn seconds(v: &V, fallback: i64) -> i64 {
    match v.as_f64() {
        Some(x) if (0.0..=32_503_680_000.).contains(&x) && x > 0.0 => (x * 1000.).round() as i64,
        _ => fallback,
    }
}
#[derive(Clone)]
pub struct Cursor {
    j: Job,
    excluded: bool,
    header: bool,
    owner: String,
    seq: i64,
    selected: Option<(i64, String, String)>,
    work_calls: VecDeque<(String, String)>,
    closed: VecDeque<u64>,
    track: doubao::Checklist,
    usage: HashSet<u64>,
    usage_limit: bool,
}
impl Fold for Cursor {
    fn new(app: App, sid: String) -> Self {
        Self {
            j: Job::new(app, sid),
            excluded: false,
            header: false,
            owner: String::new(),
            seq: -1,
            selected: None,
            work_calls: VecDeque::new(),
            closed: VecDeque::new(),
            track: Default::default(),
            usage: HashSet::new(),
            usage_limit: false,
        }
    }
    fn excluded(&self) -> bool {
        self.excluded
    }
    fn apply(&mut self, v: &V, mtime: i64) {
        if self.excluded {
            return;
        }
        match self.j.app() {
            0 => codex::apply(self, v),
            1 => dsh::apply(self, v),
            2 => doubao::apply(self, v, mtime),
            3 => kimi::apply(self, v),
            4 => workbuddy::apply(self, v),
            _ => {}
        }
    }
    fn job(&self) -> Option<Job> {
        if self.excluded || self.j.app() != 2 && self.j.start() == 0 || self.j.updated == 0 {
            return None;
        }
        let mut j = self.j.clone();
        j.overlay();
        if j.state == Status::Run {
            if let Some(s) = j.steps.iter().find(|s| s.state == StepState::Run) {
                j.title = s.label.clone()
            }
        }
        Some(j)
    }
}
pub type LiveReader = Reader<Cursor>;
pub mod reference;
