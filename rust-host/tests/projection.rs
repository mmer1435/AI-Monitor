mod common;
use ai_monitor::{
    config::Settings,
    dashboard::*,
    model::*,
    now_ms,
    usb::{
        view::{Effect, View},
        wire::{self, Action, Touch},
    },
};
use common::*;
use serde_json::{json, Value as V};
fn action(snapshot: &V, name: &str, act: Action, value: i32) -> Touch {
    Touch {
        target: snapshot["apps"][0][name].as_str().unwrap().into(),
        action: act,
        value,
        rev: wire::rev(snapshot),
    }
}
fn live() -> Dashboard {
    let mut d = Dashboard::new(Settings::default(), 0);
    let now = now_ms();
    d.groups[0] = vec![
        run(0, "private-id", now - 1000),
        run(0, "another-private-id", now - 500),
    ];
    d.rotate(0, false, None);
    d
}
fn request(app: usize, n: usize, danger: bool, input: bool) -> Job {
    let mut j = run(app, &format!("test-private-{n}"), now_ms() - 60000);
    j.source = MOCK;
    let mut a = Request::approval("private-uuid", now_ms() - 5000, "修改显示配置");
    if danger {
        a.kind = Kind::Danger
    }
    if input {
        a.kind = Kind::Input
    }
    j.request(a);
    j.overlay();
    j
}
#[test]
fn second_completion_change_is_only_visible_when_that_page_is_selected() {
    let mut d = live();
    let mut v = View::default();
    let now = now_ms();
    d.groups[0][0].finish(now, Status::Done);
    let a = v.snapshot(&d, now, 80);
    assert_eq!(a["apps"][0]["status"], "已完成");
    d.groups[0][1].finish(now, Status::Done);
    let b = v.snapshot(&d, now, 100);
    assert_eq!(a, b);
    d.rotate(5000, false, None);
    let c = v.snapshot(&d, now, 5000);
    assert_ne!(wire::rev(&b), wire::rev(&c));
    assert_eq!(c["apps"][0]["index"], 2);
    assert_eq!(c["apps"][0]["status"], "已完成");
}
#[test]
fn clocks_and_wait_do_not_rotate_permits() {
    let mut d = live();
    d.demo = true;
    d.groups[0] = vec![request(0, 1, true, false)];
    let mut v = View::default();
    let now = now_ms();
    let a = v.snapshot(&d, now, 0);
    let b = v.snapshot(&d, now + 2000, 2000);
    assert_eq!(a["rev"], b["rev"]);
    assert_ne!(a["clock"], b["clock"]);
    assert_ne!(a["apps"][0]["wait"], b["apps"][0]["wait"]);
    assert_eq!(a["apps"][0]["permit"], b["apps"][0]["permit"]);
    assert!(!b.to_string().contains("private"))
}
#[test]
fn statistics_limits_and_no_partial_utf8() {
    let mut d = live();
    let mut v = View::default();
    let j = &mut d.groups[0][0];
    j.model = "模型".repeat(40);
    j.tokens = Some(72864);
    j.steps = vec![
        Step {
            state: StepState::Done,
            label: "测".repeat(70)
        };
        5
    ];
    j.recount();
    let s = v.snapshot(&d, now_ms(), 0);
    let a = &s["apps"][0];
    assert_eq!(
        (a["tools"].as_str(), a["tokens"].as_str()),
        (Some("0 次"), Some("72,864"))
    );
    assert!(a["detail"].as_str().unwrap().starts_with("steps\n"));
    assert!(a["model"].as_str().unwrap().len() < 64);
    assert!(a["detail"].as_str().unwrap().len() < 256);
    assert!(wire::snapshot_valid(&s));
    d.cfg.privacy = "仅状态".into();
    let s = v.snapshot(&d, now_ms(), 50);
    let a = &s["apps"][0];
    for key in ["tools", "model", "tokens", "source", "detail"] {
        assert_eq!(a[key], "")
    }
    assert_eq!(a["total"], 0);
    assert_eq!(a["title"], "正在工作中");
    assert!(!s.to_string().contains("private"))
}
#[test]
fn inline_only_demo_and_strict_hold() {
    let now = now_ms();
    let mut d = live();
    let mut v = View::default();
    d.groups[0] = vec![request(0, 0, true, false)];
    let s = v.snapshot(&d, now, 10);
    assert_eq!(s["apps"][0]["can_decide"], false);
    assert!(v
        .handle(
            &mut d,
            &action(&s, "permit", Action::Request, 1),
            2000,
            now,
            "5.1.9"
        )
        .is_err());
    d.demo = true;
    let s = v.snapshot(&d, now, 2100);
    let allow = action(&s, "permit", Action::Request, 1);
    assert!(v.handle(&mut d, &allow, 3599, now, "5.1.9").is_err());
    assert!(v.handle(&mut d, &allow, 3600, now, "5.1.9").is_ok());
    assert_eq!(d.groups[0][0].state, Status::Run);
    assert!(v.handle(&mut d, &allow, 3700, now, "5.1.9").is_err())
}
#[test]
fn queue_page_and_choice_not_interchangeable() {
    let mut d = live();
    d.demo = true;
    d.groups[0] = (0..5).map(|i| request(0, i, false, true)).collect();
    let mut v = View::default();
    let now = now_ms();
    let s = v.snapshot(&d, now, 0);
    assert_eq!(s["pages"], 2);
    assert_eq!(s["requests"].as_array().unwrap().len(), 4);
    let next = Touch {
        target: "queue".into(),
        rev: wire::rev(&s),
        action: Action::Page,
        value: 1,
    };
    v.handle(&mut d, &next, 100, now, "5.1.9").unwrap();
    let s = v.snapshot(&d, now, 101);
    let open = Touch {
        target: s["requests"][0]["target"].as_str().unwrap().into(),
        rev: wire::rev(&s),
        action: Action::Page,
        value: 0,
    };
    v.handle(&mut d, &open, 110, now, "5.1.9").unwrap();
    let s = v.snapshot(&d, now, 120);
    assert_eq!(s["options"], json!(CHOICES));
    let choice = Touch {
        action: Action::Request,
        value: 2,
        rev: wire::rev(&s),
        ..open
    };
    v.handle(&mut d, &choice, 130, now, "5.1.9").unwrap();
    assert_eq!(d.items().len(), 4);
    assert!(d.groups[0].iter().any(|j| j.title == "已选择详细说明"))
}
#[test]
fn navigation_during_tool_change_and_continuity() {
    let mut d = live();
    let mut v = View::default();
    let now = now_ms();
    let s = v.snapshot(&d, now, 0);
    let touch = action(&s, "target", Action::Page, 2);
    d.groups[0][0].tool();
    let refreshed = v.snapshot(&d, now, 10);
    assert_ne!(s["rev"], refreshed["rev"]);
    assert!(matches!(
        v.handle(&mut d, &touch, 100, now, "5.1.9"),
        Ok(Effect::Hold)
    ));
    for i in 1..15 {
        let t = 100 + i * 750;
        d.rotate(t, false, None);
        let s = v.snapshot(&d, now, t);
        assert_eq!(s["apps"][0]["index"], 1);
        v.handle(
            &mut d,
            &action(&s, "target", Action::Page, 2),
            t,
            now,
            "5.1.9",
        )
        .unwrap();
    }
    assert!(v.handle(&mut d, &touch, 16000, now, "5.1.9").is_err());
    d.groups[0].remove(0);
    v.snapshot(&d, now, 16010);
    assert!(v.pin().is_none())
}
#[test]
fn expired_touch_invalid_after_mode_or_lock() {
    let mut d = live();
    let mut v = View::default();
    let now = now_ms();
    let s = v.snapshot(&d, now, 5);
    let a = action(&s, "target", Action::FocusSession, 0);
    d.power(None, Some(true), 8);
    assert_eq!(v.snapshot(&d, now, 10), json!({"locked":true}));
    d.power(None, Some(false), 20);
    assert!(v.handle(&mut d, &a, 25, now, "5.1.9").is_err());
    let current = v.snapshot(&d, now, 30);
    assert_ne!(s["apps"][0]["target"], current["apps"][0]["target"]);
    d.power(Some(false), None, 40);
    let sleeping = v.snapshot(&d, now, 50);
    assert_eq!(sleeping["apps"], json!([]));
    assert_eq!(sleeping["clock"], "");
    assert!(!d.wake(65))
}
#[test]
fn strict_return_and_action_on_wrong_revision() {
    let mut d = live();
    let mut v = View::default();
    let now = now_ms();
    let s = v.snapshot(&d, now, 0);
    d.groups[0][0].tool();
    for n in [1, 3] {
        assert!(v
            .handle(
                &mut d,
                &action(&s, "target", Action::Page, n),
                10,
                now,
                "5.1.9"
            )
            .is_err())
    }
    d.groups[0][0].state = Status::Approve;
    assert!(v
        .handle(
            &mut d,
            &action(&s, "target", Action::Page, 2),
            20,
            now,
            "5.1.9"
        )
        .is_err())
}
#[test]
fn review_requires_explicit_visible_return() {
    let now = now_ms();
    for (fw, only, expected) in [
        ("5.1.9", false, true),
        ("5.1.10", false, true),
        ("5.2.0", false, true),
        ("5.1.8", false, false),
        ("5.1.100", false, false),
        ("5.1.10-beta", false, false),
        ("", false, false),
        ("5.1.9", true, false),
        ("5.1.10", true, false),
        ("5.2.0", true, false),
    ] {
        let mut d = live();
        let mut j = request(0, 3, false, true);
        j.state = Status::Review;
        j.stale = true;
        d.groups[0] = vec![j];
        if only {
            d.cfg.privacy = "仅状态".into()
        }
        let mut v = View::default();
        let s = v.snapshot(&d, now, 0);
        assert_eq!(s["review"], 1);
        assert_eq!(s["waiting"], 0);
        v.handle(&mut d, &action(&s, "target", Action::Page, 2), 10, now, fw)
            .unwrap();
        assert_eq!(d.items().len(), 1);
        v.handle(&mut d, &action(&s, "target", Action::Page, 3), 20, now, fw)
            .unwrap();
        assert_eq!(d.items().is_empty(), expected)
    }
}
#[test]
fn five_worst_case_cards_and_requests_fit_frame() {
    let mut d = live();
    let mut v = View::default();
    for (i, jobs) in d.groups.iter_mut().enumerate() {
        let mut j = request(i, i, false, false);
        j.requests[0].labels[0].1 = "测".repeat(130);
        j.title = "测".repeat(90);
        j.tokens = Some(u64::MAX);
        j.model = "模".repeat(64);
        *jobs = vec![j]
    }
    let state = v.snapshot(&d, now_ms(), 0);
    assert!(wire::snapshot_valid(&state));
    assert_eq!(state["pending"], 5)
}
#[test]
fn time_zone_dimmer_and_repeats() {
    let mut d = live();
    let mut v = View::default();
    d.groups[0] = vec![request(0, 1, false, false)];
    d.mock_clock = "夏令时";
    assert_eq!(v.snapshot(&d, now_ms(), 0)["zone"], "UTC+01:00 夏令时");
    d.cfg.zone = false;
    assert_eq!(v.snapshot(&d, now_ms(), 1)["zone"], "");
    assert!(d.notify(1).message.is_some());
    assert!(d.notify(100000).message.is_none());
    d.cfg.repeat = "1分钟".into();
    assert!(d.notify(100001).message.is_some());
    d.cfg.sleep = "5分钟".into();
    d.cfg.awake = false;
    d.cfg.attention = false;
    d.cfg.repeat = "关闭".into();
    d.notify(500000);
    assert!(d.asleep)
}

