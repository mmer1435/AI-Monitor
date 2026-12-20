//! One bounded request and response slot per running application. Only the
//! coordinator owns presentation state and may replace a process generation.
use crate::{
    desktop::{self, AppProcess, Inventory, Visibility},
    lifecycle::Lifecycle,
    model::*,
    sources::{self, Batch, Cursor, Fold, Reader},
    win::wide,
};
use std::{
    array, io,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{sync_channel, Receiver, SyncSender, TryRecvError},
        Arc,
    },
    thread::{self, JoinHandle},
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::*, Storage::FileSystem::*, System::Threading::WaitForSingleObject,
};
const INTERVAL: u64 = 750;
const DEBOUNCE: u64 = 40;
const BUDGET: u64 = 35;
struct Notification(HANDLE);
impl Notification {
    fn open(dir: &Path) -> Option<Self> {
        let h = unsafe {
            FindFirstChangeNotificationW(
                wide(dir).as_ptr(),
                1,
                FILE_NOTIFY_CHANGE_FILE_NAME
                    | FILE_NOTIFY_CHANGE_DIR_NAME
                    | FILE_NOTIFY_CHANGE_LAST_WRITE
                    | FILE_NOTIFY_CHANGE_SIZE,
            )
        };
        if h == INVALID_HANDLE_VALUE || h.is_null() {
            None
        } else {
            Some(Self(h))
        }
    }
    fn signaled(&self) -> Result<bool, ()> {
        unsafe {
            match WaitForSingleObject(self.0, 0) {
                WAIT_OBJECT_0 => {
                    if FindNextChangeNotification(self.0) != 0 {
                        Ok(true)
                    } else {
                        Err(())
                    }
                }
                WAIT_TIMEOUT => Ok(false),
                _ => Err(()),
            }
        }
    }
}
impl Drop for Notification {
    fn drop(&mut self) {
        unsafe {
            FindCloseChangeNotification(self.0);
        }
    }
}
#[derive(Default, Debug, Clone, Copy, serde::Serialize)]
pub struct Stats {
    pub scans: u64,
    pub last_ms: u64,
    pub max_ms: u64,
    pub lag_ms: u64,
    pub busy: bool,
    pub late: u64,
    pub notifications: u64,
    pub watching: bool,
    pub parsed: usize,
    pub candidates: usize,
    pub skipped: usize,
    pub bytes: u64,
    pub failed: bool,
    pub running: bool,
}
struct Sample {
    out: Batch,
    at: Instant,
    cost: u64,
}
struct Worker {
    stop: Arc<AtomicBool>,
    tx: SyncSender<Vec<Key>>,
    rx: Receiver<Sample>,
    thread: JoinHandle<()>,
    again: bool,
    busy: bool,
    began: u64,
    late: bool,
}
impl Worker {
    fn start<D: Fold>(home: PathBuf, i: App) -> io::Result<Self> {
        let (tx, req) = sync_channel::<Vec<Key>>(1);
        let (res, rx) = sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = thread::Builder::new()
            .name(format!("source-{i}"))
            .spawn(move || {
                let mut r = Reader::<D>::new(&home, i);
                while let Ok(observed) = req.recv() {
                    if flag.load(Ordering::Acquire) {
                        break;
                    }
                    let start = Instant::now();
                    let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        r.read(&observed, &flag)
                    }));
                    let out = match read {
                        Ok(Ok(b)) => b,
                        _ => {
                            r = Reader::<D>::new(&home, i);
                            Batch {
                                failed: true,
                                ..Default::default()
                            }
                        }
                    };
                    if flag.load(Ordering::Acquire)
                        || res
                            .try_send(Sample {
                                out,
                                at: Instant::now(),
                                cost: start.elapsed().as_millis() as u64,
                            })
                            .is_err()
                    {
                        break;
                    }
                }
            })?;
        Ok(Self {
            stop,
            tx,
            rx,
            thread,
            busy: false,
            again: false,
            began: 0,
            late: false,
        })
    }
    fn request(&mut self, keys: Vec<Key>, time: u64) {
        if self.busy {
            self.again = true;
            return;
        }
        if self.tx.try_send(keys).is_ok() {
            self.began = time;
            self.busy = true;
            self.late = false;
            self.again = false
        }
    }
    fn retire(self) -> JoinHandle<()> {
        self.stop.store(true, Ordering::Release);
        drop(self.tx);
        self.thread
    }
}
#[derive(Default)]
struct Buddy {
    generation: u64,
    hwnd: Option<isize>,
    sample: Option<bool>,
    due: u64,
    worker: Option<JoinHandle<(u64, Option<bool>)>>,
    terminals: Vec<u64>,
}
// A UI Automation provider can stall outside our process. Never allow a new
// source generation or a mode switch to stack more probes behind a stalled one.
static PROBING: AtomicBool = AtomicBool::new(false);
struct ProbePermit;
impl ProbePermit {
    fn acquire() -> Option<Self> {
        PROBING
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Self)
    }
}
impl Drop for ProbePermit {
    fn drop(&mut self) {
        PROBING.store(false, Ordering::Release);
    }
}
impl Buddy {
    fn reset(&mut self, h: Option<isize>) {
        self.hwnd = h;
        self.generation = self.generation.wrapping_add(1);
        self.sample = None;
        self.due = 0
    }
    fn update(&mut self, h: Option<isize>, jobs: &[Job], tick: u64) -> bool {
        let terminal: Vec<_> = jobs
            .iter()
            .filter(|j| j.state.terminal())
            .map(|j| hash((&j.key, j.state, j.end)))
            .collect();
        let mut changed = false;
        if self.hwnd != h || terminal.iter().any(|x| !self.terminals.contains(x)) {
            self.reset(h);
            changed = true
        }
        self.terminals = terminal;
        if self.worker.as_ref().is_some_and(JoinHandle::is_finished) {
            if let Ok((n, value)) = self.worker.take().unwrap().join() {
                if n == self.generation {
                    changed |= self.sample != value;
                    self.sample = value
                }
            }
        }
        if let Some(h) = self
            .hwnd
            .filter(|_| tick >= self.due && self.worker.is_none())
        {
            let Some(permit) = ProbePermit::acquire() else {
                self.due = tick + 500;
                return changed;
            };
            self.due = tick + 6000;
            let n = self.generation;
            self.worker = thread::Builder::new()
                .name("workbuddy-button".into())
                .spawn(move || {
                    let _permit = permit;
                    (n, crate::uia::workbuddy(h))
                })
                .ok();
        }
        changed
    }
}
#[derive(Default)]
struct Slot {
    worker: Option<Worker>,
    retiring: Option<JoinHandle<()>>,
    notification: Option<Notification>,
    lifecycle: Lifecycle,
    visibility: Visibility,
    process: AppProcess,
    last: Option<Batch>,
    dirty: Option<u64>,
    ready: Option<Instant>,
    stats: Stats,
}
impl Slot {
    fn stop(&mut self, cutoff: i64) {
        if let Some(w) = self.worker.take() {
            self.retiring = Some(w.retire())
        }
        self.lifecycle.exit(cutoff);
        self.visibility = Visibility::default();
        self.last = None;
        self.dirty = None;
        self.ready = None;
        self.notification = None;
        self.stats = Stats::default();
        self.process = AppProcess::default()
    }
    fn retire_done(&mut self) -> bool {
        if self.retiring.as_ref().is_some_and(|t| !t.is_finished()) {
            return false;
        }
        if let Some(t) = self.retiring.take() {
            let _ = t.join();
        }
        true
    }
    fn harvest(&mut self, tick: u64) -> bool {
        let Some(worker) = &mut self.worker else {
            return false;
        };
        if !worker.busy {
            return false;
        }
        if tick.saturating_sub(worker.began) > BUDGET && !worker.late {
            worker.late = true;
            self.stats.late += 1
        }
        match worker.rx.try_recv() {
            Ok(sample) => {
                self.stats.scans += 1;
                self.stats.last_ms = sample.cost;
                self.stats.max_ms = self.stats.max_ms.max(sample.cost);
                self.stats.bytes = sample.out.bytes;
                self.stats.candidates = sample.out.candidates;
                self.stats.parsed = sample.out.parsed;
                self.stats.skipped = sample.out.skipped;
                self.stats.failed = sample.out.failed;
                worker.busy = false;
                self.last = Some(sample.out);
                self.ready = Some(sample.at);
                if worker.again {
                    self.dirty = Some(tick)
                }
                true
            }
            Err(TryRecvError::Empty) => false,
            Err(TryRecvError::Disconnected) => {
                self.stop(crate::now_ms());
                true
            }
        }
    }
}
/// Latest-only snapshot. The owner supplies a monotonic millisecond clock.
pub struct Monitor<D: Fold = Cursor> {
    home: PathBuf,
    slots: [Slot; 5],
    pub groups: Groups,
    watch: [bool; 5],
    inventory: Inventory,
    pub probe_error: bool,
    next: u64,
    deadline: Option<u64>,
    pending: bool,
    last_seen: i64,
    buddy: Buddy,
    buttons: bool,
    marker: std::marker::PhantomData<D>,
}
impl<D: Fold> Monitor<D> {
    pub fn new(home: PathBuf, watch: [bool; 5], buttons: bool) -> Self {
        Self {
            home,
            slots: array::from_fn(|_| Slot::default()),
            groups: Default::default(),
            watch,
            inventory: Default::default(),
            probe_error: false,
            next: 0,
            deadline: None,
            pending: false,
            last_seen: 0,
            buddy: Default::default(),
            buttons,
            marker: std::marker::PhantomData,
        }
    }
    pub fn stats(&self) -> [Stats; 5] {
        array::from_fn(|i| self.slots[i].stats)
    }
    pub fn active(&self) -> usize {
        self.slots.iter().filter(|s| s.worker.is_some()).count()
    }
    pub fn ready(&self) -> bool {
        self.slots
            .iter()
            .all(|s| s.process.pids.is_empty() || s.last.is_some())
    }
    pub fn wake(&mut self, i: App, tick: u64) {
        self.slots[i].dirty.get_or_insert(tick + DEBOUNCE);
    }
    pub fn set_watch(&mut self, watch: [bool; 5]) {
        if watch == self.watch {
            return;
        }
        for (i, &flag) in watch.iter().enumerate() {
            if flag != self.watch[i] {
                self.slots[i].stop(crate::now_ms());
                self.slots[i].lifecycle = Default::default();
                self.groups[i].clear();
                if i == 4 {
                    self.buddy.reset(None)
                }
            }
        }
        self.watch = watch;
        self.next = 0;
        self.pending = true;
    }
    pub fn tick(&mut self, tick: u64) -> bool {
        let probe = if tick >= self.next {
            match desktop::probe() {
                Ok(v) => {
                    self.probe_error = false;
                    Some(v)
                }
                Err(_) => {
                    self.next = tick + INTERVAL;
                    self.probe_error = true;
                    return false;
                }
            }
        } else {
            None
        };
        self.advance(tick, crate::now_ms(), probe)
    }
    pub fn advance(&mut self, tick: u64, now: i64, inventory: Option<Inventory>) -> bool {
        let refresh = inventory.is_some();
        if let Some(inv) = inventory {
            self.inventory = inv;
            self.next = tick + INTERVAL
        }
        let mut invalidate = false;
        for i in 0..5 {
            let slot = &mut self.slots[i];
            let process = &self.inventory[i];
            let exists = self.watch[i] && !process.pids.is_empty();
            let replaced = process.changed(&slot.process);
            if (!exists || replaced) && !slot.process.pids.is_empty() {
                slot.stop(if replaced { self.last_seen } else { now });
                self.groups[i].clear();
                self.pending = true;
                invalidate = true;
                if i == 4 {
                    self.buddy.reset(None);
                    self.buddy.terminals.clear()
                }
            }
            if !slot.retire_done() || !exists {
                continue;
            }
            let new = slot.process.pids.is_empty();
            if refresh || new {
                slot.process = process.clone();
                slot.dirty = Some(tick);
                self.pending = true
            }
            slot.stats.running = true;
            if slot.worker.is_none() && slot.dirty.is_some_and(|due| tick >= due) {
                match Worker::start::<D>(self.home.clone(), i) {
                    Ok(worker) => slot.worker = Some(worker),
                    Err(_) => {
                        slot.stats.failed = true;
                        slot.last = Some(Batch {
                            failed: true,
                            ..Default::default()
                        });
                        slot.dirty = Some(tick + INTERVAL);
                        continue;
                    }
                }
            }
            if slot.notification.is_none() && (refresh || new) {
                slot.notification = Notification::open(&sources::root(&self.home, i))
            }
            if let Some(n) = &slot.notification {
                match n.signaled() {
                    Ok(true) => {
                        slot.stats.notifications += 1;
                        slot.dirty.get_or_insert(tick + DEBOUNCE);
                    }
                    Ok(false) => {}
                    Err(()) => slot.notification = None,
                }
            }
            slot.stats.watching = slot.notification.is_some();
            if slot.harvest(tick) {
                self.pending = true
            }
            if let Some(worker) = &mut slot.worker {
                if slot.dirty.is_some_and(|t| tick >= t) {
                    slot.dirty = None;
                    worker.request(slot.lifecycle.observed(), tick);
                    self.deadline.get_or_insert(tick + BUDGET);
                }
                slot.stats.busy = worker.busy;
            }
        }
        if refresh {
            self.last_seen = now
        }
        if self.buttons {
            let slot = &self.slots[4];
            let jobs = slot
                .last
                .as_ref()
                .map(|b| b.jobs.as_slice())
                .unwrap_or_default();
            if self
                .buddy
                .update(slot.process.handles.first().copied(), jobs, tick)
            {
                self.pending = true
            }
        }
        if self.deadline.is_some_and(|at| tick < at) && self.slots.iter().any(|s| s.stats.busy) {
            return invalidate;
        }
        self.deadline = None;
        if !self.pending {
            return false;
        }
        self.pending = false;
        for (i, s) in self.slots.iter_mut().enumerate() {
            let mut view = s.visibility.sample(&s.process, now);
            let Some(batch) = &s.last else {
                self.groups[i].clear();
                continue;
            };
            if let Some(ready) = s.ready.take() {
                s.stats.lag_ms = ready.elapsed().as_millis() as u64
            }
            if i == 4 {
                view.busy = self.buddy.sample == Some(true)
            }
            let mut jobs = s
                .lifecycle
                .choose(i, batch.jobs.clone(), &view, batch.failed, now);
            if i == 4
                && self.buddy.hwnd.is_some()
                && self.buddy.sample.is_none()
                && self.buddy.worker.is_none()
                && !jobs.iter().any(|j| !j.key.sid.is_empty())
            {
                jobs = vec![Job::status(
                    4,
                    Status::Error,
                    "无法读取任务记录或界面控件，将自动重试",
                )]
            }
            self.groups[i] = jobs
        }
        true
    }
}
impl<D: Fold> Drop for Monitor<D> {
    fn drop(&mut self) {
        for s in &mut self.slots {
            s.stop(0)
        }
        for s in &mut self.slots {
            if let Some(t) = s.retiring.take() {
                let _ = t.join();
            }
        }
        if let Some(t) = self.buddy.worker.take() {
            if t.is_finished() {
                let _ = t.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_button_probe_across_source_generations() {
        let guard = ProbePermit::acquire().unwrap();
        assert!(ProbePermit::acquire().is_none());
        drop(guard);
        assert!(ProbePermit::acquire().is_some());
    }
    #[test]
    fn old_button_probe_fenced_by_terminal() {
        let mut b = Buddy {
            hwnd: Some(1),
            sample: Some(true),
            generation: 5,
            due: 6000,
            ..Default::default()
        };
        b.worker = Some(thread::spawn(|| (5, Some(true))));
        let mut j = Job::new(4, "a");
        j.finish(3000, Status::Done);
        b.update(None, &[j.clone()], 0);
        assert_eq!(b.generation, 6);
        assert!(b.sample.is_none());
        if let Some(worker) = b.worker.take() {
            let _ = worker.join();
        }
        assert!(!b.update(None, &[j], 1));
        assert!(b.sample.is_none())
    }
}
