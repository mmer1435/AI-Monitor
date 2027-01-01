//! Physical display projection. All strings fit the firmware C buffers
//! including their trailing NUL. Only opaque, ephemeral targets go on the wire.
use super::wire::{self, Action, Navigation, Touch};
use crate::{
    dashboard::{Dashboard, Item, CHOICES},
    model::*,
    win::clock,
};
use serde_json::{json, Value as V};
use std::collections::{HashMap, HashSet};

fn bounded(s: &str, size: usize) -> String {
    let mut clean = clean(s);
    clean.retain(|c| !c.is_control());
    let mut n = clean.len().min(size - 1);
    while !clean.is_char_boundary(n) {
        n -= 1
    }
    clean.truncate(n);
    clean
}
pub fn commas(n: u64) -> String {
    let v = n.to_string();
    let mut text = String::new();
    for (i, c) in v.chars().enumerate() {
        if i > 0 && (v.len() - i).is_multiple_of(3) {
            text.push(',')
        }
        text.push(c)
    }
    text
}
fn safe_review(d: &Dashboard, j: &Job) -> Option<u64> {
    d.review(j)
        .filter(|(_, s)| {
            s.chars().count() <= 60
                && bounded(s, 235) == *s
                && (!s.contains("monitor.json") || d.cfg.full())
        })
        .map(|(k, _)| k)
}
fn app_card(d: &Dashboard, j: &Job, k: usize, target: &str, turn: &str, now: Stamp) -> V {
    let i = j.app();
    let c = &d.cfg;
    let opt = c.options[i];
    let detailed = c.privacy != "仅状态";
    let show = c.content(i);
    let steps = opt[1] && detailed && !j.stale;
    let total = if steps {
        j.total.min(i32::MAX as usize)
    } else {
        0
    };
    let step = j.step.min(total);
    let done = j
        .steps
        .iter()
        .filter(|s| s.state == StepState::Done)
        .count()
        .min(total);
    let mut title = bounded(&j.summary(show), 128);
    if title.is_empty() {
        title = bounded(&j.summary(false), 128)
    }
    let tools = if detailed {
        j.tools.map(|v| format!("{v} 次")).unwrap_or_default()
    } else {
        String::new()
    };
    let tokens = if detailed && opt[3] {
        j.tokens.map(commas).unwrap_or_default()
    } else {
        String::new()
    };
    let model = if detailed {
        bounded(&j.model, 64)
    } else {
        String::new()
    };
    let source = if detailed {
        bounded(j.source, 64)
    } else {
        String::new()
    };
    let mut summary = vec![];
    if j.stale {
        if let Some((_, text)) = d.review(j) {
            summary.push(format!("待复核  {text}"))
        } else {
            summary.push(format!("最后更新 {}", crate::win::result_time(j.stamp())))
        }
    } else if show && !j.previous {
        if !tools.is_empty() {
            summary.push(format!("工具调用 {tools}"))
        }
        if !tokens.is_empty() {
            summary.push(format!("用量 {tokens}"))
        }
        if !model.is_empty() {
            summary.push(model.clone())
        }
    }
    let mut detail = bounded(&summary.join("  ·  "), 256);
    if show && steps && !j.steps.is_empty() && !j.previous {
        let start = step.saturating_sub(2).min(j.steps.len().saturating_sub(4));
        let mut lines = vec!["steps".to_owned()];
        for s in j.steps.iter().skip(start).take(4) {
            let tag = match s.state {
                StepState::Todo => '-',
                StepState::Run => '*',
                StepState::Done => '+',
            };
            let name = bounded(&s.label, 51);
            lines.push(format!(
                "{tag}{}",
                if name.is_empty() {
                    "任务步骤"
                } else {
                    &name
                }
            ))
        }
        if !detail.is_empty() {
            lines.push(format!(" {}", bounded(&detail, 39)))
        }
        detail = lines.join("\n")
    }
    let elapsed = if opt[2] && !j.stale {
        bounded(&j.elapsed(now), 16)
    } else {
        String::new()
    };
    let window = bounded(
        if j.window.is_empty() && d.demo {
            "窗口运行"
        } else {
            j.window
        },
        24,
    );
    json!({"id":i,"count":d.groups[i].len(),"index":k+1,"target":target,"turn":turn,"status":j.state.label(),"title":title,"stale":j.stale,
 "step":step,"total":total,"done":done,"detail":detail,"window":window,"tools":tools,"tokens":tokens,"model":model,"source":source,"elapsed":elapsed})
}
fn stable(mut v: V) -> V {
    v["clock"] = V::Null;
    for a in v["apps"].as_array_mut().unwrap() {
        a["elapsed"] = V::Null;
        a["wait"] = V::Null
    }
    for q in v["requests"].as_array_mut().unwrap() {
        q["elapsed"] = V::Null
    }
    v
}
#[derive(Default)]
struct Tokens {
    map: HashMap<u64, String>,
    used: HashSet<u64>,
}
impl Tokens {
    fn get(&mut self, id: impl std::hash::Hash) -> String {
        let key = hash(id);
        self.used.insert(key);
        self.map
            .entry(key)
            .or_insert_with(|| format!("{:016x}", wire::random()))
            .clone()
    }
    fn finish(&mut self) {
        self.map.retain(|k, _| self.used.contains(k));
        self.used.clear()
    }
}
#[derive(Default)]
struct Routes {
    tokens: Tokens,
    apps: HashMap<String, (Key, usize)>,
    rows: HashMap<String, Item>,
    inline: HashMap<String, (Item, u64)>,
    page: usize,
    selected: String,
    since: u64,
    detail: Option<(Key, u64)>,
    opened: Option<u64>,
    nav: Navigation,
    notice: Option<(String, u8, u64)>,
}
#[derive(Default)]
pub struct View {
    rev: u32,
    scope: Option<(bool, u64, bool)>,
    last: V,
    r: Routes,
    notice_id: u32,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Effect {
    Updated,
    Focus(Key, String),
    Hold,
}
impl View {
    pub fn invalidate(&mut self) {
        self.scope = None;
        self.last = V::Null;
        self.r = Routes::default()
    }
    pub fn pin(&self) -> Option<&Key> {
        self.r.detail.as_ref().map(|(k, _)| k)
    }
    pub fn notify(&mut self, target: String, code: u8, tick: u64) {
        self.notice_id = self.notice_id.wrapping_add(1).max(1);
        self.r.notice = Some((target, code.min(6), tick))
    }
    pub fn snapshot(&mut self, d: &Dashboard, now: i64, tick: u64) -> V {
        if d.locked || d.offline {
            self.invalidate();
            return json!({"locked":true});
        }
        let scope = (d.demo, d.epoch, d.asleep);
        if self.scope != Some(scope) {
            self.invalidate();
            self.scope = Some(scope)
        }
        let r = &mut self.r;
        if let Some((key, until)) = &r.detail {
            let job = d.find(key);
            if tick > *until || job.is_none() || !d.cfg.watch[key.app] {
                r.detail = None;
                r.opened = None
            } else if job.and_then(|j| safe_review(d, j)) != r.opened {
                r.opened = None
            }
        }
        let mut cards = vec![];
        let mut requests = vec![];
        let mut inline = HashMap::new();
        let items = if d.asleep { vec![] } else { d.items() };
        r.apps.clear();
        r.rows.clear();
        for i in d.visible().filter(|_| !d.asleep) {
            let jobs = &d.groups[i];
            let index = r
                .detail
                .as_ref()
                .and_then(|(k, _)| jobs.iter().position(|j| j.key == *k))
                .unwrap_or_else(|| d.cycles[i].index(jobs));
            let j = &jobs[index];
            let target = r.tokens.get((
                "card",
                &j.key,
                j.previous,
                j.stale,
                index,
                safe_review(d, j),
            ));
            let turn = r.tokens.get(("turn", &j.key));
            r.apps.insert(target.clone(), (j.key.clone(), index));
            let mut card = app_card(d, j, index, &target, &turn, now);
            if let Some(item) = items
                .iter()
                .find(|q| q.kind == "approval" && q.key == j.key)
            {
                let can = d.can_decide(item);
                let permit = r.tokens.get(("inline", &target, item, can));
                card["permit"] = json!(permit);
                card["detail"] = json!(bounded(&item.desc(&d.cfg), 256));
                card["wait"] = json!(bounded(&duration(now - item.at), 16));
                card["danger"] = json!(item.high);
                card["can_decide"] = json!(can);
                if can {
                    let since = r.inline.get(&permit).map(|p| p.1).unwrap_or(tick);
                    inline.insert(permit, (item.clone(), since));
                }
            }
            cards.push(card)
        }
        r.inline = inline;
        let pages = items.len().div_ceil(4).max(1);
        if r.page > pages || r.page == 0 {
            r.page = 1
        }
        for item in items.iter().skip((r.page - 1) * 4).take(4) {
            let target = r.tokens.get(("queue", item));
            let wait = if item.stale() {
                String::new()
            } else {
                bounded(&duration(now - item.at), 16)
            };
            requests.push(json!({"app":item.key.app,"kind":item.kind,"target":target,"stale":item.stale(),"title":bounded(&item.desc(&d.cfg),144),"elapsed":wait}));
            r.rows.insert(target, item.clone());
        }
        r.tokens.finish();
        let current = r.rows.get(&r.selected).filter(|q| !q.stale());
        if current.is_none() {
            r.selected.clear()
        }
        let options = if current.is_some_and(|q| q.kind == "input" && d.can_decide(q)) {
            CHOICES.to_vec()
        } else {
            vec![]
        };
        let clock = if d.asleep {
            Default::default()
        } else {
            clock(&d.cfg, now, d.mock_clock)
        };
        let count = |kind: &str| items.iter().filter(|q| q.kind == kind).count();
        let mut state = json!({"demo":d.demo,"asleep":d.asleep,"clock":clock.time,"zone":clock.zone,"date":clock.date,
   "apps":cards,"requests":requests,"page":r.page,"pages":pages,"pending":count("approval"),"waiting":count("input"),"review":count("review"),
   "selected":r.selected,"detail":current.map(|q|bounded(&q.desc(&d.cfg),384)).unwrap_or_default(),"options":options,"high":current.is_some_and(|q|q.high)});
        let signature = stable(state.clone());
        if signature != self.last {
            self.rev = self.rev.wrapping_add(1).max(1);
            self.last = signature
        }
        state["rev"] = json!(self.rev);
        r.nav.remember(&state, tick);
        if let Some((target, code, at)) = &r.notice {
            if tick.saturating_sub(*at) < 2500
                && (r.apps.contains_key(target) || target == &r.selected)
            {
                state["focus_id"] = json!(self.notice_id);
                state["focus_code"] = json!(code);
                state["focus_target"] = json!(target)
            } else {
                r.notice = None
            }
        }
        state
    }

