//! An independent event reducer for F8. It shares bounded byte/framing
//! readers and time/identity primitives, not the five production reducers.
//! It retains progress numbers and request identities, never labels or answers.
use super::*;
use std::collections::HashMap;
#[derive(Clone)]
struct Call {
    create: bool,
    number: String,
    state: StepState,
    valid: bool,
}
#[derive(Clone)]
pub struct Reference {
    job: Job,
    child: bool,
    identified: bool,
    owner: String,
    seq: i64,
    asks: HashMap<String, HashSet<usize>>,
    closed: VecDeque<u64>,
    calls: HashMap<String, Call>,
    tasks: Vec<(String, StepState)>,
    created: usize,
    work: bool,
    waiting: HashSet<String>,
    usage: HashSet<u64>,
}
impl Fold for Reference {
    fn new(app: App, sid: String) -> Self {
        Self {
            job: Job::new(app, sid),
            child: false,
            identified: false,
            owner: String::new(),
            seq: -1,
            asks: HashMap::new(),
            closed: VecDeque::new(),
            calls: HashMap::new(),
            tasks: vec![],
            created: 0,
            work: false,
            waiting: HashSet::new(),
            usage: HashSet::new(),
        }
    }
    fn excluded(&self) -> bool {
        self.child
    }
    fn apply(&mut self, v: &V, mtime: i64) {
        if self.child {
            return;
        }
        match self.job.app() {
            0 => self.codex(v),
            1 => self.dsh(v),
            2 => self.doubao(v, mtime),
            3 => self.kimi(v),
            4 => self.buddy(v),
            _ => {}
        }
    }
    fn job(&self) -> Option<Job> {
        if self.child || self.job.updated == 0 || self.job.app() != 2 && self.job.start() == 0 {
            return None;
        }
        let mut j = self.job.clone();
        if !j.requests.is_empty() && j.end == 0 {
            j.state = if j.requests.iter().any(|q| q.kind == Kind::Approval) {
                Status::Approve
            } else {
                Status::Input
            };
        }
        Some(j)
    }
}
impl Reference {
    fn start(&mut self, t: i64, turn: String) -> bool {
        let j = &self.job;
        if t <= 0
            || t < j.start()
            || t < j.end
            || j.start() > 0
                && (turn == j.key.turn && !turn.is_empty() || turn.is_empty() && t == j.start())
        {
            return false;
        }
        self.job = Job::new(j.app(), j.key.sid.clone());
        self.job.updated = t;
        self.job.key.start = t;
        self.job.key.turn = turn;
        self.job.state = Status::Run;
        self.job.tools = Some(0);
        self.asks.clear();
        self.closed.clear();
        self.tasks.clear();
        self.calls.clear();
        self.usage.clear();
        true
    }
    fn live(&mut self, t: i64, turn: &str) -> bool {
        let j = &mut self.job;
        if j.start() == 0
            || t < j.start()
            || j.end != 0
            || !turn.is_empty() && !j.key.turn.is_empty() && j.key.turn != turn
        {
            return false;
        }
        j.updated = j.updated.max(t);
        true
    }
    fn end(&mut self, at: Stamp, state: Status) {
        if at < self.job.start() {
            return;
        }
        let j = &mut self.job;
        j.updated = at;
        j.end = at;
        j.state = state;
        j.requests.clear();
        if state == Status::Done {
            j.step = j.total
        }
    }
    fn tool(&mut self) {
        self.job.tools = Some(self.job.tools.unwrap_or_default() + 1)
    }
    fn ask(&mut self, key: String, at: i64, kind: Kind, n: usize) {
        if key.is_empty()
            || self.closed.contains(&hash(&key))
            || self.asks.contains_key(&key)
            || self.asks.len() >= 128
        {
            return;
        }
        self.asks
            .insert(key.clone(), (0..n.clamp(1, 129)).collect());
        self.job.requests.push(Request {
            id: key,
            at,
            kind,
            labels: vec![],
            incomplete: vec![],
        });
    }
    fn close(&mut self, key: &str) {
        if self.asks.remove(key).is_some() {
            self.job.requests.retain(|q| q.id != key);
            if self.job.app() == 0 && key != "async" {
                self.closed.push_back(hash(key));
                if self.closed.len() > 128 {
                    self.closed.pop_front();
                }
            }
        }
    }
    fn progress(&mut self, items: &V) {
        let Some(list) = items.as_array() else { return };
        self.job.total = list.len();
        self.job.step = list
            .iter()
            .position(|v| v["status"] == "in_progress")
            .map(|n| n + 1)
            .unwrap_or_else(|| {
                list.iter()
                    .filter(|v| matches!(string(&v["status"]), "done" | "completed"))
                    .count()
            })
    }
    fn codex(&mut self, v: &V) {
        let e = &v["payload"];
        match string(&v["type"]) {
            "session_meta" => {
                if !self.identified {
                    self.identified = true;
                    self.child = e["source"].get("subagent").is_some()
                        || !id(&e["parent_thread_id"]).is_empty();
                    let name = id(&e["id"]);
                    if !name.is_empty() {
                        self.job.key.sid = name
                    }
                }
                return;
            }
            "response_item" | "event_msg" => {}
            _ => return,
        }
        let t = iso(&v["timestamp"]);
        let turn = id(&e["turn_id"]);
        let k = string(&e["type"]);
        if k == "task_started" {
            self.start(seconds(&e["started_at"], t), turn);
            return;
        }
        if !self.live(t, &turn) {
            return;
        }
        let cid = string(&e["call_id"]);
        let cid = if cid.is_empty() { "async" } else { cid };
        match k {
            "task_complete" | "turn_aborted" => {
                let at = seconds(&e["completed_at"], t);
                self.end(
                    at,
                    if k == "task_complete" {
                        Status::Done
                    } else {
                        Status::Stopped
                    },
                );
                if at % 1000 == 0 && t >= at && t - at < 1000 {
                    self.job.updated = t
                }
            }
            "function_call" | "custom_tool_call" => {
                self.tool();
                match string(&e["name"]) {
                    "request_user_input_async" => self.ask(
                        cid.into(),
                        t,
                        Kind::Input,
                        parsed(&e["arguments"])["questions"]
                            .as_array()
                            .map_or(1, Vec::len),
                    ),
                    "update_plan" => self.progress(&parsed(&e["arguments"])["plan"]),
                    _ => {}
                }
            }
            "function_call_output" if self.asks.contains_key(cid) => {
                let ack = parsed(&e["output"]);
                if ack["accepted"] == false
                    || ack["cancelled"] == true
                    || ack["canceled"] == true
                    || matches!(
                        string(&ack["status"]),
                        "cancelled" | "canceled" | "rejected"
                    )
                {
                    self.close(cid)
                }
            }
            "message" if e["role"] == "user" => {
                for row in e["content"].as_array().into_iter().flatten() {
                    let text = string(&row["text"]).trim_start();
                    if !text.starts_with("<send_user_message_question_reply>") {
                        continue;
                    }
                    self.close("async");
                    for (call, n) in codex::reply_ids(text) {
                        if let Some(set) = self.asks.get_mut(&call) {
                            set.remove(&n);
                            if set.is_empty() {
                                self.close(&call)
                            }
                        }
                    }
                }
            }
            "token_count" => {
                if let Some(n) = e["info"]["total_token_usage"]["total_tokens"].as_u64() {
                    self.job.tokens = Some(n)
                }
            }
            _ => {}
        }
    }
    fn dsh(&mut self, v: &V) {
        let k = string(&v["type"]);
        let d = &v["data"];
        let t = timestamp(&v["time"]);
        let turn = id(&d["turn"]);
        if k == "session" && v["delegationDepth"].as_i64().unwrap_or_default() > 0 {
            self.child = true;
            return;
        }
        if !matches!(
            k,
            "session"
                | "turn/start"
                | "turn/end"
                | "request/context"
                | "model/selection"
                | "step/start"
                | "step/end"
                | "tool/call"
                | "tool/result"
                | "assistant/message"
                | "approval/asked"
                | "approval/decided"
                | "todo/write"
                | "llm/retry"
                | "llm/retry-started"
        ) {
            return;
        }
        if let Some(seq) = v["seq"].as_i64() {
            if seq <= self.seq {
                return;
            }
            self.seq = seq
        }
        if k == "turn/start" {
            self.start(t, turn);
            return;
        }
        if !self.live(t, &turn) {
            return;
        }
        match k {
            "turn/end" => self.end(
                t,
                match string(&d["reason"]["kind"]) {
                    "completed" => Status::Done,
                    "aborted" | "interrupted" => Status::Stopped,
                    "error" => Status::Failed,
                    _ => Status::Unknown,
                },
            ),
            "approval/asked" => self.ask(id(&d["id"]), t, Kind::Approval, 1),
            "approval/decided" => self.close(&id(&d["id"])),
            "tool/call" => {
                self.tool();
                if d["name"] == "ask_user_question" {
                    self.ask(id(&d["callId"]), t, Kind::Input, 1)
                }
            }
            "tool/result" => {
                self.close(&id(&d["message"]["toolCallId"]));
                self.job.state = Status::Run
            }
            "step/start" => self.job.state = Status::Run,
            "llm/retry" | "llm/retry-started" => self.job.state = Status::Retry,
            "todo/write" => self.progress(&d["todos"]),
            "assistant/message"
                if v["seq"].is_i64() && !turn.is_empty() && turn == self.job.key.turn =>
            {
                self.job.add_usage(d["usage"]["totalTokens"].as_u64())
            }
            _ => {}
        }
    }
    fn kimi(&mut self, v: &V) {
        let k = string(&v["type"]);
        let t = timestamp(&v["time"]);
        let owner = id(&v["agentId"]);
        let turn = id(&v["turnId"]);
        if !self.owner.is_empty() && !owner.is_empty() && self.owner != owner {
            return;
        }
        if k == "turn.prompt" {
            if self.owner.is_empty() {
                self.owner = owner
            }
            self.start(t, turn);
            return;
        }
        if !self.live(t, &turn) {
            return;
        }
        match k {
            "turn.ended" => self.end(
                t,
                match string(&v["reason"]) {
                    "failed" => Status::Failed,
                    "completed" => Status::Done,
                    "cancelled" => Status::Stopped,
                    _ => Status::Unknown,
                },
            ),
            "interaction.request" => match string(&v["kind"]) {
                "approval" => self.ask(id(&v["id"]), t, Kind::Approval, 1),
                "choice" | "ask_user" | "question" => self.ask(id(&v["id"]), t, Kind::Input, 1),
                _ => {}
            },
            "interaction.resolved" => self.close(&id(&v["id"])),
            "tools.update_store" if v["key"] == "todo" => self.progress(&v["value"]),
            "context.append_loop_event" if v["event"]["type"] == "tool.call" => self.tool(),
            "usage.record" => {
                if let Some(obj) = v["usage"].as_object() {
                    for n in obj.values() {
                        self.job.add_usage(n.as_u64())
                    }
                }
            }
            _ => {}
        }
    }
    fn task(&mut self, f: &V, cid: String) {
        let is_create = f["name"] == "TaskCreate";
        if !is_create && f["name"] != "TaskUpdate" || cid.is_empty() || self.calls.len() >= 512 {
            return;
        }
        if is_create {
            self.created += 1
        }
        let a = parsed(&f["arguments"]);
        let code = string(&a["status"]);
        self.calls.insert(
            cid,
            Call {
                create: is_create,
                number: id(&a["taskId"]),
                state: StepState::from_str_code(code),
                valid: matches!(code, "pending" | "done" | "completed" | "in_progress"),
            },
        );
    }
    fn receipt(&mut self, cid: &str, s: &str) {
        let Some(c) = self.calls.remove(cid) else {
            return;
        };
        let Some(num) = doubao::receipt_number(s, if c.create { "created" } else { "updated" })
        else {
            return;
        };
        if !c.create && (!c.valid || num != c.number) {
            return;
        }
        let state = if c.create { StepState::Todo } else { c.state };
        if let Some(item) = self.tasks.iter_mut().find(|(n, _)| n == &num) {
            item.1 = state
        } else if self.tasks.len() < 512 {
            self.tasks.push((num, state))
        }
        self.job.total = self.tasks.len();
        self.job.step = self
            .tasks
            .iter()
            .position(|x| x.1 == StepState::Run)
            .map(|n| n + 1)
            .unwrap_or_else(|| self.tasks.iter().filter(|x| x.1 == StepState::Done).count())
    }
    fn buddy(&mut self, v: &V) {
        let t = timestamp(&v["timestamp"]);
        let sid = id(&v["sessionId"]);
        if !sid.is_empty() && sid != self.job.key.sid {
            return;
        }
        let k = string(&v["type"]);
        let d = &v["providerData"];
        let mut turn = id(&d["conversationRequestId"]);
        if k == "message" && v["role"] == "user" {
            if d["startsNewUserRequest"] != false {
                self.start(t, turn);
            }
            return;
        }
        if k == "acp-terminal-state" {
            for x in ["rootRequestId", "requestId"] {
                if !id(&v[x]).is_empty() {
                    turn = id(&v[x]);
                    break;
                }
            }
        }
        if !self.live(t, &turn) {
            return;
        }
        let cid = id(&v["callId"]);
        match k {
            "function_call" => {
                self.tool();
                if v["name"] == "AskUserQuestion" {
                    self.ask(cid, t, Kind::Input, 1)
                } else {
                    self.task(v, cid)
                }
            }
            "function_call_result" => {
                self.close(&cid);
                if v["status"] == "completed" {
                    let out = parsed(&v["output"]);
                    self.receipt(
                        &cid,
                        out["text"]
                            .as_str()
                            .or(v["output"].as_str())
                            .unwrap_or_default(),
                    )
                }
            }
            "acp-terminal-state" => self.end(
                t,
                match string(&v["stopReason"]) {
                    "end_turn" => Status::Done,
                    "cancelled" => Status::Stopped,
                    "error" | "failed" => Status::Failed,
                    _ => Status::Unknown,
                },
            ),
            "message"
                if !turn.is_empty() && turn == self.job.key.turn && v["role"] == "assistant" =>
            {
                let uid = string(&v["id"]);
                if !uid.is_empty()
                    && d["usage"]["totalTokens"].is_u64()
                    && self.usage.len() <= 512
                    && self.usage.insert(hash(uid))
                {
                    if self.usage.len() > 512 {
                        self.job.tokens = None
                    } else {
                        self.job.add_usage(d["usage"]["totalTokens"].as_u64())
                    }
                }
            }
            _ => {}
        }
    }
    fn doubao(&mut self, v: &V, t: i64) {
        if v["role"] == "user" {
            self.created = 0;
            self.calls.clear();
            self.tasks.clear();
            self.waiting.clear();
            self.asks.clear();
            self.work = false;
            if self.job.state != Status::Done {
                self.job = Job::new(2, self.job.key.sid.clone())
            }
            return;
        }
        let mut reply = false;
        if v["role"] == "assistant" {
            let mut issued = 0;
            for call in v["tool_calls"].as_array().into_iter().flatten() {
                let key = id(&call["id"]);
                let f = &call["function"];
                if key.is_empty() || string(&f["name"]).is_empty() {
                    continue;
                }
                if !self.work {
                    self.job = Job::new(2, self.job.key.sid.clone())
                }
                self.work = true;
                issued += 1;
                self.tool();
                if self.waiting.len() < 513 {
                    self.waiting.insert(key.clone());
                }
                self.task(f, key.clone());
                if f["name"] == "interaction.ask" {
                    self.ask(key, t, Kind::Input, 1)
                }
            }
            if issued == 0 && self.work {
                reply = true;
                self.asks.clear();
                self.job.requests.clear();
                self.job.state = if !string(&v["content"]).trim().is_empty()
                    && self.waiting.is_empty()
                    && self.created > 0
                    && self.created == self.tasks.len()
                    && self.tasks.iter().all(|p| p.1 == StepState::Done)
                {
                    Status::Done
                } else {
                    Status::Unknown
                }
            }
        } else if v["role"] == "tool" {
            let key = id(&v["tool_call_id"]);
            self.waiting.remove(&key);
            self.close(&key);
            self.receipt(&key, string(&v["content"]))
        } else {
            return;
        }
        if self.work {
            self.job.updated = t;
            if !reply {
                self.job.state = Status::Run
            }
        }
    }
}
