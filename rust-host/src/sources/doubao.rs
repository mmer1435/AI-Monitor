//! Doubao desktop agent trajectories. A plain chat never starts a job.
//! The file stamp advances only on a complete, work-related record.
use super::*;
use regex_lite::Regex;
use std::sync::LazyLock;
#[derive(Clone)]
struct Call {
    id: String,
    name: String,
    subject: String,
    number: String,
    state: String,
}
#[derive(Default, Clone)]
pub(super) struct Checklist {
    calls: Vec<Call>,
    tasks: Vec<(String, Step)>,
    created: usize,
    count: u64,
    active: bool,
    final_reply: bool,
    replied: bool,
    overflow: bool,
    questions: Vec<Request>,
}
pub(crate) fn receipt_number(text: &str, verb: &str) -> Option<String> {
    static NUM: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:#|id[=：: ]+|任务[ ：:#]*|task[ :#]*)([0-9]{1,5})\b").unwrap()
    });
    if text.len() > 65536 || !text.to_ascii_lowercase().contains(verb) {
        return None;
    }
    Some(NUM.captures(text)?.get(1)?.as_str().to_string())
}
impl Checklist {
    pub(super) fn call(&mut self, key: &str, f: &V, t: i64) {
        let name = string(&f["name"]);
        if name.is_empty() || key.is_empty() || key.len() > 512 || name.len() > 180 {
            return;
        }
        self.active = true;
        self.count += 1;
        self.creates_if(name);
        let mut call = Call {
            id: key.into(),
            name: name.into(),
            subject: String::new(),
            number: String::new(),
            state: String::new(),
        };
        match name {
            "TaskCreate" | "TaskUpdate" => {
                let data = parsed(&f["arguments"]);
                call.subject = clean(string(&data["subject"]));
                call.number = id(&data["taskId"]);
                call.state = clip(string(&data["status"]), 40)
            }
            "interaction.ask" if self.questions.len() < 128 => {
                let data = parsed(&f["arguments"]);
                self.questions
                    .push(Request::question(key, t, &data["questions"]))
            }
            _ => {}
        }
        self.calls.retain(|c| c.id != key);
        if self.calls.len() < 512 {
            self.calls.push(call)
        } else {
            self.overflow = true
        }
    }
    fn creates_if(&mut self, name: &str) {
        self.created += usize::from(name == "TaskCreate")
    }
    pub(super) fn receipt(&mut self, key: &str, text: &str) {
        self.replied = false;
        self.questions.retain(|q| q.id != key);
        let Some(i) = self.calls.iter().position(|c| c.id == key) else {
            return;
        };
        let c = self.calls.remove(i);
        let (number, state) = match c.name.as_str() {
            "TaskCreate" => {
                let Some(n) = receipt_number(text, "created") else {
                    return;
                };
                (n, StepState::Todo)
            }
            "TaskUpdate"
                if matches!(
                    c.state.as_str(),
                    "completed" | "done" | "pending" | "in_progress"
                ) && receipt_number(text, "updated").as_ref() == Some(&c.number) =>
            {
                (c.number, StepState::from_str_code(&c.state))
            }
            _ => return,
        };
        if let Some((_, s)) = self.tasks.iter_mut().find(|(n, _)| n == &number) {
            s.state = state
        } else if self.tasks.len() < 512 {
            self.tasks.push((
                number,
                Step {
                    label: if c.subject.is_empty() {
                        "任务步骤".into()
                    } else {
                        c.subject
                    },
                    state,
                },
            ))
        } else {
            self.overflow = true
        }
    }
    pub(super) fn steps(&self, j: &mut Job) {
        j.steps = self.tasks.iter().map(|(_, s)| s.clone()).collect();
        j.recount()
    }
}
pub(super) fn apply(c: &mut Cursor, v: &V, mtime: i64) {
    let s = &mut c.track;
    match string(&v["role"]) {
        "user" => {
            *s = Checklist::default();
            if c.j.state != Status::Done {
                c.j = Job::new(2, c.j.key.sid.clone())
            }
            return;
        }
        "assistant" => {
            let mut called = false;
            for call in v["tool_calls"].as_array().into_iter().flatten() {
                let key = string(&call["id"]);
                let f = &call["function"];
                if key.trim().is_empty() || string(&f["name"]).trim().is_empty() {
                    continue;
                }
                called = true;
                s.call(key, f, mtime)
            }
            s.final_reply = !called;
            s.replied = !called && s.calls.is_empty() && !string(&v["content"]).trim().is_empty();
            if !called {
                s.calls.clear();
                s.questions.clear()
            }
        }
        "tool" => s.receipt(string(&v["tool_call_id"]), string(&v["content"])),
        _ => return,
    }
    if !s.active {
        return;
    }
    let j = &mut c.j;
    j.updated = mtime;
    j.tools = Some(s.count);
    j.requests = s.questions.clone();
    j.title.clear();
    s.steps(j);
    if s.replied
        && !s.overflow
        && s.created > 0
        && s.created == s.tasks.len()
        && j.steps.iter().all(|x| x.state == StepState::Done)
    {
        j.state = Status::Done;
        j.title = "清单已完成，已收到回复".into();
        j.source = "豆包 · 清单完成并收到回复，时间取轨迹更新时间";
    } else {
        j.source = "豆包 · 轨迹有更新，缺少结束事件";
        j.state = if !j.requests.is_empty() {
            Status::Input
        } else if !s.final_reply && s.count > 0 {
            j.title = "正在工作中".into();
            Status::Run
        } else {
            Status::Unknown
        }
    }
}