    pub fn handle(
        &mut self,
        d: &mut Dashboard,
        event: &Touch,
        tick: u64,
        now: i64,
        firmware: &str,
    ) -> Result<Effect, &'static str> {
        let state = self.snapshot(d, now, tick);
        if d.locked || d.offline || event.rev == 0 {
            return Err("锁屏或断开");
        }
        if wire::rev(&state) != event.rev && !self.r.nav.allows(event, tick) {
            return Err("版本过期或目标变化");
        }
        let t = &event.target;
        let v = event.value;
        if event.action == Action::Settings
            && t == "wake"
            && v == 1
            && d.asleep
            && d.cfg.wake
            && d.wake(tick)
        {
            return Ok(Effect::Updated);
        }
        if !d.interactive() {
            return Err("当前页面不可操作");
        }
        let r = &mut self.r;
        let app = r.apps.get(t).cloned();
        let q = r.rows.get(t).cloned();
        let result = match event.action {
            Action::Page if t == "pause" && v == 0 => {
                d.hold = tick + 1500;
                Some(Effect::Hold)
            }
            Action::Page if t == "queue" && v == 1 && state["pages"].as_u64().unwrap_or(1) > 1 => {
                r.page = r.page % state["pages"].as_u64().unwrap() as usize + 1;
                r.selected.clear();
                Some(Effect::Updated)
            }
            Action::Page if app.is_some() && matches!(v, 1..=3) => {
                let (key, index) = app.unwrap();
                let i = key.app;
                let jobs = &d.groups[i];
                match v {
                    2 => {
                        if r.detail.as_ref().is_none_or(|(k, _)| *k != key) {
                            r.opened = safe_review(d, &jobs[index])
                        }
                        r.detail = Some((key, tick + 3000));
                        return Ok(Effect::Hold);
                    }
                    3 => {
                        if r.detail.as_ref().is_some_and(|(k, _)| *k == key)
                            && matches!(firmware, "5.1.9" | "5.1.10" | "5.2.0")
                        {
                            d.leave_review(&key, r.opened, now)
                        }
                        r.detail = None;
                        r.opened = None;
                        d.select(&key, tick);
                        Some(Effect::Updated)
                    }
                    1 if jobs.len() > 1 => {
                        let j = &jobs[(index + 1) % jobs.len()];
                        if r.detail.as_ref().is_some_and(|(k, _)| k.app == i) {
                            r.opened = safe_review(d, j);
                            r.detail = Some((j.key.clone(), tick + 3000))
                        } else {
                            d.cycles[i].pick(j, tick)
                        }
                        Some(Effect::Updated)
                    }
                    _ => None,
                }
            }
            Action::Page if v == 0 && q.as_ref().is_some_and(|x| !x.stale()) => {
                r.selected = t.clone();
                r.since = tick;
                Some(Effect::Updated)
            }
            Action::FocusSession | Action::FocusApp if v == 0 => {
                let key = if event.action == Action::FocusSession {
                    app.map(|(k, _)| k)
                } else {
                    q.filter(|q| !q.stale() && *t == r.selected).map(|q| q.key)
                };
                if let Some(key) = key.filter(|k| d.find(k).is_some_and(|j| d.can_focus(j))) {
                    Some(Effect::Focus(key, t.clone()))
                } else {
                    self.notify(t.clone(), 6, tick);
                    None
                }
            }
            Action::Request if d.demo && event.rev == self.rev => {
                if let Some((item, since)) = r.inline.get(t) {
                    d.decide(item, v, tick.saturating_sub(*since), now)
                        .then_some(Effect::Updated)
                } else if let Some(item) = q.filter(|_| *t == r.selected) {
                    if d.decide(&item, v, tick.saturating_sub(r.since), now) {
                        r.selected.clear();
                        Some(Effect::Updated)
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
            _ => None,
        };
        if result.is_some() {
            d.last = tick
        }
        result.ok_or("目标或操作已失效")
    }
}
