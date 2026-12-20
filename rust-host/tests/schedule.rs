mod common;
use ai_monitor::{
    desktop::*,
    model::*,
    monitor::Monitor,
    now_ms,
    sources::{Cursor, Fold},
};
use common::*;
use std::{
    thread,
    time::{Duration, Instant},
};
fn live() -> Inventory {
    std::array::from_fn(|i| AppProcess {
        pids: vec![i as u32 + 1],
        ..Default::default()
    })
}
fn pump<D: Fold>(
    m: &mut Monitor<D>,
    start: Instant,
    limit: u64,
    done: impl Fn(&Monitor<D>) -> bool,
) {
    loop {
        m.advance(start.elapsed().as_millis() as u64, now_ms(), None);
        if done(m) {
            break;
        }
        assert!(
            start.elapsed().as_millis() < u128::from(limit),
            "timed out {:?}",
            m.stats()
        );
        thread::sleep(Duration::from_millis(4))
    }
}
#[test]
fn detect_only_expected_processes() {
    for (i, exe) in [
        "Codex.EXE",
        "DeepSeek Harness.exe",
        "Doubao.exe",
        "Kimi Code.exe",
        "WorkBuddy-App.exe",
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(app_id(exe), Some(i))
    }
    assert_eq!(app_id("helper.exe"), None);
    assert!(thread_uri("invalid://test").is_none());
    assert!(thread_uri("12345678-1234-1234-1234-123456789abc").is_some())
}
#[test]
fn hides_per_window_and_after_last() {
    let mut h = Visibility::default();
    let mut a = AppProcess {
        shown: vec![1, 2],
        handles: vec![1, 2],
        front: Some(1),
        ..Default::default()
    };
    assert_eq!(h.sample(&a, 100).label, "前台运行");
    a.shown.pop();
    let first = h.sample(&a, 200);
    assert_eq!(first.per_window, vec![(2, 200)]);
    assert_eq!(first.hidden, 0);
    a.shown.clear();
    a.front = None;
    let all = h.sample(&a, 300);
    assert_eq!(all.hidden, 300);
    assert_eq!(all.label, "已最小化");
    a.handles.clear();
    let tray = h.sample(&a, 400);
    assert_eq!(tray.hidden, 300);
    assert_eq!(tray.label, "后台驻留")
}
#[test]
fn zero_disabled_and_generation_fence() {
    let dir = Sandbox::new();
    ten(&dir.0, now_ms() - 3000, false);
    let mut m = Monitor::<Cursor>::new(dir.0.clone(), [false; 5], false);
    let start = Instant::now();
    m.advance(0, now_ms(), Some(live()));
    assert_eq!(m.active(), 0);
    m.set_watch([true, true, false, true, false]);
    m.advance(0, now_ms(), Some(live()));
    assert_eq!(m.active(), 3);
    pump(&mut m, start, 2000, |m| m.groups[0].len() == 2);
    assert!(m.groups[2].is_empty() && m.groups[4].is_empty());
    let mut inv = live();
    inv[0].pids = vec![44];
    inv[1].pids.clear();
    m.advance(start.elapsed().as_millis() as u64, now_ms(), Some(inv));
    assert!(m.groups[0].is_empty() && m.groups[1].is_empty());
    pump(&mut m, start, 2000, |m| {
        m.groups[0].first().is_some_and(|j| j.state == Status::Idle)
    });
    assert_eq!(m.active(), 2);
    m.set_watch([false; 5]);
    assert_eq!(m.active(), 0)
}
#[test]
fn file_change_wakes_only_one_app() {
    let dir = Sandbox::new();
    let ts = now_ms() - 1000;
    ten(&dir.0, ts, false);
    let mut m = Monitor::<Cursor>::new(dir.0.clone(), [true; 5], false);
    let start = Instant::now();
    m.advance(0, now_ms(), Some(live()));
    pump(&mut m, start, 2000, |m| {
        m.groups.iter().all(|g| g.len() == 2)
    });
    // New nested fixture directories can emit a delayed setup notification.
    // Check the idle baseline separately before testing isolated writes.
    pump(&mut m, start, 2000, |_| start.elapsed().as_millis() >= 170);
    let baseline = m.stats().map(|s| (s.notifications, s.scans));
    pump(&mut m, start, 2000, |_| start.elapsed().as_millis() >= 320);
    assert_eq!(baseline, m.stats().map(|s| (s.notifications, s.scans)));
    for i in 0..5 {
        let before = m.stats();
        emit(&dir.0, i, "sample-a", now_ms(), true);
        pump(&mut m, start, 4000, |m| {
            m.groups[i].iter().any(|j| j.state == Status::Done)
        });
        for (n, st) in m.stats().iter().enumerate() {
            assert_eq!(
                st.scans > before[n].scans,
                n == i,
                "written={i}, woke={n}, before={:?}, after={:?}",
                before[n],
                st
            )
        }
    }
}
#[derive(Clone)]
struct Slow(Cursor, usize, bool);
impl Fold for Slow {
    fn new(i: usize, sid: String) -> Self {
        Self(Cursor::new(i, sid), i, false)
    }
    fn excluded(&self) -> bool {
        self.0.excluded()
    }
    fn apply(&mut self, v: &serde_json::Value, t: i64) {
        if self.1 == 2 && !self.2 {
            self.2 = true;
            thread::sleep(Duration::from_millis(1500))
        }
        self.0.apply(v, t)
    }
    fn job(&self) -> Option<Job> {
        self.0.job()
    }
}
#[test]
fn slow_source_never_blocks_four_peers() {
    let dir = Sandbox::new();
    let n = now_ms() - 1000;
    for i in 0..5 {
        emit(&dir.0, i, "one", n, false)
    }
    let mut m = Monitor::<Slow>::new(dir.0.clone(), [true; 5], false);
    let start = Instant::now();
    m.advance(0, now_ms(), Some(live()));
    pump(&mut m, start, 1000, |m| {
        [0, 1, 3, 4].iter().all(|&i| m.groups[i].len() == 1)
    });
    let initial = start.elapsed().as_millis();
    assert!(m.groups[2].is_empty());
    assert!(initial < 250);
    for i in 0..5 {
        emit(&dir.0, i, "one", now_ms(), true)
    }
    for _ in 0..1000 {
        m.wake(2, start.elapsed().as_millis() as u64)
    }
    pump(&mut m, start, 1100, |m| {
        [0, 1, 3, 4]
            .iter()
            .all(|&i| m.groups[i][0].state == Status::Done)
    });
    let fast = start.elapsed().as_millis() - initial;
    assert!(fast < 250);
    assert!(m.groups[2].is_empty());
    pump(&mut m, start, 2600, |m| {
        m.groups[2].first().is_some_and(|j| j.state == Status::Done)
    });
    let slow = start.elapsed().as_millis();
    println!("initial={initial}ms, four peers={fast}ms, late={slow}ms");
    assert_eq!(m.stats()[2].scans, 2);
    assert_eq!(m.stats()[2].late, 1)
}
