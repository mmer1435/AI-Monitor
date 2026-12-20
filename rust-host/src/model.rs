//! Common, sanitized state. Times are source milliseconds since the Unix epoch.
//! Device actions and diagnostics never contain raw session IDs.
use regex_lite::Regex;
use serde_json::Value;
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::LazyLock,
};

pub const NAMES: [&str; 5] = ["Codex", "DSH", "豆包", "Kimi Code", "WorkBuddy"];
pub const SOURCES: [&str; 5] = [
    "Codex · JSONL",
    "DSH · Zstandard",
    "豆包 · 工作轨迹",
    "Kimi · Wire",
    "WorkBuddy · 项目事件",
];
pub const HISTORY: i64 = 86_400_000;
pub const LIVE: i64 = 900_000;
pub const DONE: i64 = 1_800_000;
pub type App = usize;
pub type Groups = [Vec<Job>; 5];
pub type Stamp = i64;
pub fn hash(v: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}
pub fn clip(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}
pub fn clean(s: &str) -> String {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)password|passwd|secret|api[ _-]?key|token|bearer |://|sk-[\w-]+|[a-z0-9_=-]{32,}|密钥|密码|凭据|令牌|私钥|@").unwrap()
    });
    if s.len() > 4096 || RE.is_match(s) {
        return String::new();
    }
    clip(&s.split_whitespace().collect::<Vec<_>>().join(" "), 140)
}
fn label(s: &str) -> String {
    static REDACT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[\\/]+|(?:\d[ -]?){9}").unwrap());
    if s.contains(char::from(96)) || REDACT.is_match(s) {
        String::new()
    } else {
        clean(s)
    }
}
pub fn duration(ms: i64) -> String {
    let t = ms.max(0) / 1000;
    if t < 3600 {
        format!("{:02}:{:02}", t / 60, t % 60)
    } else {
        format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Status {
    Run,
    Thinking,
    Generating,
    Retry,
    Done,
    Stopped,
    Failed,
    Approve,
    Danger,
    Input,
    Review,
    Silent,
    Unknown,
    Error,
    Opened,
    #[default]
    Idle,
}
impl Status {
    pub fn label(self) -> &'static str {
        use Status::*;
        match self {
            Run => "执行中",
            Thinking => "思考中",
            Generating => "生成中",
            Retry => "重试中",
            Done => "已完成",
            Stopped => "已中断",
            Failed => "执行失败",
            Approve => "待审批",
            Danger => "高危操作",
            Input => "等待输入",
            Review => "待复核",
            Silent => "未更新进度",
            Unknown => "待确认",
            Error => "读取异常",
            Opened => "已打开",
            Idle => "空闲中",
        }
    }
    pub fn terminal(self) -> bool {
        matches!(self, Self::Done | Self::Stopped | Self::Failed)
    }
    pub fn working(self) -> bool {
        matches!(
            self,
            Self::Run | Self::Thinking | Self::Generating | Self::Retry
        )
    }
    pub fn request(self) -> bool {
        matches!(self, Self::Approve | Self::Input | Self::Danger)
    }
    pub fn active(self) -> bool {
        self.working() || self.request()
    }
    pub fn color(self) -> u32 {
        use Status::*;
        match self {
            Run | Generating | Thinking => 0x479eff,
            Idle | Done => 0x38d89e,
            Failed | Danger => 0xff6577,
            Stopped | Retry | Error => 0xfc974e,
            Opened => 0x8093ac,
            _ => 0xffca57,
        }
    }
    pub fn breathes(self) -> bool {
        matches!(
            self,
            Self::Run | Self::Thinking | Self::Generating | Self::Idle
        )
    }
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StepState {
    #[default]
    Todo,
    Run,
    Done,
}
impl StepState {
    pub fn from_str_code(s: &str) -> Self {
        match s {
            "completed" | "done" => Self::Done,
            "in_progress" => Self::Run,
            _ => Self::Todo,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Run => "执行中",
            Self::Done => "已完成",
            Self::Todo => "",
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Step {
    pub label: String,
    pub state: StepState,
}
#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq)]
pub enum Kind {
    Approval,
    Input,
    Danger,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub id: String,
    pub at: Stamp,
    pub kind: Kind,
    pub labels: Vec<(usize, String)>,
    /// Indices with a clipped, hidden or unparseable label. Such a question
    /// may be displayed, but leaving the page is never proof of a full read.
    pub incomplete: Vec<usize>,
}
impl Request {
    pub fn approval(id: &str, at: Stamp, tool: &str) -> Self {
        let label = clean(tool);
        let complete = !label.is_empty() && tool.chars().count() <= 140;
        Self {
            id: id.into(),
            at,
            kind: Kind::Approval,
            labels: vec![(
                0,
                if label.is_empty() {
                    "工具操作".into()
                } else {
                    label
                },
            )],
            incomplete: if complete { vec![] } else { vec![0] },
        }
    }
    pub fn question(id: &str, at: Stamp, questions: &Value) -> Self {
        let mut labels = vec![];
        let mut incomplete = vec![];
        for (i, q) in questions
            .as_array()
            .into_iter()
            .flatten()
            .take(128)
            .enumerate()
        {
            let source = q["title"]
                .as_str()
                .or(q["question"].as_str())
                .or(q["display_message"].as_str())
                .unwrap_or("");
            let mut title = label(source);
            let mut whole = source.chars().count() <= 140 && !title.is_empty();
            if !title.is_empty() && i < 12 {
                if let Some(opts) = q["options"].as_array().filter(|a| !a.is_empty()) {
                    let names: Vec<_> = opts
                        .iter()
                        .take(6)
                        .map(|v| {
                            let s = v.as_str().or(v["label"].as_str()).unwrap_or("");
                            if s.chars().count() > 140 {
                                whole = false
                            }
                            label(s)
                        })
                        .collect();
                    if opts.len() <= 6 && names.iter().all(|s| !s.is_empty()) {
                        title.push_str(" · ");
                        title.push_str(&names.join(" / "))
                    } else {
                        whole = false
                    }
                } else if !q["options"].is_array() && !q["options"].is_null() {
                    whole = false
                }
            } else {
                title.clear()
            }
            if !whole || title.is_empty() || title.chars().count() > 140 {
                incomplete.push(i)
            }
            labels.push((i, title));
        }
        if labels.is_empty() {
            labels.push((0, String::new()))
        }
        if questions.as_array().is_some_and(|qs| qs.len() > 128) {
            labels.push((usize::MAX, String::new()))
        }
        Self {
            id: id.into(),
            at,
            kind: Kind::Input,
            labels,
            incomplete,
        }
    }
    pub fn text(&self) -> &str {
        self.labels
            .first()
            .map(|(_, s)| s.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(match self.kind {
                Kind::Input => "等待用户选择",
                _ => "工具操作",
            })
    }
    pub fn key(&self) -> u64 {
        hash((&self.id, self.kind))
    }
}
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct Key {
    pub app: App,
    pub sid: String,
    pub start: Stamp,
    pub turn: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub key: Key,
    pub state: Status,
    pub title: String,
    pub end: Stamp,
    pub updated: Stamp,
    pub work: Stamp,
    pub tools: Option<u64>,
    pub tokens: Option<u64>,
    pub model: String,
    pub step: usize,
    pub total: usize,
    pub steps: Vec<Step>,
    pub requests: Vec<Request>,
    pub source: &'static str,
    pub previous: bool,
    pub stale: bool,
    pub window: &'static str,
    pub hwnd: Option<isize>,
}
impl Job {
    pub fn new(app: App, sid: impl Into<String>) -> Self {
        Self {
            key: Key {
                app,
                sid: sid.into(),
                start: 0,
                turn: String::new(),
            },
            state: Status::Unknown,
            title: String::new(),
            end: 0,
            updated: 0,
            work: 0,
            tools: None,
            tokens: None,
            model: String::new(),
            step: 0,
            total: 0,
            steps: vec![],
            requests: vec![],
            source: SOURCES[app],
            previous: false,
            stale: false,
            window: "",
            hwnd: None,
        }
    }
    pub fn status(app: App, state: Status, source: &'static str) -> Self {
        Self {
            state,
            source,
            ..Self::new(app, "")
        }
    }
    pub fn app(&self) -> usize {
        self.key.app
    }
    pub fn start(&self) -> i64 {
        self.key.start
    }
    pub fn stamp(&self) -> i64 {
        if self.end == 0
            || self.app() == 0
                && self.state.terminal()
                && self.updated >= self.end
                && self.updated - self.end < 1000
        {
            self.updated
        } else {
            self.end
        }
    }
    pub fn elapsed(&self, now: Stamp) -> String {
        if self.stale || self.start() == 0 || self.state == Status::Unknown {
            return String::new();
        }
        duration(if self.end == 0 { now } else { self.end } - self.start())
    }
    pub fn valid(&self, now: Stamp) -> bool {
        self.start() >= 0
            && self.stamp() >= self.start()
            && self.stamp() <= now.saturating_add(5000)
    }
    pub fn begin(&mut self, t: Stamp, turn: &str) -> bool {
        if t <= 0
            || t < self.start().max(self.end)
            || self.start() > 0
                && ((!turn.is_empty() && turn == self.key.turn)
                    || (turn.is_empty() && t == self.start()))
        {
            return false;
        }
        let mut n = Self::new(self.app(), self.key.sid.clone());
        if !matches!(self.app(), 1 | 4) {
            n.model = std::mem::take(&mut self.model)
        }
        n.key.turn = turn.to_string();
        n.key.start = t;
        n.updated = t;
        n.tools = Some(0);
        n.state = Status::Run;
        *self = n;
        true
    }
    pub fn accepts(&self, t: Stamp, turn: &str) -> bool {
        self.start() > 0
            && self.end == 0
            && t >= self.start()
            && (turn.is_empty() || self.key.turn.is_empty() || self.key.turn == turn)
    }
    pub fn finish(&mut self, t: Stamp, state: Status) {
        self.end = t;
        self.updated = t;
        self.state = state;
        self.title.clear();
        self.work = 0;
        self.stale = false;
        self.requests.clear();
        if state == Status::Done {
            self.step = self.total;
            for s in &mut self.steps {
                s.state = StepState::Done
            }
        }
    }
    pub fn add_usage(&mut self, v: Option<u64>) {
        if let Some(n) = v.filter(|&n| n <= i64::MAX as u64) {
            self.tokens = self.tokens.unwrap_or(0).checked_add(n)
        }
    }
    pub fn tool(&mut self) {
        self.tools = Some(self.tools.unwrap_or(0).saturating_add(1));
        self.title = "正在调用工具".into()
    }
    pub fn plan(&mut self, v: &Value) {
        let Some(a) = v.as_array().filter(|a| a.iter().all(Value::is_object)) else {
            return;
        };
        self.steps = a
            .iter()
            .take(512)
            .map(|x| {
                let name = clean(
                    x["title"]
                        .as_str()
                        .or(x["step"].as_str())
                        .or(x["content"].as_str())
                        .unwrap_or(""),
                );
                Step {
                    label: if name.is_empty() {
                        "任务步骤".into()
                    } else {
                        name
                    },
                    state: StepState::from_str_code(x["status"].as_str().unwrap_or("")),
                }
            })
            .collect();
        self.recount();
        if a.len() > 512 {
            self.steps.clear();
            self.total = 0;
            self.step = 0;
        }
    }
    pub fn recount(&mut self) {
        self.total = self.steps.len();
        self.step = self
            .steps
            .iter()
            .position(|s| s.state == StepState::Run)
            .map(|i| i + 1)
            .unwrap_or_else(|| {
                self.steps
                    .iter()
                    .filter(|s| s.state == StepState::Done)
                    .count()
            })
    }
    pub fn request(&mut self, r: Request) {
        if !r.id.is_empty()
            && r.id.len() <= 512
            && self.requests.len() < 128
            && !self
                .requests
                .iter()
                .any(|x| x.id == r.id && x.kind == r.kind)
        {
            self.requests.push(r)
        }
    }
    pub fn resolve(&mut self, id: &str) {
        self.requests.retain(|x| x.id != id)
    }
    pub fn overlay(&mut self) {
        if self.end != 0 || self.requests.is_empty() {
            return;
        }
        self.state = if self.requests.iter().any(|q| q.kind == Kind::Danger) {
            Status::Danger
        } else if self.requests.iter().any(|q| q.kind == Kind::Approval) {
            Status::Approve
        } else {
            Status::Input
        };
        self.title = if self.state == Status::Input {
            "等待用户选择"
        } else {
            "等待审批"
        }
        .into()
    }
    pub fn summary(&self, content: bool) -> String {
        if self.state == Status::Idle {
            return "暂无进行中的任务".into();
        }
        if self.state == Status::Opened {
            return "仅检测到应用窗口".into();
        }
        if self.state == Status::Error {
            return "状态读取失败，正在重试".into();
        }
        if self.previous {
            return format!("上次任务 · {}", crate::win::result_time(self.stamp()));
        }
        if self.stale && (!content || self.title.is_empty()) {
            return format!("上次更新 · {}", crate::win::result_time(self.stamp()));
        }
        if self.state == Status::Unknown {
            return "当前工作状态待确认".into();
        }
        if content && !self.title.is_empty() {
            return self.title.clone();
        }
        match self.state {
            Status::Done => "任务已完成",
            Status::Stopped => "任务已中断",
            Status::Failed => "任务执行失败",
            Status::Danger => "高危请求待确认",
            Status::Approve => "等待审批",
            Status::Input => "等待输入",
            _ => "正在工作中",
        }
        .into()
    }
}
