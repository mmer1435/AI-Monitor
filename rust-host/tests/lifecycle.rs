mod common;
use ai_monitor::{lifecycle::*, model::*};
use common::*;
use serde_json::json;
fn pick(l: &mut Lifecycle, app: usize, set: Vec<Job>, t: i64) -> Vec<Job> {
    l.choose(
        app,
        set,
        &Windows {
            label: "窗口运行",
            ..Default::default()
        },
        false,
        t,
    )
}
#[test]
fn same_instant_terminal_wins() {
    for app in 0..5 {
        let a = done(app, "a", 1000, 2000);
        let mut b = run(app, "a", 1000);
        b.updated = 2000;
        b.tool();
        for set in [vec![a.clone(), b.clone()], vec![b.clone(), a.clone()]] {
            assert_eq!(
                pick(&mut Lifecycle::default(), app, set, 2100)[0].state,
                Status::Done
            )
        }
    }
}
#[test]
fn newer_turn_wins_over_newer_timestamp() {
    let a = done(0, "a", 1000, 5000);
    let b = run(0, "a", 3000);
    let mut l = Lifecycle::default();
    assert_eq!(pick(&mut l, 0, vec![a.clone(), b], 5100)[0].start(), 3000);
    assert_eq!(pick(&mut l, 0, vec![a], 5200)[0].start(), 3000)
}
#[test]
fn stale_turn_cannot_resurrect() {
    let mut l = Lifecycle::default();
    let mut j = run(3, "a", 1000);
    pick(&mut l, 3, vec![j.clone()], 1100);
    pick(&mut l, 3, vec![done(3, "a", 1000, 1300)], 1310);
    j.updated = 1600;
    assert_eq!(pick(&mut l, 3, vec![j], 1650)[0].state, Status::Done);
    pick(&mut l, 3, vec![], 1700);
    assert_eq!(
        pick(&mut l, 3, vec![done(3, "a", 1000, 1300)], 1710)[0].state,
        Status::Idle
    )
}
#[test]
fn clear_completed_independently_and_with_new_turn() {
    let mut l = Lifecycle::default();
    let a = run(0, "a", 1000);
    let b = run(0, "b", 1100);
    pick(&mut l, 0, vec![b.clone(), a], 1200);
    let end = done(0, "a", 1000, 2000);
    let mut b = b;
    b.updated = 2200;
    let v = pick(&mut l, 0, vec![b, end.clone()], 2300);
    assert_eq!(
        (v.len(), v[0].state, v[1].state),
        (2, Status::Done, Status::Run)
    );
    let both = vec![done(0, "b", 1100, 5000), end];
    assert_eq!(pick(&mut l, 0, both.clone(), 5000).len(), 2);
    assert_eq!(pick(&mut l, 0, both.clone(), DONE + 1999).len(), 2);
    let one = pick(&mut l, 0, both.clone(), DONE + 2000);
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].key.sid, "b");
    assert_eq!(pick(&mut l, 0, both, DONE + 5000)[0].state, Status::Idle);
    let v = pick(
        &mut Lifecycle::default(),
        0,
        vec![done(0, "a", 1000, 2000), run(0, "c", 3000)],
        3100,
    );
    assert_eq!((v.len(), v[0].state), (1, Status::Run))
}
#[test]
fn minimizing_hides_only_older_results() {
    let mut l = Lifecycle::default();
    let a = done(4, "a", 1000, 3000);
    let b = run(4, "b", 1500);
    pick(&mut l, 4, vec![run(4, "a", 1000), b.clone()], 1600);
    let w = Windows {
        label: "已最小化",
        hidden: 4000,
        ..Default::default()
    };
    let v = l.choose(4, vec![a.clone(), b], &w, false, 4100);
    assert_eq!((v.len(), v[0].state), (1, Status::Run));
    let v = l.choose(
        4,
        vec![a.clone(), done(4, "b", 1500, 4500)],
        &w,
        false,
        4600,
    );
    assert_eq!(v[0].key.sid, "b");
    let w2 = Windows {
        label: "窗口运行",
        ..w
    };
    assert_eq!(
        l.choose(4, vec![a, done(4, "b", 1500, 4500)], &w2, false, 4700)[0].state,
        Status::Done
    )
}
#[test]
fn per_window_and_reopen() {
    let mut l = Lifecycle::default();
    let mut a = done(3, "a", 1000, 2500);
    a.hwnd = Some(11);
    let b = done(3, "b", 1000, 2500);
    let w = Windows {
        label: "窗口运行",
        per_window: vec![(11, 2800)],
        ..Default::default()
    };
    assert_eq!(
        l.choose(3, vec![a, b.clone()], &w, false, 3000)[0].key.sid,
        "b"
    );
    l.exit(3200);
    assert_eq!(pick(&mut l, 3, vec![b], 3400)[0].state, Status::Idle);
    let mut j = run(3, "c", 1500);
    j.request(Request::approval("op", 1800, "test"));
    j.overlay();
    assert_eq!(pick(&mut l, 3, vec![j], 3500)[0].state, Status::Approve)
}
#[test]
fn old_question_token_updates_do_not_extend_and_leave_is_local() {
    let mut l = Lifecycle::default();
    let mut j = run(0, "a", 1000);
    j.updated = 901_500;
    j.request(Request::question(
        "call-1",
        1500,
        &json!([{"title":"继续吗"}]),
    ));
    j.overlay();
    let old = pick(&mut l, 0, vec![j.clone()], 901_500);
    assert_eq!(old[0].state, Status::Review);
    let mut g: Groups = Default::default();
    g[0] = old;
    let p = Reviews::single(&g[0][0]).unwrap();
    let mut reviews = Reviews::default();
    reviews.leave(p.0);
    reviews.project(&mut g, 901_600);
    assert_eq!(g[0][0].state, Status::Opened);
    j.work = 901_400;
    g[0] = pick(&mut l, 0, vec![j.clone()], 901_700);
    reviews.project(&mut g, 901_700);
    assert_eq!(g[0][0].state, Status::Run);
    j.request(Request::question(
        "call-2",
        901_401,
        &json!([{"title":"第二问"}]),
    ));
    let rows = pick(&mut l, 0, vec![j], 901_800);
    assert_eq!(rows[0].state, Status::Input);
    assert_eq!(rows[0].requests.len(), 1)
}
#[test]
fn once_answered_same_time_message_does_not_reappear() {
    let mut l = Lifecycle::default();
    let mut j = run(1, "x", 1000);
    j.updated = 1100;
    let mut q = j.clone();
    q.request(Request::approval("req", 1100, "ok"));
    q.overlay();
    pick(&mut l, 1, vec![q.clone()], 1200);
    assert_eq!(pick(&mut l, 1, vec![j], 1250)[0].state, Status::Run);
    assert_eq!(pick(&mut l, 1, vec![q], 1300)[0].state, Status::Run)
}
#[test]
fn doubao_silence_on_observed_work_only() {
    let mut l = Lifecycle::default();
    let mut j = Job::new(2, "x");
    j.updated = 1000;
    j.state = Status::Run;
    assert_eq!(
        pick(&mut Lifecycle::default(), 2, vec![j.clone()], 16000)[0].state,
        Status::Opened
    );
    assert_eq!(
        pick(&mut l, 2, vec![j.clone()], 15500)[0].state,
        Status::Run
    );
    assert_eq!(
        pick(&mut l, 2, vec![j.clone()], 60999)[0].state,
        Status::Run
    );
    assert_eq!(
        pick(&mut l, 2, vec![j.clone()], 61000)[0].state,
        Status::Silent
    );
    j.updated = 62000;
    assert_eq!(pick(&mut l, 2, vec![j], 62100)[0].state, Status::Run)
}
#[test]
fn five_second_rotation_and_paused_detail() {
    let mut c = Cycle::default();
    let mut jobs = [run(0, "a", 1), run(0, "b", 2)];
    c.update(&mut jobs, 0, false);
    jobs.reverse();
    jobs[0].tool();
    c.update(&mut jobs, 4999, false);
    assert_eq!(c.index(&jobs), 0);
    jobs[0].finish(10, Status::Done);
    c.update(&mut jobs, 5000, false);
    assert_eq!(c.index(&jobs), 1);
    jobs[1].finish(11, Status::Done);
    c.update(&mut jobs, 25000, true);
    assert_eq!(c.index(&jobs), 1);
    c.update(&mut jobs, 29999, false);
    assert_eq!(c.index(&jobs), 1);
    c.update(&mut jobs, 30000, false);
    assert_eq!(c.index(&jobs), 0);
    c.next(&jobs, 30100);
    assert_eq!(c.due, 35100);
    c.update(&mut jobs[..1], 34000, false);
    assert_eq!(c.index(&jobs[..1]), 0)
}
#[test]
fn cannot_acknowledge_hidden_or_multiple_questions() {
    for labels in [
        json!([{"title":"a"},{"title":"b"}]),
        json!([{"title":"https://example.invalid"}]),
    ] {
        let mut j = run(0, "a", 10);
        j.request(Request::question("q", 20, &labels));
        j.state = Status::Review;
        j.stale = true;
        assert!(Reviews::single(&j).is_none())
    }
}
#[test]
fn process_only_and_error_distinct() {
    let mut l = Lifecycle::default();
    let w = Windows {
        label: "后台驻留",
        ..Default::default()
    };
    assert_eq!(l.choose(0, vec![], &w, false, 1000)[0].state, Status::Idle);
    assert_eq!(l.choose(0, vec![], &w, true, 1500)[0].state, Status::Error)
}
