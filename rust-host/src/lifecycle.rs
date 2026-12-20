//! Pure transition rules, shared by the two Windows modes and the device projection.
use crate::model::*;
use std::collections::VecDeque;

/// Independent readings of the very same event. A later serial reading may
/// resolve a request even at an identical timestamp, so never rank across scans.
pub fn priority(job: &Job) -> u8 {
    use Status::*;
    match job.state {
        Done | Failed | Stopped => 8,
        Danger => 7,
        Approve => 6,
        Input => 5,
        Review | Silent | Unknown => 4,
        Retry => 3,
        Run | Thinking | Generating if job.title == "正在调用工具" => 1,
        Run | Thinking | Generating if job.start() > 0 && job.start() == job.updated => 3,
        Run | Thinking | Generating => 2,
        _ => 0,
    }
}
fn unique(app: App, raw: Vec<Job>, now: Stamp) -> Vec<Job> {
    let mut jobs: Vec<Job> = vec![];
    for j in raw.into_iter().filter(|j| j.app() == app && j.valid(now)) {
        let rank = |j: &Job| (j.start(), j.stamp(), priority(j));
        if let Some(old) = jobs
            .iter_mut()
            .find(|old| !j.key.sid.is_empty() && old.key.sid == j.key.sid)
        {
            if rank(&j) > rank(old) {
                *old = j
            }
        } else {
            jobs.push(j)
        }
    }
    jobs
}
struct Mark {
    key: Key,
    at: Stamp,
    terminal: bool,
    view: Option<Job>,
    opened: Vec<u64>,
    closed: VecDeque<u64>,
    missing: bool,
}
#[derive(Default)]
pub struct Lifecycle {
    marks: VecDeque<Mark>,
    seen: Vec<(Key, Stamp)>,
    first: Option<Stamp>,
    departed: Stamp,
    latest: Stamp,
}
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Windows {
    pub label: &'static str,
    pub hidden: Stamp,
    pub per_window: Vec<(isize, Stamp)>,
    pub busy: bool,
}
impl Windows {
    fn cutoff(&self, j: &Job) -> Stamp {
        j.hwnd
            .and_then(|h| self.per_window.iter().find(|p| p.0 == h).map(|p| p.1))
            .unwrap_or(self.hidden)
    }
}
impl Lifecycle {
    pub fn exit(&mut self, now: Stamp) {
        if self.first.is_some() {
            self.departed = now
        }
        self.first = None;
        self.seen.clear();
        self.marks.clear();
        self.latest = 0
    }
    pub fn observed(&self) -> Vec<Key> {
        self.seen.iter().map(|(k, _)| k.clone()).collect()
    }
    fn accept(&mut self, app: App, raw: Vec<Job>, now: Stamp, failed: bool) -> Vec<Job> {
        let rows = unique(app, raw, now);
        if !failed {
            for m in &mut self.marks {
                if !rows.iter().any(|j| j.key.sid == m.key.sid) {
                    m.missing = true;
                    m.view = None
                }
            }
        }
        let mut out = vec![];
        for mut job in rows {
            if job.key.sid.is_empty() {
                out.push(job);
                continue;
            }
            let mut closed = VecDeque::new();
            let terminal = job.state.terminal();
            if let Some(pos) = self.marks.iter().position(|m| m.key.sid == job.key.sid) {
                let m = &self.marks[pos];
                let mut missing_requests = false;
                if job.start() <= m.key.start {
                    if !terminal && !job.requests.is_empty() {
                        job.requests.retain(|r| !m.closed.contains(&r.key()));
                        missing_requests = job.requests.is_empty();
                        job.overlay();
                    }
                    if missing_requests
                        || job.start() < m.key.start
                        || job.stamp() < m.at
                        || (m.missing && m.terminal && terminal && job.stamp() == m.at)
                        || (m.terminal && !terminal && (m.key.start != 0 || job.stamp() == m.at))
                    {
                        if let Some(old) = &m.view {
                            if self.seen.iter().any(|(k, _)| k == &old.key) {
                                out.push(old.clone())
                            }
                        }
                        continue;
                    }
                }
                let m = self.marks.remove(pos).unwrap();
                if m.key == job.key {
                    closed = m.closed;
                    for k in m.opened {
                        if !job.requests.iter().any(|r| r.key() == k) {
                            if closed.len() == 128 {
                                closed.pop_front();
                            }
                            closed.push_back(k)
                        }
                    }
                }
            }
            let opened: Vec<_> = job.requests.iter().take(128).map(Request::key).collect();
            let view = (terminal || opened.is_empty() && priority(&job) < 5).then(|| {
                let mut j = job.clone();
                j.requests.clear();
                j
            });
            self.marks.push_back(Mark {
                key: job.key.clone(),
                at: job.stamp(),
                terminal,
                view,
                opened,
                closed,
                missing: false,
            });
            while self.marks.len() > 64 {
                self.marks.pop_front();
            }
            out.push(job)
        }
        out
    }
    pub fn choose(
        &mut self,
        app: App,
        raw: Vec<Job>,
        windows: &Windows,
        failed: bool,
        now: Stamp,
    ) -> Vec<Job> {
        use Status::*;
        let cold = self.first.is_none();
        let first = *self.first.get_or_insert(now);
        let jobs = self.accept(app, raw, now, failed);
        let before = std::mem::take(&mut self.seen);
        let seen = |j: &Job| before.iter().find(|(k, _)| *k == j.key).map(|p| p.1);
        let mut live = vec![];
        let mut results = vec![];
        let mut silent = -1;
        let mut last_result = -1;
        let visible = matches!(windows.label, "已最小化" | "窗口运行" | "前台运行");
        for j in &jobs {
            if !j.key.sid.is_empty() && (j.state.active() || j.state.terminal()) {
                if j.start() > 0 {
                    self.latest = self.latest.max(j.start())
                } else if seen(j).is_none()
                    && j.state.active()
                    && first < j.updated
                    && j.updated <= now
                {
                    self.latest = self.latest.max(j.updated)
                }
            }
        }
        for mut j in jobs {
            j.window = windows.label;
            let at = j.stamp();
            let age = now - at;
            let known = seen(&j).is_some_and(|old| old <= at);
            if j.state.terminal() {
                last_result = last_result.max(at);
                if at <= self.departed.max(windows.cutoff(&j))
                    || age >= HISTORY
                    || at < self.latest
                    || j.state == Done && age >= DONE
                {
                    continue;
                }
                results.push(j);
                continue;
            }
            let incomplete = app == 2 && j.state == Unknown;
            if j.end != 0 || !j.state.active() && !incomplete {
                continue;
            }
            let mut expired_input = false;
            if app == 0 && !j.requests.is_empty() && age < LIVE {
                let fresh = |q: &Request| {
                    q.kind != Kind::Input
                        || q.at >= j.start() && q.at <= j.updated && now - q.at < LIVE
                };
                if j.requests.iter().any(fresh) {
                    let start = j.start();
                    let updated = j.updated;
                    j.requests.retain(|q| {
                        q.kind != Kind::Input
                            || q.at >= start && q.at <= updated && now - q.at < LIVE
                    });
                    j.overlay()
                } else {
                    expired_input = true
                }
            }
            let request = !j.requests.is_empty();
            if at <= self.departed && (!request || age >= LIVE || expired_input) {
                continue;
            }
            let tracked = app == 2 && known && !request && !incomplete;
            let limit = if tracked {
                60_000
            } else if app == 2 && !request {
                15_000
            } else {
                LIVE
            };
            let expired = expired_input || age >= limit;
            if expired || incomplete {
                silent = silent.max(at);
                if request {
                    j.state = Review;
                    j.stale = true
                } else if known || !expired && visible {
                    j.state = if tracked { Silent } else { Unknown };
                    j.stale = expired
                } else {
                    continue;
                }
            }
            live.push(j);
        }
        if visible
            && app == 4
            && windows.busy
            && !live.iter().any(|j| j.state.active() || j.state == Review)
        {
            live.push(Job::status(app, Run, "界面停止按钮 · 辅助判断"))
        }
        let has_work = !live.is_empty();
        if failed && !has_work {
            live.push(Job::status(app, Error, "无法读取任务记录，将自动重试"));
            results.clear()
        } else if !has_work {
            let newest = results.iter().map(Job::stamp).max().unwrap_or_default();
            results.retain(|j| j.state == Done || j.stamp() == newest)
        }
        for mut j in results {
            let at = j.stamp();
            if let Some(t) = seen(&j) {
                if at < t {
                    continue;
                }
            } else if at <= silent
                || at <= first && (has_work || !cold && self.departed == 0)
                || before
                    .iter()
                    .any(|(k, _)| k.sid == j.key.sid && k.start != j.start())
            {
                continue;
            }
            j.previous = true;
            j.stale = false;
            j.requests.clear();
            live.push(j)
        }
        live.sort_by(|a, b| {
            let rank = |j: &Job| {
                (
                    before
                        .iter()
                        .position(|(k, _)| k == &j.key)
                        .unwrap_or(usize::MAX),
                    j.start(),
                )
            };
            rank(a)
                .cmp(&rank(b))
                .then_with(|| a.key.sid.cmp(&b.key.sid))
        });
        self.seen = live
            .iter()
            .filter(|j| !j.key.sid.is_empty())
            .map(|j| (j.key.clone(), j.stamp()))
            .collect();
        if live.is_empty() {
            live.push(
                if silent >= 0 && silent >= last_result && now - silent < DONE {
                    Job::status(app, Opened, "任务缺少近期事件，无法确定是否仍在运行")
                } else {
                    Job::status(app, Idle, "应用已打开")
                },
            )
        }
        for j in &mut live {
            j.window = windows.label
        }
        live
    }
}
#[derive(Default, Clone)]
pub struct Cycle {
    order: Vec<Key>,
    pub selected: Option<Key>,
    pub due: u64,
}
impl Cycle {
    pub fn index(&self, jobs: &[Job]) -> usize {
        jobs.iter()
            .position(|j| Some(&j.key) == self.selected.as_ref())
            .unwrap_or(0)
    }
    pub fn pick(&mut self, j: &Job, tick: u64) {
        self.selected = Some(j.key.clone());
        self.due = tick + 5000
    }
    pub fn next(&mut self, jobs: &[Job], tick: u64) {
        if !jobs.is_empty() {
            self.pick(&jobs[(self.index(jobs) + 1) % jobs.len()], tick)
        }
    }
    pub fn update(&mut self, jobs: &mut [Job], tick: u64, pause: bool) {
        if jobs.is_empty() {
            *self = Self::default();
            return;
        }
        jobs.sort_by_key(|j| {
            self.order
                .iter()
                .position(|k| k == &j.key)
                .unwrap_or(usize::MAX)
        });
        if !jobs.iter().any(|j| Some(&j.key) == self.selected.as_ref()) {
            self.pick(&jobs[0], tick)
        } else if pause || jobs.len() < 2 || self.order.len() < 2 {
            self.due = tick + 5000
        } else if tick >= self.due {
            self.next(jobs, tick)
        }
        self.order = jobs.iter().map(|j| j.key.clone()).collect()
    }
}
#[derive(Default)]
pub struct Reviews {
    read: VecDeque<u64>,
}
impl Reviews {
    pub fn single(j: &Job) -> Option<(u64, &str)> {
        if j.state != Status::Review
            || !j.stale
            || j.end > 0
            || j.previous
            || j.key.sid.is_empty()
            || j.requests.len() != 1
        {
            return None;
        }
        let q = &j.requests[0];
        if q.id.is_empty()
            || q.id == "async"
            || q.at == 0
            || q.labels.len() != 1
            || q.incomplete.contains(&q.labels[0].0)
            || clean(&q.labels[0].1).is_empty()
            || q.labels[0].1.chars().count() > 140
        {
            return None;
        }
        Some((hash((&j.key, q.kind, &q.id, q.at, &q.labels[0])), q.text()))
    }
    pub fn leave(&mut self, key: u64) {
        if !self.read.contains(&key) {
            self.read.push_back(key);
            if self.read.len() > 256 {
                self.read.pop_front();
            }
        }
    }
    pub fn project(&self, groups: &mut Groups, now: Stamp) {
        if self.read.is_empty() {
            return;
        }
        for (app, list) in groups.iter_mut().enumerate() {
            let Some(window) = list.first().map(|j| j.window) else {
                continue;
            };
            list.retain_mut(|j| {
                let Some((k, _)) = Self::single(j) else {
                    return true;
                };
                if !self.read.contains(&k) {
                    return true;
                }
                if j.work > j.requests[0].at && (0..LIVE).contains(&(now - j.work)) {
                    j.state = Status::Run;
                    j.title.clear();
                    j.stale = false;
                    j.requests.clear();
                    true
                } else {
                    false
                }
            });
            if list.is_empty() {
                let mut j = Job::status(app, Status::Opened, "已查看旧请求，暂无可确认的新进度");
                j.window = window;
                list.push(j)
            }
        }
    }
}
