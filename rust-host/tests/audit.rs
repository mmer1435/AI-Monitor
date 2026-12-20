mod common;
use ai_monitor::{
    audit::{resources, Audit},
    model::*,
    now_ms,
    sources::{reference::Reference, Cursor, Fold, Reader},
};
use common::*;
use std::{fs, sync::atomic::AtomicBool};
#[test]
fn live_and_reference_match_real_files() {
    let tmp = Sandbox::new();
    let root = &tmp.0;
    let at = now_ms() - 2000;
    let mut a = Audit::new(root.clone(), root.clone());
    let stop = AtomicBool::new(false);
    let mut live: Vec<_> = (0..5).map(|i| Reader::<Cursor>::new(root, i)).collect();
    let mut audit: Vec<_> = (0..5).map(|i| Reader::<Reference>::new(root, i)).collect();
    for end in [false, true] {
        ten(root, at + i64::from(end) * 1000, end);
        let jobs: Groups = std::array::from_fn(|i| live[i].read(&[], &stop).unwrap().jobs);
        let views: Groups = std::array::from_fn(|i| audit[i].read(&[], &stop).unwrap().jobs);
        assert!(jobs.iter().all(|j| j.len() == 2));
        a.compare(&jobs, &views, [true; 5], now_ms());
        assert_eq!(a.diff, 0);
        assert!(a.rows.iter().all(|r| r.match_state == "一致"));
    }
    assert_eq!(a.missed, 0)
}
#[test]
fn reference_tracks_partial_reply_and_cancellation() {
    let mut c = Cursor::new(0, "hidden".into());
    let mut r = Reference::new(0, "hidden".into());
    let mut data = task("test", 0, 1000, false);
    data.extend([ask(1500,"call",2),answer(1800,"call",1),answer(1850,"call",0),ask(2000,"second",1),codex(2100,serde_json::json!({"type":"function_call_output","call_id":"second","output":{"accepted":false}}))]);
    for v in data {
        c.apply(&v, 0);
        r.apply(&v, 0);
        assert_eq!(
            c.job().map(|j| (j.state, j.tools, j.requests.len())),
            r.job().map(|j| (j.state, j.tools, j.requests.len()))
        )
    }
}
#[test]
fn mismatch_redaction_and_bounded_history() {
    let root = Sandbox::new();
    let mut a = Audit::new(root.0.clone(), root.0.clone());
    let secret = "must_never_leave_memory";
    let mut g: Groups = Default::default();
    let mut j = run(0, secret, 100);
    j.title = secret.into();
    j.model = secret.into();
    j.request(Request::approval(secret, 200, secret));
    g[0].push(j);
    for n in 0..2510 {
        g[0][0].step = n;
        a.compare(&g, &Default::default(), [true; 5], 10000)
    }
    assert_eq!(a.changes.len(), 2500);
    assert!(a.trimmed > 0);
    assert_eq!(a.diff, 2510);
    let p = a.export().unwrap();
    let text = fs::read_to_string(p).unwrap();
    assert!(!text.contains(secret));
    assert!(!text.contains(&root.0.to_string_lossy().to_string()));
    a.toggle(1);
    a.change(60500, now_ms(), [false; 5], None, true);
    a.toggle(60501);
    assert!(!a.record());
    assert!(a.verifier.is_none());
    let path = fs::read_dir(root.0.join("logs"))
        .unwrap()
        .flatten()
        .find(|x| x.path().extension().unwrap() == "jsonl")
        .unwrap()
        .path();
    let data = fs::read_to_string(path).unwrap();
    assert_eq!(data.lines().count(), 3);
    assert!(!data.contains(secret))
}
#[test]
fn process_counters() {
    let r = resources().unwrap();
    assert!(
        r.working > 0
            && r.private > 0
            && r.handles > 0
            && r.threads > 0
            && r.peak_working >= r.working
    )
}
