//! Developer-only board acceptance with synthetic files. No real application,
//! UI automation, decisions, settings changes, or flashing. Offline by default.
#[path = "../tests/common/mod.rs"]
mod common;
use ai_monitor::{
    config::Settings,
    dashboard::Dashboard,
    desktop::{AppProcess, Inventory},
    model::{Request, Status},
    monitor::Monitor,
    now_ms,
    sources::Cursor,
    usb::{
        link::{DeviceProof, Link, State, Status as IoStatus},
        serial,
        view::View,
        wire,
    },
};
use serde_json::Value;
use std::{
    thread,
    time::{Duration, Instant},
};

fn wait(link: &Link, seconds: u64, ready: impl Fn(&IoStatus) -> bool) -> IoStatus {
    let t = Instant::now();
    loop {
        let s = link.status();
        if ready(&s) {
            return s;
        }
        assert!(
            t.elapsed().as_secs() < seconds && s.state != State::Stopped,
            "state={:?} sessions={} frames={} retries={} rejected={} error={} reason={}",
            s.state,
            s.session,
            s.syncs,
            s.retries,
            s.rejected,
            s.error,
            s.reject
        );
        thread::sleep(Duration::from_millis(6));
    }
}
#[derive(Default)]
struct Check {
    usb: Option<Link>,
    frames: u64,
    blanks: u64,
    max_ms: u128,
    prior: Value,
}
impl Check {
    fn open(port: Option<&str>, identity: &mut Option<DeviceProof>) -> Self {
        let mut test = Check::default();
        if let Some(name) = port {
            let list = serial::ports().unwrap();
            let candidate =
                serial::select(&list, "", None).expect("exactly one supported USB bridge required");
            assert!(candidate.name == name);
            let t = Instant::now();
            let usb = Link::connect(name, false).unwrap();
            let s = wait(&usb, 12, |s| s.state == State::Locked && s.blanks == 1);
            assert_eq!(s.firmware, "5.1.10");
            assert_eq!(s.session, 1);
            let proof = usb.device_proof().unwrap();
            assert!(identity.as_ref().is_none_or(|old| *old == proof));
            *identity = Some(proof);
            println!(
                "hello={}ms firmware={} initial_blank=1",
                t.elapsed().as_millis(),
                s.firmware
            );
            test.usb = Some(usb);
            test.blanks = 1;
        }
        test
    }
    fn publish(&mut self, state: &Value) {
        assert!(wire::snapshot_valid(state));
        // A link only sends changes. Never wait for an ACK if the observable
        // projection is byte-for-byte identical to the confirmed projection.
        assert!(self.prior != *state, "no visible change to verify");
        self.prior = state.clone();
        let n = wire::rev(state);
        let locked = n == 0;
        if locked {
            self.blanks += 1
        } else {
            self.frames += 1
        }
        let raw = wire::encode(1, if locked { "PC_LOCK" } else { "FULL_SYNC" }, state).unwrap();
        let decoded: Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(&decoded["data"], state);
        if let Some(usb) = &self.usb {
            let t = Instant::now();
            assert!(usb.publish(1, state.clone()));
            let s = wait(usb, 4, |s| {
                s.acked_rev == n
                    && s.state == if locked { State::Locked } else { State::Ready }
                    && s.blanks == self.blanks
                    && s.syncs == self.frames
            });
            self.max_ms = self.max_ms.max(t.elapsed().as_millis());
            assert_eq!(s.session, 1);
        }
    }
    fn finish(mut self) {
        if let Some(mut usb) = self.usb.take() {
            let target = usb.status().pongs + 1;
            let s = wait(&usb, 4, |s| s.pongs >= target);
            assert_eq!(s.syncs, self.frames);
            assert_eq!(s.blanks, self.blanks);
            assert_eq!(s.session, 1);
            println!("ack={} blanks={} pongs={} retries={} rejected={} drops={} max_ack_ms={} last_rtt_ms={}",s.syncs,s.blanks,s.pongs,s.retries,s.rejected,s.drops,self.max_ms,s.rtt.unwrap());
            usb.close();
            assert_eq!(usb.status().state, State::Stopped);
            assert_eq!((s.retries, s.rejected), (0, 0));
        } else {
            println!("offline frames={} blanks={}", self.frames, self.blanks);
        }
    }
}
struct Scenario {
    start: Instant,
    next: u64,
    mon: Monitor<Cursor>,
    d: Dashboard,
    v: View,
    check: Check,
}
impl Scenario {
    fn tick(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }
    fn expect(&mut self, ends: usize) {
        let until = self.tick() + 4000;
        loop {
            let tick = self.tick();
            let inv: Option<Inventory> = if tick >= self.next {
                self.next = tick + 750;
                Some(std::array::from_fn(|i| AppProcess {
                    pids: vec![i as u32 + 1],
                    ..Default::default()
                }))
            } else {
                None
            };
            let now = now_ms();
            if self.mon.advance(tick, now, inv) {
                self.d.set_jobs(self.mon.groups.clone(), now);
            }
            if self.d.groups.iter().all(|g| {
                g.len() == 2
                    && g.iter().filter(|j| j.state == Status::Done).count() == ends
                    && g.iter().filter(|j| j.state.working()).count() == 2 - ends
            }) {
                break;
            }
            assert!(
                tick < until,
                "expected {ends} completed sessions for each app"
            );
            thread::sleep(Duration::from_millis(12))
        }
    }
    fn send(&mut self) -> Value {
        let tick = self.tick();
        self.d.rotate(tick, false, None);
        let v = self.v.snapshot(&self.d, now_ms(), tick);
        if !self.d.locked && !self.d.asleep {
            let cards = v["apps"].as_array().unwrap();
            assert!(cards.len() == 5 && cards.iter().all(|c| c["count"] == 2));
        }
        self.check.publish(&v);
        v
    }
    fn wait_rotation(&mut self, old: &Value) {
        let t = self.tick();
        loop {
            let now = self.tick();
            self.d.rotate(now, false, None);
            let v = self.v.snapshot(&self.d, now_ms(), now);
            if (0..5).all(|i| old["apps"][i]["index"] != v["apps"][i]["index"]) {
                self.check.publish(&v);
                println!("rotated_all=5 elapsed={}ms", now - t);
                break;
            }
            assert!(now - t < 6500, "no rotation");
            thread::sleep(Duration::from_millis(15))
        }
    }
}

fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let port = match args.as_slice() {
        [] => None,
        [flag, port] if flag == "--board" && ai_monitor::config::valid_port(port) => {
            Some(port.as_str())
        }
        _ => panic!("offline: no argument, live: --board COMn"),
    };
    let mut identity = None;
    let mut previous_target = None;
    for run in 1..=2 {
        let env = common::Sandbox::new();
        let home = &env.0;
        let check = Check::open(port, &mut identity);
        common::ten(home, now_ms() - 20, false);
        let mut s = Scenario {
            start: Instant::now(),
            next: 0,
            mon: Monitor::new(home.clone(), [true; 5], false),
            d: Dashboard::new(Settings::default(), 0),
            v: View::default(),
            check,
        };
        s.d.demo = true;
        s.expect(0);
        let first = s.send();
        let target = first["apps"][0]["target"].as_str().unwrap().to_owned();
        assert!(previous_target.as_ref() != Some(&target));
        previous_target = Some(target);
        assert!(first["apps"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["index"] == 1));
        if run == 1 {
            s.wait_rotation(&first);
            let i = s.d.cycles[0].index(&s.d.groups[0]);
            let job = &mut s.d.groups[0][i];
            job.tools = Some(17);
            job.tokens = Some(7521);
            job.model = "测试模型".into();
            let stats = s.send();
            assert_eq!(stats["apps"][0]["tools"], "17 次");
            assert_eq!(stats["apps"][0]["tokens"], "7,521");
            let base = s.d.groups.clone();
            let job = &mut s.d.groups[0][i];
            job.request(Request::approval("test", now_ms(), "联测样例 · 不可提交"));
            job.overlay();
            let approval = s.send();
            assert_eq!(approval["pending"], 1);
            assert_eq!(approval["apps"][0]["can_decide"], false);
            assert!(s.d.items().iter().all(|q| !s.d.can_decide(q)));
            s.d.groups = base;
            let end = s.send();
            assert_eq!(end["pending"], 0);
            assert_ne!(wire::rev(&approval), wire::rev(&end));
            s.d.power(None, Some(true), s.tick());
            assert_eq!(s.send(), serde_json::json!({"locked":true}));
            s.d.power(None, Some(false), s.tick());
            let unlocked = s.send();
            assert_ne!(unlocked["apps"][0]["target"], end["apps"][0]["target"]);
            s.d.power(Some(false), None, s.tick());
            let asleep = s.send();
            assert!(asleep["asleep"] == true && asleep["apps"].as_array().unwrap().is_empty());
            s.d.power(Some(true), None, s.tick());
            assert_eq!(s.send()["asleep"], false);
        }
        for (n, id) in ["sample-a", "sample-b"].iter().enumerate() {
            for i in 0..5 {
                common::emit(home, i, id, now_ms() - 1, true)
            }
            s.expect(n + 1);
            // A completion on another page need not change the wire image.
            // Explicitly cover each page, independent of wall-clock updates.
            for i in 0..5 {
                let key = s.d.groups[i]
                    .iter()
                    .find(|j| j.key.sid == *id && j.state == Status::Done)
                    .unwrap()
                    .key
                    .clone();
                assert!(s.d.select(&key, s.tick()));
            }
            let before = wire::rev(&s.check.prior);
            let packet = s.send();
            assert_ne!(before, wire::rev(&packet));
            assert!((0..5).all(|i| s.d.current(i).unwrap().key.sid == *id));
            assert!(packet["apps"]
                .as_array()
                .unwrap()
                .iter()
                .all(|c| c["status"] == "已完成"));
            println!(
                "completed_each={} displayed_done={} rev={}",
                n + 1,
                packet["apps"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|c| c["status"] == "已完成")
                    .count(),
                wire::rev(&packet)
            );
            if n == 1 && run == 1 {
                s.wait_rotation(&packet);
            }
        }
        assert_eq!(s.mon.active(), 5);
        assert!(s.mon.stats().iter().all(|st| !st.failed));
        s.mon.set_watch([false; 5]);
        drop(s.mon);
        s.check.finish();
        println!("round={run} sessions=10 sources=5 done=10");
    }
    assert_eq!(identity.is_some(), port.is_some());
}
