#![allow(dead_code)]
use ai_monitor::{model::*, sources::root};
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};
pub struct Sandbox(pub PathBuf);
impl Sandbox {
    pub fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "aim-rs-fixture-{}-{}-{}",
            std::process::id(),
            ai_monitor::now_ms(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
}
impl Drop for Sandbox {
    fn drop(&mut self) {
        if self.0.parent() == Some(std::env::temp_dir().as_path())
            && self
                .0
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("aim-rs-fixture-")
        {
            fs::remove_dir_all(&self.0).unwrap();
            assert!(!self.0.exists())
        }
    }
}
pub fn iso(at: Stamp) -> String {
    chrono::DateTime::from_timestamp_millis(at)
        .unwrap()
        .to_rfc3339()
}
pub fn path(home: &Path, i: usize, sid: &str) -> PathBuf {
    root(home, i).join(match i {
        0 => format!("{sid}.jsonl"),
        1 => format!("{sid}/input.zstd"),
        2 => format!("{sid}/agents/main/system/trajectory.jsonl"),
        3 => format!("test/{sid}/agents/root/wire.jsonl"),
        _ => format!("test/{sid}.jsonl"),
    })
}
pub fn append(path: &Path, data: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap()
        .write_all(data)
        .unwrap()
}
pub fn bytes(app: usize, events: &[Value]) -> Vec<u8> {
    let mut data = vec![];
    for v in events {
        serde_json::to_writer(&mut data, v).unwrap();
        data.push(10)
    }
    if app == 1 {
        ruzstd::encoding::compress_to_vec(&data[..], ruzstd::encoding::CompressionLevel::Fastest)
    } else {
        data
    }
}
pub fn task(sid: &str, i: usize, t: i64, end: bool) -> Vec<Value> {
    match i {
        0 => {
            let mut a = vec![];
            if !end {
                a.push(json!({"type":"session_meta","payload":{"id":sid}}))
            }
            a.push(json!({"type":"event_msg","timestamp":iso(t),"payload":{"type":if end{"task_complete"}else{"task_started"},"turn_id":"one"}}));
            a
        }
        1 => vec![
            json!({"type":if end{"turn/end"}else{"turn/start"},"time":t,"data":{"turn":1,"reason":{"kind":"completed"}}}),
        ],
        2 => {
            let name = if end { "TaskUpdate" } else { "TaskCreate" };
            let mut rows = vec![
                json!({"role":"assistant","tool_calls":[{"id":name,"function":{"name":name,"arguments":{"subject":"本地回放","taskId":"1","status":"completed"}}}]}),
                json!({"role":"tool","tool_call_id":name,"content":if end{"Task #1 updated"}else{"Task #1 created"}}),
            ];
            if end {
                rows.push(json!({"role":"assistant","content":"ok"}))
            } else {
                rows.insert(0, json!({"role":"user"}))
            }
            rows
        }
        3 => vec![
            json!({"type":if end{"turn.ended"}else{"turn.prompt"},"time":t,"turnId":"one","reason":"completed"}),
        ],
        _ => vec![
            json!({"type":if end{"acp-terminal-state"}else{"message"},"sessionId":sid,"timestamp":t,"role":"user","stopReason":"end_turn","providerData":{"conversationRequestId":"one"}}),
        ],
    }
}
pub fn emit(home: &Path, i: usize, sid: &str, t: i64, end: bool) {
    let p = path(home, i, sid);
    if !end && p.exists() {
        fs::write(&p, []).unwrap()
    }
    append(&p, &bytes(i, &task(sid, i, t, end)))
}
pub fn ten(home: &Path, t: i64, end: bool) {
    for app in 0..5 {
        for sid in ["sample-a", "sample-b"] {
            emit(home, app, sid, t, end)
        }
    }
}
pub fn cursor(i: usize, rows: &[Value]) -> Option<Job> {
    use ai_monitor::sources::{Cursor, Fold};
    let mut c = Cursor::new(i, "one".into());
    for row in rows {
        c.apply(row, ai_monitor::now_ms())
    }
    c.job()
}
pub fn codex(t: i64, p: Value) -> Value {
    json!({"timestamp":iso(t),"type":"response_item","payload":p})
}
pub fn ask(t: i64, id: &str, n: usize) -> Value {
    codex(
        t,
        json!({"type":"function_call","call_id":id,"name":"request_user_input_async","arguments":{"questions":vec![json!({"title":"继续处理吗","options":["继续","暂停"]});n]}}),
    )
}
pub fn answer(t: i64, id: &str, n: usize) -> Value {
    let v = json!([{"questionItemId":json!(["request_user_input_async",id,n]).to_string(),"answer":"ignored"}]);
    codex(
        t,
        json!({"type":"message","role":"user","content":[{"text":format!("<send_user_message_question_reply>{v}</send_user_message_question_reply>")}]}),
    )
}
pub fn run(app: usize, id: &str, t: Stamp) -> Job {
    let mut j = Job::new(app, id);
    assert!(j.begin(t, "1"));
    j
}
pub fn done(app: usize, id: &str, t: Stamp, end: Stamp) -> Job {
    let mut j = run(app, id, t);
    j.finish(end, Status::Done);
    j
}