#[test]
fn partial_or_filtered_requests_never_count_as_read() {
    let now = now_ms();
    for question in [
        serde_json::json!({"title":"很长的说明".repeat(40)}),
        serde_json::json!({"title":"选一个","options":["继续","秘密 token"]}),
        serde_json::json!({"title":"选一个","options":vec!["短";7]}),
        serde_json::json!({"title":"选一个","options":["长".repeat(165)]}),
        serde_json::json!({"title":"选一个","options":"unknown"}),
    ] {
        let mut d = live();
        let mut v = View::default();
        let mut j = request(0, 1, false, false);
        j.requests = vec![Request::question(
            "q",
            now - 1_000_000,
            &serde_json::json!([question]),
        )];
        j.state = Status::Review;
        j.stale = true;
        d.groups[0] = vec![j];
        assert!(d.review(&d.groups[0][0]).is_none());
        let state = v.snapshot(&d, now, 0);
        for n in [2, 3] {
            v.handle(
                &mut d,
                &action(&state, "target", Action::Page, n),
                n as u64 * 5,
                now,
                "5.1.9",
            )
            .unwrap();
        }
        assert_eq!(d.items().len(), 1);
    }
}

#[test]
fn touch_preference_does_not_block_windows_unlock() {
    let mut d = live();
    d.cfg.wake = false;
    d.cfg.sleep = "跟随主屏".into();
    d.power(None, Some(true), 5);
    d.asleep = true;
    d.power(None, Some(false), 10);
    assert!(!d.locked && !d.asleep);
    d.asleep = true;
    let mut view = View::default();
    let now = now_ms();
    let v = view.snapshot(&d, now, 11);
    let wake = Touch {
        action: Action::Settings,
        target: "wake".into(),
        value: 1,
        rev: wire::rev(&v),
    };
    assert!(view.handle(&mut d, &wake, 14, now, "5.1.9").is_err() && d.asleep);
    d.cfg.wake = true;
    assert!(view.handle(&mut d, &wake, 15, now, "5.1.9").is_ok() && !d.asleep);
    d.cfg.wake = false;
    d.power(Some(false), Some(true), 20);
    d.power(None, Some(false), 30);
    assert!(!d.locked && d.asleep);
    d.power(Some(true), None, 35);
    assert!(!d.asleep);
}
