mod common;
use ai_monitor::{
    model::*,
    now_ms,
    sources::{Cursor, Fold, LiveReader},
};
use common::*;
use serde_json::json;
use std::{fs, io::Write, sync::atomic::AtomicBool};
fn read(r: &mut LiveReader) -> Vec<Job> {
    let b = r.read(&[], &AtomicBool::new(false)).unwrap();
    assert!(!b.failed, "source {}", r.app);
    b.jobs
}
#[test]
fn five_apps_two_sessions_incremental() {
    let dir = Sandbox::new();
    let t = now_ms() - 1200;
    ten(&dir.0, t, false);
    let mut readers: Vec<_> = (0..5).map(|i| LiveReader::new(&dir.0, i)).collect();
    for r in &mut readers {
        let rows = read(r);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|j| j.state == Status::Run));
        assert_eq!(r.read(&[], &AtomicBool::new(false)).unwrap().parsed, 0)
    }
    ten(&dir.0, t + 1000, true);
    for r in &mut readers {
        let rows = read(r);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|j| j.state == Status::Done), "{}", r.app)
    }
}
#[test]
fn half_frame_then_complete_all_sources() {
    let dir = Sandbox::new();
    let t = now_ms() - 2000;
    for i in 0..5 {
        emit(&dir.0, i, "one", t, false);
        let mut r = LiveReader::new(&dir.0, i);
        assert_eq!(read(&mut r)[0].state, Status::Run);
        let p = path(&dir.0, i, "one");
        let end = bytes(i, &task("one", i, t + 100, true));
        let split = end.len() - 4;
        append(&p, &end[..split]);
        assert_ne!(read(&mut r)[0].state, Status::Done);
        append(&p, &end[split..]);
        assert_eq!(read(&mut r)[0].state, Status::Done)
    }
}
#[test]
fn large_images_and_file_over_64_mib() {
    let dir = Sandbox::new();
    let t = now_ms() - 1000;
    for i in 0..5 {
        emit(&dir.0, i, "one", t, false);
        let p = path(&dir.0, i, "one");
        let payload = json!({"image":"a".repeat(2_100_000),"role":"other"});
        append(&p, &bytes(i, &[payload]));
        if i == 0 {
            let mut f = fs::OpenOptions::new().append(true).open(&p).unwrap();
            f.write_all(b"{\"body\":\"").unwrap();
            let chunk = vec![b'x'; 65536];
            for _ in 0..1024 {
                f.write_all(&chunk).unwrap()
            }
            f.write_all(b"\\\"inside\"}\n").unwrap();
            assert!(f.metadata().unwrap().len() > 64 * 1024 * 1024)
        }
        emit(&dir.0, i, "one", t + 100, true);
        let mut r = LiveReader::new(&dir.0, i);
        assert_eq!(read(&mut r)[0].state, Status::Done);
    }
}
#[test]
fn cancellation_and_rewrite() {
    let dir = Sandbox::new();
    let t = now_ms();
    emit(&dir.0, 3, "one", t - 4000, false);
    let mut r = LiveReader::new(&dir.0, 3);
    assert!(r.read(&[], &AtomicBool::new(true)).is_err());
    assert_eq!(read(&mut r)[0].start(), t - 4000);
    emit(&dir.0, 3, "one", t - 1000, false);
    emit(&dir.0, 3, "one", t - 500, true);
    assert_eq!(read(&mut r)[0].start(), t - 1000);
}
#[test]
fn malformed_only_affects_its_source() {
    let dir = Sandbox::new();
    let t = now_ms();
    ten(&dir.0, t, false);
    append(&path(&dir.0, 0, "bad"), b"{}\n{bad}\n");
    let b = LiveReader::new(&dir.0, 0)
        .read(&[], &AtomicBool::new(false))
        .unwrap();
    assert!(b.failed);
    assert_eq!(b.jobs.len(), 2);
    assert_eq!(read(&mut LiveReader::new(&dir.0, 1)).len(), 2)
}
#[test]
fn codex_child_cannot_inherit_parent_identity() {
    let mut rows = task("child", 0, 1000, false);
    rows[0]["payload"]["source"] = json!({"subagent":{}});
    rows.extend(task("parent", 0, 2000, false));
    assert!(cursor(0, &rows).is_none());
    let mut rows = task("first", 0, 1000, false);
    rows.insert(1, json!({"type":"session_meta","payload":{"id":"second"}}));
    assert_eq!(cursor(0, &rows).unwrap().key.sid, "first")
}
#[test]
fn codex_acknowledgement_is_not_an_answer() {
    let mut rows = task("one", 0, 1000, false);
    rows.extend([
        ask(1200, "a", 2),
        ask(1300, "b", 1),
        codex(
            1400,
            json!({"type":"function_call_output","call_id":"a","output":"{\"accepted\":true}"}),
        ),
        answer(1500, "a", 1),
    ]);
    let j = cursor(0, &rows).unwrap();
    assert_eq!(j.requests.len(), 2);
    assert_eq!(j.requests[0].labels.len(), 1);
    rows.push(answer(1600, "b", 0));
    assert_eq!(cursor(0, &rows).unwrap().requests.len(), 1);
    rows.extend([answer(1700, "a", 0), ask(1200, "a", 2)]);
    assert!(cursor(0, &rows).unwrap().requests.is_empty())
}
#[test]
fn codex_cancel_and_end() {
    for value in [
        json!({"accepted":false}),
        json!({"canceled":true}),
        json!({"status":"cancelled"}),
    ] {
        let mut rows = task("one", 0, 1000, false);
        rows.extend([
            ask(1200, "a", 1),
            codex(
                1250,
                json!({"type":"function_call_output","call_id":"a","output":value}),
            ),
        ]);
        assert!(cursor(0, &rows).unwrap().requests.is_empty());
        rows.push(ask(1600, "b", 1));
        rows.extend(task("one", 0, 2000, true));
        assert_eq!(cursor(0, &rows).unwrap().state, Status::Done)
    }
}
#[test]
fn codex_usage_plan_same_second_and_stale_turn() {
    let mut rows = task("one", 0, 1000, false);
    rows.extend([
  codex(1100,json!({"type":"function_call","name":"update_plan","arguments":{"plan":[{"step":"准备","status":"completed"},{"step":"执行","status":"in_progress"}]}})),
  codex(1200,json!({"type":"token_count","info":{"total_token_usage":{"total_tokens":88}}})),
  codex(1300,json!({"type":"task_complete","turn_id":"earlier"}))]);
    let j = cursor(0, &rows).unwrap();
    assert_eq!(
        (j.state, j.step, j.total, j.tools, j.tokens),
        (Status::Run, 2, 2, Some(1), Some(88))
    );
    rows.push(codex(
        1540,
        json!({"type":"task_complete","completed_at":1}),
    ));
    let j = cursor(0, &rows).unwrap();
    assert_eq!(
        (j.end, j.stamp(), j.elapsed(2000)),
        (1000, 1540, "00:00".into())
    );
}
#[test]
fn dsh_receipts_child_and_plan() {
    let mut rows =
        vec![json!({"type":"model/selection","time":800,"data":{"turn":1,"model":"Fast"}})];
    rows.extend(task("one", 1, 1000, false));
    let usage = json!({"type":"assistant/message","time":1200,"seq":2,"data":{"turn":1,"usage":{"totalTokens":234}}});
    rows.extend([usage.clone(),usage,json!({"type":"todo/write","time":1300,"data":{"todos":[{"content":"样例","status":"in_progress"}]}}),
  json!({"type":"approval/asked","time":1350,"data":{"id":"op","toolName":"local"}})]);
    let j = cursor(1, &rows).unwrap();
    assert_eq!(
        (j.state, j.model, j.tokens, j.step),
        (Status::Approve, "Fast".to_owned(), Some(234), 1)
    );
    rows.push(json!({"type":"approval/decided","time":1400,"data":{"id":"op"}}));
    assert_eq!(cursor(1, &rows).unwrap().state, Status::Run);
    rows.push(json!({"type":"session","delegationDepth":2}));
    assert!(cursor(1, &rows).is_none())
}
#[test]
fn dsh_choice_lifecycle() {
    let mut rows = task("one", 1, 1000, false);
    rows.push(json!({"type":"tool/call","time":1250,"data":{"name":"ask_user_question","callId":"x","arguments":{"questions":[{"question":"继续"}]}}}));
    assert_eq!(cursor(1, &rows).unwrap().state, Status::Input);
    rows.push(json!({"type":"tool/result","time":1400,"data":{"message":{"toolCallId":"x"}}}));
    assert_eq!(cursor(1, &rows).unwrap().state, Status::Run)
}
#[test]
fn doubao_final_reply_required_and_chat_excluded() {
    let ordinary = [
        json!({"role":"user"}),
        json!({"role":"assistant","content":"ordinary"}),
    ];
    assert!(cursor(2, &ordinary).is_none());
    let mut rows = task("one", 2, 1000, false);
    let mut end = task("one", 2, 2000, true);
    let reply = end.pop().unwrap();
    rows.extend(end);
    assert_ne!(cursor(2, &rows).unwrap().state, Status::Done);
    rows.push(reply);
    let mut c = Cursor::new(2, "one".into());
    for row in &rows {
        c.apply(row, 2000)
    }
    assert_eq!(c.job().unwrap().state, Status::Done);
    for row in &ordinary {
        c.apply(row, 4000)
    }
    assert_eq!(c.job().unwrap().updated, 2000)
}
#[test]
fn doubao_question_and_incomplete() {
    let mut rows = task("one", 2, 1000, false);
    rows.push(json!({"role":"assistant","tool_calls":[{"id":"ask","function":{"name":"interaction.ask"}}]}));
    assert_eq!(cursor(2, &rows).unwrap().state, Status::Input);
    rows.push(json!({"role":"assistant","content":"ok"}));
    assert_eq!(cursor(2, &rows).unwrap().state, Status::Unknown)
}
#[test]
fn kimi_owner_and_inputs() {
    let rows = vec![
        json!({"type":"turn.prompt","time":1000,"agentId":"a"}),
        json!({"type":"usage.record","time":1100,"usage":{"a":8,"b":5,"c":true},"model":"demo"}),
        json!({"type":"interaction.request","id":"x","kind":"approval","time":1200}),
        json!({"type":"turn.ended","agentId":"b","time":1300,"reason":"completed"}),
    ];
    let j = cursor(3, &rows).unwrap();
    assert_eq!(
        (j.state, j.tokens, j.model),
        (Status::Approve, Some(13), "demo".to_owned())
    )
}
#[test]
fn workbuddy_provider_usage_once_and_terminal() {
    let mut rows = task("one", 4, 1000, false);
    let event = json!({"type":"message","role":"assistant","timestamp":1200,"id":"l","providerData":{"usage":{"totalTokens":1234},"conversationRequestId":"one","model":"fast"}});
    rows.extend([
        event.clone(),
        event,
        json!({"type":"function_call","name":"AskUserQuestion","callId":"a","timestamp":1300}),
    ]);
    let j = cursor(4, &rows).unwrap();
    assert_eq!(
        (j.state, j.model, j.tokens),
        (Status::Input, "fast".to_owned(), Some(1234))
    );
    rows.extend(task("one", 4, 2000, true));
    assert!(cursor(4, &rows).unwrap().requests.is_empty())
}
#[test]
fn labels_redacted() {
    for s in [
        "https://example.invalid",
        "API_key = sample",
        "Bearer abc",
        "sk-foo",
        "test@x",
        "口令 密码",
    ] {
        assert!(clean(s).is_empty())
    }
    let q = Request::question(
        "a",
        1,
        &json!([{"title":"D:\\private"},{"title":"138 0000 0000"}]),
    );
    assert!(q.labels.iter().all(|p| p.1.is_empty()))
}
