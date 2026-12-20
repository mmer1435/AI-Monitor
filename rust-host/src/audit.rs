//! Optional F8 diagnostics. No path, command, model, session identifier or
//! prompt is serializable from a Report. The raw reducers are never exported.
use crate::{
    model::*,
    monitor::{Monitor, Stats},
    sources::reference::Reference,
    win::Owned,
};
use serde::Serialize;
use serde_json::json;
use std::{
    collections::{HashSet, VecDeque},
    fs::{self, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{Diagnostics::ToolHelp::*, ProcessStatus::*, Threading::*},
};
#[derive(Clone, Copy, Default, Serialize)]
pub struct Resources {
    pub working: usize,
    pub private: usize,
    pub peak_working: usize,
    pub peak_commit: usize,
    pub handles: u32,
    pub threads: u32,
    pub cpu_ms: u64,
}
pub fn resources() -> io::Result<Resources> {
    unsafe {
        let p = GetCurrentProcess();
        let mut m = PROCESS_MEMORY_COUNTERS_EX {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        let mut handles = 0;
        if K32GetProcessMemoryInfo(p, (&mut m as *mut PROCESS_MEMORY_COUNTERS_EX).cast(), m.cb) == 0
            || GetProcessHandleCount(p, &mut handles) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let mut start = FILETIME::default();
        let mut end = start;
        let mut k = start;
        let mut u = start;
        if GetProcessTimes(p, &mut start, &mut end, &mut k, &mut u) == 0 {
            return Err(io::Error::last_os_error());
        }
        let t = |v: FILETIME| ((v.dwHighDateTime as u64) << 32) + v.dwLowDateTime as u64;
        let h = Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0))?;
        let mut e = THREADENTRY32 {
            dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut threads = 0;
        let mut more = Thread32First(h.0, &mut e);
        while more != 0 {
            threads += u32::from(e.th32OwnerProcessID == std::process::id());
            more = Thread32Next(h.0, &mut e)
        }
        Ok(Resources {
            working: m.WorkingSetSize,
            private: m.PrivateUsage,
            peak_working: m.PeakWorkingSetSize,
            peak_commit: m.PeakPagefileUsage,
            threads,
            handles,
            cpu_ms: (t(k) + t(u)) / 10000,
        })
    }
}
#[derive(Default, Clone, Serialize, PartialEq, Eq, Debug)]
pub struct Projection {
    pub at: i64,
    pub selected: &'static str,
    pub preview: &'static str,
    pub usb: &'static str,
    pub consecutive: u32,
}
#[derive(Default, Clone, Serialize, PartialEq, Eq, Debug)]
pub struct Row {
    pub name: &'static str,
    pub app_state: &'static str,
    pub reference: &'static str,
    pub match_state: &'static str,
    pub count: usize,
    pub steps: usize,
    pub total: usize,
    pub approval: usize,
    pub input: usize,
    pub source_age_ms: Option<i64>,
    pub last_change_ms: Option<i64>,
}
#[derive(Default, Clone, Serialize)]
pub struct Health {
    pub at: i64,
    pub bytes: Resources,
    pub cpu_pct: f64,
    pub resident_limit_mb: u32,
    pub above_ms: u64,
    pub sustained: bool,
    pub max_tick_ms: u64,
}
fn proof(
    j: &Job,
) -> (
    u64,
    &'static str,
    usize,
    usize,
    usize,
    usize,
    Option<u64>,
    Option<u64>,
) {
    let a = j.requests.iter().filter(|r| r.kind != Kind::Input).count();
    (
        hash(&j.key),
        j.state.label(),
        j.step,
        j.total,
        a,
        j.requests.len() - a,
        j.tools,
        j.tokens,
    )
}
fn equal(a: &[Job], b: &[Job]) -> bool {
    let mut a = a.iter().map(proof).collect::<Vec<_>>();
    let mut b = b.iter().map(proof).collect::<Vec<_>>();
    a.sort_unstable();
    b.sort_unstable();
    a == b
}
pub struct Audit {
    pub projected: [Projection; 5],
    pub streak: [u32; 5],
    pub rows: [Row; 5],
    pub stats: [Stats; 5],
    pub verifier: Option<Monitor<Reference>>,
    pub paused: bool,
    pub rounds: u64,
    pub diff: u64,
    pub missed: u64,
    pub trimmed: u64,
    pub notice: String,
    pub health: Health,
    pub changes: VecDeque<(i64, Row)>,
    minutes: VecDeque<Health>,
    seen: HashSet<u64>,
    finished: HashSet<u64>,
    recording: Option<PathBuf>,
    next_write: u64,
    next_summary: u64,
    next_sample: u64,
    next_minute: u64,
    last_tick: u64,
    above: Option<u64>,
    home: PathBuf,
    root: PathBuf,
    next_check: u64,
    last_sample: u64,
    observed: [Option<(u64, i64)>; 5],
}
fn logs(root: &Path) -> io::Result<PathBuf> {
    let p = root.join("logs");
    fs::create_dir_all(&p)?;
    if fs::symlink_metadata(&p)?.file_attributes() & 0x400 != 0 {
        return Err(io::Error::other("unexpected logs link"));
    }
    Ok(p)
}
fn verified_file(path: &Path, raw: &[u8], new: bool) -> io::Result<()> {
    if !new && fs::symlink_metadata(path)?.file_attributes() & 0x400 != 0 {
        return Err(io::Error::other("unexpected log link"));
    }
    let mut f = OpenOptions::new()
        .create_new(new)
        .append(true)
        .read(true)
        .open(path)?;
    f.write_all(raw)?;
    f.flush()?;
    f.seek(SeekFrom::End(-(raw.len() as i64)))?;
    let mut check = vec![0; raw.len()];
    f.read_exact(&mut check)?;
    if check != raw {
        return Err(io::Error::other("report verification"));
    }
    Ok(())
}
impl Audit {
    pub fn new(home: PathBuf, root: PathBuf) -> Self {
        Self {
            projected: Default::default(),
            streak: [0; 5],
            rows: Default::default(),
            stats: Default::default(),
            verifier: None,
            paused: false,
            rounds: 0,
            diff: 0,
            missed: 0,
            trimmed: 0,
            notice: String::new(),
            health: Default::default(),
            changes: VecDeque::new(),
            minutes: VecDeque::new(),
            seen: HashSet::new(),
            finished: HashSet::new(),
            recording: None,
            next_write: 0,
            next_summary: 0,
            next_sample: 0,
            next_minute: 0,
            last_tick: 0,
            above: None,
            home,
            root,
            next_check: 0,
            last_sample: 0,
            observed: [None; 5],
        }
    }
    pub fn stop_sources(&mut self) {
        self.verifier = None;
        self.projected = Default::default();
        self.streak = [0; 5];
        self.rows = Default::default();
        self.stats = Default::default();
        self.observed = [None; 5]
    }
    pub fn force(&mut self, tick: u64) {
        self.next_check = tick + 85;
        if let Some(v) = &mut self.verifier {
            for i in 0..5 {
                v.wake(i, tick)
            }
        }
    }
    pub fn record(&self) -> bool {
        self.recording.is_some()
    }
    pub fn toggle(&mut self, tick: u64) {
        self.notice.clear();
        if self.record() {
            self.write("stop");
            self.recording = None;
            return;
        }
        let Ok(folder) = logs(&self.root) else {
            self.notice = "记录目录不可用".into();
            return;
        };
        self.recording = Some(folder.join(format!("health-rust-{}.jsonl", crate::now_ms())));
        self.next_write = tick + 60_000;
        self.next_summary = tick + 300_000;
        self.write("start")
    }
    fn write(&mut self, kind: &str) {
        let Some(path) = &self.recording else { return };
        let mut bytes=json!({"version":crate::VERSION,"kind":kind,"health":self.health,"rounds":self.rounds,"differences":self.diff,"poll":self.stats}).to_string().into_bytes();
        bytes.push(10);
        if verified_file(path, &bytes, kind == "start").is_err() {
            self.recording = None;
            self.notice = "本机记录失败".into()
        }
    }
    pub fn export(&self) -> io::Result<PathBuf> {
        let dir = logs(&self.root)?;
        let path = dir.join(format!(
            "AI-Monitor-V{}-{}.json",
            crate::VERSION,
            crate::now_ms()
        ));
        let out = json!({"version":crate::VERSION,"platform":"Windows x64 Rust","created_ms":crate::now_ms(),"rounds":self.rounds,"disagreements":self.diff,"missed_starts":self.missed,"trimmed":self.trimmed,"current":self.rows,"preview_loopback":self.projected,"repeated_source_difference":self.streak,"poll_stats":self.stats,"changes":self.changes,"health":self.health,"minute_samples":self.minutes,"reference":self.verifier.as_ref().map(|r|r.stats())});
        let bytes = serde_json::to_vec_pretty(&out)?;
        verified_file(&path, &bytes, true)?;
        Ok(path)
    }
    pub fn change(
        &mut self,
        tick: u64,
        now: i64,
        watch: [bool; 5],
        live: Option<&Monitor>,
        low_limit: bool,
    ) {
        if self.last_tick != 0 {
            self.health.max_tick_ms = self
                .health
                .max_tick_ms
                .max(tick.saturating_sub(self.last_tick))
        }
        self.last_tick = tick;
        if tick >= self.next_sample {
            self.next_sample = tick + 1000;
            if let Ok(bytes) = resources() {
                let limit = if low_limit { 100 } else { 150 };
                let over = bytes.working.max(bytes.private) > limit as usize * 1_000_000;
                if !over || self.health.resident_limit_mb != limit {
                    self.above = None
                }
                let elapsed = if over {
                    tick.saturating_sub(*self.above.get_or_insert(tick))
                } else {
                    0
                };
                let cpu = if self.last_sample == 0 {
                    0.0
                } else {
                    100.0 * bytes.cpu_ms.saturating_sub(self.health.bytes.cpu_ms) as f64
                        / (tick.saturating_sub(self.last_sample).max(1) as f64
                            * std::thread::available_parallelism()
                                .map(usize::from)
                                .unwrap_or(1) as f64)
                };
                self.last_sample = tick;
                self.health = Health {
                    at: now,
                    bytes,
                    cpu_pct: cpu,
                    resident_limit_mb: limit,
                    above_ms: elapsed,
                    sustained: elapsed >= 5000,
                    max_tick_ms: self.health.max_tick_ms,
                };
                if tick >= self.next_minute {
                    if self.minutes.len() >= 60 {
                        self.minutes.pop_front();
                    }
                    self.minutes.push_back(self.health.clone());
                    self.next_minute = tick + 60000
                }
            }
            if self.record() && tick >= self.next_write {
                self.write("sample");
                self.next_write = tick + 60_000
            }
            if self.record() && tick >= self.next_summary {
                self.write("summary");
                self.next_summary = tick + 300_000
            }
        }
        if self.paused {
            self.verifier = None;
            return;
        }
        let Some(main) = live.filter(|_| watch.contains(&true)) else {
            self.stop_sources();
            return;
        };
        let reference = self
            .verifier
            .get_or_insert_with(|| Monitor::<Reference>::new(self.home.clone(), watch, false));
        reference.set_watch(watch);
        reference.tick(tick);
        self.stats = main.stats();
        for (i, rows) in main.groups.iter().enumerate() {
            let digest = hash(rows.iter().map(proof).collect::<Vec<_>>());
            if !self.observed[i].is_some_and(|(old, _)| old == digest) {
                self.observed[i] = Some((digest, now))
            }
        }
        if tick < self.next_check || !reference.ready() {
            return;
        }
        self.next_check = tick + 1000;
        let compared = reference.groups.clone();
        self.compare(&main.groups, &compared, watch, now)
    }
    pub fn compare(&mut self, main: &Groups, reference: &Groups, watch: [bool; 5], now: i64) {
        self.rounds += 1;
        for i in 0..5 {
            let jobs = &main[i];
            let refs = &reference[i];
            let first = jobs.first();
            let matching = if !watch[i] {
                "未启用"
            } else if jobs.is_empty() && refs.is_empty() {
                "未运行"
            } else if jobs.iter().any(|v| v.state == Status::Error)
                || refs.iter().any(|v| v.state == Status::Error)
            {
                "读取异常"
            } else if jobs
                .iter()
                .any(|j| j.key.sid.is_empty() && j.state == Status::Run)
            {
                "仅控件"
            } else if equal(jobs, refs) {
                "一致"
            } else {
                self.diff += 1;
                "有差异"
            };
            let mut row = Row {
                name: NAMES[i],
                app_state: first.map(|j| j.state.label()).unwrap_or("—"),
                reference: refs.first().map(|j| j.state.label()).unwrap_or("—"),
                match_state: matching,
                count: jobs.len(),
                steps: first.map_or(0, |j| j.step),
                total: first.map_or(0, |j| j.total),
                source_age_ms: jobs
                    .iter()
                    .map(Job::stamp)
                    .max()
                    .filter(|&t| t > 0)
                    .map(|t| (now - t).max(0)),
                last_change_ms: self.observed[i].map(|(_, t)| t),
                ..Default::default()
            };
            for job in jobs {
                let k = hash(&job.key);
                if self.seen.len() > 4096 {
                    self.seen.clear()
                }
                if self.finished.len() > 4096 {
                    self.finished.clear()
                }
                if job.state.active() {
                    self.seen.insert(k);
                    for r in &job.requests {
                        if r.kind == Kind::Input {
                            row.input += 1
                        } else {
                            row.approval += 1
                        }
                    }
                } else if job.state.terminal() && self.finished.insert(k) && !self.seen.contains(&k)
                {
                    self.missed += 1
                }
            }
            let prev = &self.rows[i];
            self.streak[i] = if matching != "有差异" {
                0
            } else if (
                prev.app_state,
                prev.reference,
                prev.match_state,
                prev.count,
                prev.steps,
                prev.total,
            ) == (
                row.app_state,
                row.reference,
                row.match_state,
                row.count,
                row.steps,
                row.total,
            ) {
                self.streak[i].saturating_add(1)
            } else {
                1
            };
            if (
                row.app_state,
                row.reference,
                row.match_state,
                row.count,
                row.steps,
                row.total,
                row.approval,
                row.input,
            ) != (
                prev.app_state,
                prev.reference,
                prev.match_state,
                prev.count,
                prev.steps,
                prev.total,
                prev.approval,
                prev.input,
            ) {
                if self.changes.len() >= 2500 {
                    self.changes.pop_front();
                    self.trimmed += 1
                }
                self.changes.push_back((now, row.clone()))
            }
            self.rows[i] = row;
        }
    }
}
impl Drop for Audit {
    fn drop(&mut self) {
        if self.record() {
            self.write("stop")
        }
    }
}
