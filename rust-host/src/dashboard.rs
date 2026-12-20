//! A shared presentation model. PC and board keep separate detail/queue
//! selections. Real requests have no submit path, even on a forged touch.
use crate::{
    config::Settings,
    lifecycle::{Cycle, Reviews},
    model::*,
};
use std::collections::HashMap;
pub const MOCK: &str = "模拟数据";
pub const CHOICES: [&str; 3] = ["精简摘要", "详细说明", "保留原文"];
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct Item {
    pub key: Key,
    pub request: u64,
    pub at: i64,
    pub kind: &'static str,
    pub high: bool,
    pub title: String,
}
impl Item {
    pub fn stale(&self) -> bool {
        self.kind == "review"
    }
    pub fn desc(&self, c: &Settings) -> String {
        let fallback = match self.kind {
            "input" => "等待输入",
            "review" => "待复核",
            _ => "等待审批",
        };
        if !c.explain() || !c.content(self.key.app) {
            return fallback.to_string();
        }
        if self.kind == "input" && c.privacy != "完整显示" {
            return "请在原软件中选择或回答".into();
        }
        let text = clean(&self.title);
        if text.is_empty() {
            fallback.into()
        } else if !c.full() {
            text.replace("monitor.json", "配置文件")
        } else {
            text
        }
    }
}
pub struct Dashboard {
    pub cfg: Settings,
    pub groups: Groups,
    pub cycles: [Cycle; 5],
    pub reviews: Reviews,
    pub demo: bool,
    pub locked: bool,
    pub asleep: bool,
    pub screen_off: bool,
    pub offline: bool,
    pub hold: u64,
    pub last: u64,
    pub mock_clock: &'static str,
    pub epoch: u64,
    previous: HashMap<Key, Status>,
    reminded: HashMap<u64, u64>,
}
#[derive(Default)]
pub struct Reminder {
    pub beep: bool,
    pub popup: Option<Item>,
    pub message: Option<&'static str>,
}
impl Dashboard {
    pub fn new(cfg: Settings, tick: u64) -> Self {
        Self {
            cfg,
            groups: Default::default(),
            cycles: Default::default(),
            reviews: Default::default(),
            demo: false,
            locked: false,
            asleep: false,
            screen_off: false,
            offline: false,
            hold: 0,
            last: tick,
            mock_clock: "",
            epoch: 1,
            previous: HashMap::new(),
            reminded: HashMap::new(),
        }
    }
    pub fn invalidate(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.hold = 0;
        self.previous.clear();
        self.reminded.clear()
    }
    pub fn reset(&mut self, demo: bool, tick: u64) {
        self.invalidate();
        self.demo = demo;
        self.groups = Default::default();
        self.cycles = Default::default();
        self.asleep = false;
        self.offline = false;
        self.last = tick;
        self.mock_clock = ""
    }
    pub fn set_jobs(&mut self, mut groups: Groups, now: i64) {
        if !self.demo {
            self.reviews.project(&mut groups, now)
        }
        self.groups = groups
    }
    pub fn visible(&self) -> impl Iterator<Item = usize> + '_ {
        self.cfg
            .order
            .iter()
            .copied()
            .filter(|&i| self.cfg.watch[i] && !self.groups[i].is_empty())
    }
    pub fn find(&self, key: &Key) -> Option<&Job> {
        self.groups.get(key.app)?.iter().find(|j| j.key == *key)
    }
    pub fn current(&self, i: App) -> Option<&Job> {
        let jobs = self.groups.get(i)?;
        jobs.get(self.cycles[i].index(jobs))
    }
    pub fn interactive(&self) -> bool {
        !self.locked && !self.offline && !self.asleep
    }
    pub fn can_focus(&self, j: &Job) -> bool {
        !self.demo
            && self.interactive()
            && !j.stale
            && self.cfg.options[j.app()][5]
            && self.cfg.watch[j.app()]
            && self.groups[j.app()]
                .iter()
                .filter(|v| v.key.sid == j.key.sid)
                .count()
                == 1
            && self.find(&j.key).is_some()
    }
    pub fn rotate(&mut self, tick: u64, pause: bool, fixed: Option<usize>) {
        let paused = pause || tick < self.hold || !self.interactive();
        for (i, jobs) in self.groups.iter_mut().enumerate() {
            self.cycles[i].update(jobs, tick, paused || fixed == Some(i))
        }
    }
    pub fn select(&mut self, key: &Key, tick: u64) -> bool {
        let Some(j) = self.groups[key.app].iter().find(|j| j.key == *key) else {
            return false;
        };
        self.cycles[key.app].pick(j, tick);
        true
    }
    pub fn review(&self, j: &Job) -> Option<(u64, &str)> {
        if self.demo
            || self.cfg.privacy != "完整显示"
            || !self.cfg.explain()
            || !self.cfg.content(j.app())
            || !self.interactive()
        {
            return None;
        }
        let list = &self.groups[j.app()];
        if list.iter().filter(|x| x.key.sid == j.key.sid).count() != 1 {
            return None;
        }
        let item = self.find(&j.key)?;
        Reviews::single(item)
    }
    pub fn leave_review(&mut self, key: &Key, opened: Option<u64>, now: i64) {
        if let Some(k) = opened.filter(|v| {
            self.find(key)
                .and_then(|j| self.review(j))
                .is_some_and(|(id, _)| id == *v)
        }) {
            self.reviews.leave(k);
            self.reviews.project(&mut self.groups, now)
        }
    }
    pub fn items(&self) -> Vec<Item> {
        if self.locked || self.offline {
            return vec![];
        }
        let mut out = vec![];
        for app in self.visible() {
            for j in &self.groups[app] {
                if j.previous
                    || j.end != 0
                    || j.key.sid.is_empty()
                    || self.groups[app]
                        .iter()
                        .filter(|o| o.key.sid == j.key.sid)
                        .count()
                        != 1
                {
                    continue;
                }
                if j.stale && j.state == Status::Review {
                    out.push(Item {
                        key: j.key.clone(),
                        kind: "review",
                        at: j.updated,
                        high: false,
                        request: 0,
                        title: j.summary(self.cfg.content(app)),
                    });
                    continue;
                }
                if j.stale || !j.state.active() {
                    continue;
                }
                for q in &j.requests {
                    out.push(Item {
                        key: j.key.clone(),
                        kind: if q.kind == Kind::Input {
                            "input"
                        } else {
                            "approval"
                        },
                        at: q.at,
                        high: q.kind == Kind::Danger,
                        request: q.key(),
                        title: q.text().to_owned(),
                    })
                }
            }
        }
        out.sort_by_key(|r| (r.stale(), !r.high, r.at));
        out
    }
    pub fn can_decide(&self, item: &Item) -> bool {
        self.demo
            && self.interactive()
            && !item.stale()
            && self.cfg.explain()
            && self.cfg.content(item.key.app)
            && (item.kind != "input" || self.cfg.privacy == "完整显示")
            && self.find(&item.key).is_some_and(|j| j.source == MOCK)
            && self.items().contains(item)
    }
    pub fn decide(&mut self, item: &Item, value: i32, held: u64, now: i64) -> bool {
        if !self.can_decide(item) {
            return false;
        }
        let Some(j) = self.groups[item.key.app]
            .iter_mut()
            .find(|j| j.key == item.key)
        else {
            return false;
        };
        let title = if item.kind == "input" {
            if !(1..=3).contains(&value) {
                return false;
            }
            format!("已选择{}", CHOICES[(value - 1) as usize])
        } else {
            if !matches!(value, 0 | 1) || item.high && value == 1 && held < 1500 {
                return false;
            }
            if value == 0 {
                "模拟请求已拒绝".into()
            } else {
                "正在工作中".into()
            }
        };
        j.requests.retain(|q| q.key() != item.request);
        j.updated = now;
        if !j.requests.is_empty() {
            j.overlay()
        } else if value == 0 {
            j.finish(now, Status::Stopped);
            j.title = title
        } else {
            j.state = Status::Run;
            j.title = title
        }
        true
    }
    pub fn wake(&mut self, tick: u64) -> bool {
        if self.locked || self.screen_off && self.cfg.sleep == "跟随主屏" {
            return false;
        }
        self.last = tick;
        self.asleep = false;
        true
    }
    pub fn power(&mut self, screen: Option<bool>, lock: Option<bool>, tick: u64) {
        if let Some(on) = screen {
            self.screen_off = !on;
            if self.cfg.sleep == "跟随主屏" {
                self.invalidate();
                self.asleep = !on
            }
        }
        if let Some(locked) = lock {
            self.locked = locked;
            self.invalidate();
            // A Windows unlock is a power event, independent of touch-to-wake.
            if !locked {
                self.asleep = self.screen_off && self.cfg.sleep == "跟随主屏"
            }
        }
        self.last = tick
    }
    pub fn notify(&mut self, tick: u64) -> Reminder {
        let mut result = Reminder::default();
        if self.locked || self.offline {
            return result;
        }
        let current: HashMap<_, _> = self
            .visible()
            .flat_map(|i| self.groups[i].iter().map(|j| (j.key.clone(), j.state)))
            .collect();
        let cfg = &self.cfg;
        for (key, &state) in &current {
            let old = self.previous.get(key);
            if old == Some(&state) {
                continue;
            }
            if !self.screen_off && state.active() {
                self.asleep = false;
                self.last = tick
            }
            if old.is_some_and(|s| s.active()) {
                if state == Status::Done && cfg.done {
                    result.beep = cfg.sound && !self.screen_off;
                    result.message = Some("任务已完成")
                }
                if state == Status::Failed && cfg.failure {
                    result.message = Some("有任务执行失败")
                }
            }
        }
        let active = current.values().any(|s| s.active());
        self.previous = current;
        let delay = match cfg.repeat.as_str() {
            "30秒" => 30000,
            "1分钟" => 60000,
            "3分钟" => 180000,
            "5分钟" => 300000,
            _ => 0,
        };
        let old = std::mem::take(&mut self.reminded);
        let mut requests = false;
        for q in self.items().into_iter().filter(|r| !r.stale()) {
            requests = true;
            if !cfg.options[q.key.app][4] || q.high && !cfg.danger || !q.high && !cfg.reminder {
                continue;
            }
            let key = hash(&q);
            let mut when = old.get(&key).copied();
            if when.is_none() || delay > 0 && tick.saturating_sub(when.unwrap_or_default()) >= delay
            {
                when = Some(tick);
                if cfg.wakealert && !self.screen_off {
                    self.asleep = false;
                    self.last = tick
                }
                if q.high && cfg.auto && result.popup.is_none() {
                    result.popup = Some(q.clone())
                }
                result.message = Some(if q.high {
                    "有高危请求待处理"
                } else {
                    "有请求待处理"
                })
            }
            self.reminded.insert(key, when.unwrap_or(tick));
        }
        match cfg.sleep.as_str() {
            "跟随主屏" => {
                if self.screen_off {
                    self.asleep = true
                }
            }
            "永不休眠" => {}
            value => {
                if active && cfg.awake || requests && cfg.attention {
                    self.last = tick
                }
                if tick.saturating_sub(self.last)
                    >= value.trim_end_matches("分钟").parse::<u64>().unwrap_or(30) * 60000
                {
                    self.asleep = true
                }
            }
        }
        result
    }
}
