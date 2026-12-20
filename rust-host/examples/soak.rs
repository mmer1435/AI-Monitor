//! Developer-only: bounded resource sampling against ten fresh synthetic files.
#[path = "../tests/common/mod.rs"]
mod common;
use ai_monitor::{
    audit::{resources, Resources},
    config::Settings,
    dashboard::Dashboard,
    desktop::{AppProcess, Inventory},
    model::Status,
    monitor::Monitor,
    now_ms,
    sources::Cursor,
    usb::{view::View, wire},
};
use std::{
    thread,
    time::{Duration, Instant},
};
fn median(v: &[Resources], read: impl Fn(&Resources) -> usize) -> usize {
    let mut a = v.iter().map(read).collect::<Vec<_>>();
    a.sort_unstable();
    a[a.len() / 2]
}
fn sample_info(v: &[Resources]) -> [usize; 4] {
    [
        median(v, |s| s.working),
        median(v, |s| s.private),
        median(v, |s| s.handles as usize),
        median(v, |s| s.threads as usize),
    ]
}
fn main() {
    let seconds = std::env::args()
        .nth(1)
        .map(|s| s.parse::<u64>().unwrap())
        .unwrap_or(600)
        .clamp(6, 3600);
    let total = seconds * 1000;
    let interval = (total / 40).max(1000);
    let dir = common::Sandbox::new();
    let active = || -> Inventory {
        std::array::from_fn(|i| AppProcess {
            pids: vec![i as u32 + 1],
            ..Default::default()
        })
    };
    let mut d = Dashboard::new(
        Settings {
            sleep: "永不休眠".into(),
            ..Default::default()
        },
        0,
    );
    let mut v = View::default();
    let mut m = Monitor::<Cursor>::new(dir.0.clone(), [true; 5], false);
    let t = Instant::now();
    let mut samples = vec![];
    let mut writes = 0;
    let mut snapshots = 0u64;
    let mut confirmed = 0;
    let (mut write, mut log, mut check, mut probe, mut report) = (0, 0, 0, 0, 0);
    let mut done = false;
    let mut max_delay = 0;
    let mut since = 0;
    let mut waiting = false;
    let mut max_snapshot = 0;
    loop {
        let tick = t.elapsed().as_millis() as u64;
        let now = now_ms();
        if tick >= write && tick < total {
            assert!(!waiting, "prior change still missing");
            done = writes % 2 == 1;
            common::ten(&dir.0, now - 2, done);
            writes += 1;
            write += interval;
            since = tick;
            waiting = true;
        }
        let report_apps = if tick >= probe {
            probe = tick + 750;
            Some(active())
        } else {
            None
        };
        if m.advance(tick, now, report_apps) {
            d.set_jobs(m.groups.clone(), now)
        }
        d.rotate(tick, false, None);
        if tick >= check {
            let state = v.snapshot(&d, now, tick);
            assert!(wire::snapshot_valid(&state));
            let raw = wire::encode(1, "FULL_SYNC", &state).unwrap();
            max_snapshot = max_snapshot.max(raw.len());
            snapshots += 1;
            let parsed: serde_json::Value = serde_json::from_slice(&raw).unwrap();
            assert_eq!(parsed["data"], state);
            let cards = state["apps"].as_array().unwrap();
            if waiting
                && cards.len() == 5
                && cards.iter().all(|card| card["count"] == 2)
                && d.groups.iter().flatten().all(|j| {
                    if done {
                        j.state == Status::Done
                    } else {
                        j.state.working()
                    }
                })
            {
                max_delay = max_delay.max(tick - since);
                confirmed += 1;
                waiting = false
            }
            check = tick + 85
        }
        if tick >= log || tick >= total {
            log = tick + 5000;
            let bytes = resources().unwrap();
            samples.push(bytes);
            if tick >= report {
                println!("t={tick}ms  transitions={confirmed}/{writes}  ws={}  private={}  threads={}  handles={}",bytes.working,bytes.private,bytes.threads,bytes.handles);
                report += 60_000
            }
            assert!(bytes.working.max(bytes.private) < 100_000_000)
        }
        assert!(m.active() <= 5);
        if tick >= total {
            break;
        }
        thread::sleep(Duration::from_millis(16))
    }
    let last = resources().unwrap();
    let split = samples.len() / 2;
    let stats = m.stats();
    println!("{}ms samples={} frames={snapshots} max_frame={max_snapshot} transitions={confirmed}/{writes} max_local_ms={max_delay} median[ws,private,handles,threads] {:?} -> {:?} peak_ws={} peak_commit={} cpu_ms={} scans={:?}",t.elapsed().as_millis(),samples.len(),sample_info(&samples[..split]),sample_info(&samples[split..]),last.peak_working,last.peak_commit,last.cpu_ms,stats.map(|s|s.scans));
    m.set_watch([false; 5]);
    assert_eq!(m.active(), 0);
    drop(m);
    drop(dir);
    println!(
        "clean threads={} handles={}",
        resources().unwrap().threads,
        resources().unwrap().handles
    );
    assert_eq!(writes, confirmed);
    assert!(stats.iter().all(|s| !s.failed));
}
