use super::{
    lines::{check, scan},
    *,
};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
const DIRS: [&str; 5] = [
    ".codex/sessions",
    ".dsh/sessions",
    "AppData/Local/Doubao/User Data/Default/.doubao/agent_mode/workspace/.sessions",
    ".kimi-code/sessions",
    ".workbuddy/projects",
];
pub fn root(home: &Path, app: App) -> PathBuf {
    home.join(DIRS[app])
}

#[derive(Default, Clone, Debug)]
pub struct Batch {
    pub jobs: Vec<Job>,
    pub failed: bool,
    pub candidates: usize,
    pub parsed: usize,
    pub bytes: u64,
    pub skipped: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    mtime: u64,
    size: u64,
    created: u64,
}
impl Stamp {
    fn get(meta: &fs::Metadata) -> Self {
        Self {
            mtime: meta.last_write_time(),
            size: meta.file_size(),
            created: meta.creation_time(),
        }
    }
    fn ms(self) -> i64 {
        (self.mtime / 10000) as i64 - 11_644_473_600_000
    }
}
struct Entry<D> {
    stamp: Stamp,
    offset: u64,
    guard: u64,
    fold: D,
    job: Option<Job>,
}
struct Candidate {
    path: PathBuf,
    stamp: Stamp,
    rank: (bool, bool, bool, bool, i64),
}
pub struct Reader<D: Fold> {
    pub app: App,
    pub dir: PathBuf,
    cache: HashMap<PathBuf, Entry<D>>,
    sizes: HashMap<PathBuf, Stamp>,
    thread: String,
}
fn guard(file: &mut File, end: u64) -> io::Result<u64> {
    let mut bytes = [0; 256];
    let n = end.min(128) as usize;
    file.rewind()?;
    file.read_exact(&mut bytes[..n])?;
    file.seek(SeekFrom::Start(end - n as u64))?;
    file.read_exact(&mut bytes[128..128 + n])?;
    Ok(hash(bytes))
}
fn is_file(app: App, dir: &Path, p: &Path) -> bool {
    let Ok(segment) = p.strip_prefix(dir) else {
        return false;
    };
    let parts: Vec<_> = segment.iter().collect();
    let n = parts.len();
    match app {
        0 => p.extension().is_some_and(|e| e == "jsonl"),
        1 => p.extension().is_some_and(|e| e == "zstd"),
        2 => {
            n == 5 && parts[1] == "agents" && parts[3] == "system" && parts[4] == "trajectory.jsonl"
        }
        3 => {
            p.file_name().is_some_and(|f| f == "wire.jsonl")
                && (n < 3
                    || parts[n - 3] != "agents"
                    || parts[n - 2] == "main"
                    || parts[n - 2] == "root")
        }
        4 => n == 2 && p.extension().is_some_and(|e| e == "jsonl"),
        _ => false,
    }
}
fn session(app: App, dir: &Path, p: &Path) -> String {
    let segment = p.strip_prefix(dir).unwrap_or(p);
    let parts: Vec<_> = segment.iter().collect();
    let n = parts.len();
    match app {
        1 if n >= 2 => parts[n - 2].to_string_lossy().into_owned(),
        2 => parts[0].to_string_lossy().into_owned(),
        3 if n >= 4 && parts[n - 3] == "agents" => parts[n - 4].to_string_lossy().into_owned(),
        4 => p
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        _ => format!("file-{:016x}", hash(segment)),
    }
}
impl<D: Fold> Reader<D> {
    pub fn new(home: &Path, app: App) -> Self {
        Self {
            app,
            dir: root(home, app),
            cache: HashMap::new(),
            sizes: HashMap::new(),
            thread: if app == 0 {
                std::env::var("CODEX_THREAD_ID").unwrap_or_default()
            } else {
                String::new()
            },
        }
    }
    fn candidates(
        &self,
        now: i64,
        observed: &HashSet<Key>,
        stop: &AtomicBool,
        batch: &mut Batch,
    ) -> io::Result<Vec<Candidate>> {
        let mut files = vec![];
        let mut dirs = vec![(self.dir.clone(), 0u8)];
        let order =
            |a: &Candidate, b: &Candidate| b.rank.cmp(&a.rank).then_with(|| b.path.cmp(&a.path));
        while let Some((dir, depth)) = dirs.pop() {
            check(stop)?;
            let entries = match fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(err) => {
                    if err.kind() != io::ErrorKind::NotFound
                        || depth == 0 && !matches!(self.app, 2 | 4)
                    {
                        batch.failed = true
                    }
                    continue;
                }
            };
            for entry in entries {
                check(stop)?;
                let Ok(e) = entry else {
                    batch.failed = true;
                    continue;
                };
                let Ok(ty) = e.file_type() else { continue };
                if ty.is_symlink() {
                    continue;
                }
                if ty.is_dir() {
                    if depth
                        < match self.app {
                            2 => 4,
                            4 => 1,
                            _ => 24,
                        }
                        && e.metadata().is_ok_and(|m| m.file_attributes() & 0x400 == 0)
                    {
                        dirs.push((e.path(), depth + 1))
                    }
                    continue;
                }
                let p = e.path();
                if !ty.is_file() || !is_file(self.app, &self.dir, &p) {
                    continue;
                }
                let Ok(meta) = e.metadata() else { continue };
                let stamp = Stamp::get(&meta);
                let ts = stamp.ms();
                let prior = self.cache.get(&p).and_then(|c| c.job.as_ref());
                let waiting = prior.is_some_and(|j| !j.requests.is_empty());
                let live = prior.is_some_and(|j| j.end == 0 && observed.contains(&j.key));
                let here = !self.thread.is_empty()
                    && p.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .contains(&self.thread);
                let changed = self.sizes.get(&p).is_some_and(|&old| old != stamp);
                let updated = ts.max(prior.map(|j| j.updated).unwrap_or_default());
                if !waiting && !live && !here && !changed && updated < now - HISTORY {
                    continue;
                }
                if self.app == 2 && (ts > now + 5000 || stamp.size == 0) {
                    continue;
                }
                batch.candidates += 1;
                files.push(Candidate {
                    path: p,
                    stamp,
                    rank: (waiting, here, changed, live, updated),
                });
                if files.len() >= 128 {
                    files.sort_by(order);
                    files.truncate(64)
                }
            }
        }
        files.sort_by(order);
        files.truncate(64);
        Ok(files)
    }
    fn parse(
        &self,
        p: &Path,
        stamp: Stamp,
        prior: Option<&Entry<D>>,
        stop: &AtomicBool,
        batch: &mut Batch,
    ) -> io::Result<Entry<D>> {
        let mut file = File::open(p)?;
        let meta = file.metadata()?;
        if meta.len() < stamp.size || meta.creation_time() != stamp.created {
            return Err(io::Error::other("file changed"));
        }
        let (offset, mut fold) = if let Some(prev) = prior.filter(|x| {
            x.stamp.created == stamp.created
                && x.stamp.size < stamp.size
                && x.offset <= stamp.size
                && x.offset != 0
                && guard(&mut file, x.offset).ok() == Some(x.guard)
        }) {
            (prev.offset, prev.fold.clone())
        } else {
            (0, D::new(self.app, session(self.app, &self.dir, p)))
        };
        let end = scan(
            &mut file,
            offset,
            stamp.size,
            stamp.ms(),
            self.app == 1,
            &mut fold,
            stop,
        )?;
        let guard = guard(&mut file, end)?;
        batch.parsed += 1;
        batch.bytes += end - offset;
        let job = fold.job();
        Ok(Entry {
            stamp,
            offset: end,
            guard,
            fold,
            job,
        })
    }
    pub fn read(&mut self, observed: &[Key], stop: &AtomicBool) -> io::Result<Batch> {
        self.read_at(observed, stop, crate::now_ms())
    }
    pub fn read_at(&mut self, observed: &[Key], stop: &AtomicBool, now: i64) -> io::Result<Batch> {
        let mut out = Batch::default();
        let files = self.candidates(now, &observed.iter().cloned().collect(), stop, &mut out)?;
        self.sizes = files.iter().map(|f| (f.path.clone(), f.stamp)).collect();
        out.skipped = out.candidates.saturating_sub(32);
        let mut fresh = HashMap::new();
        for f in files.into_iter().take(32) {
            check(stop)?;
            let p = f.path;
            let stamp = f.stamp;
            let prior = self.cache.remove(&p);
            let entry = if prior.as_ref().is_some_and(|e| e.stamp == stamp) {
                prior.unwrap()
            } else {
                match self.parse(&p, stamp, prior.as_ref(), stop, &mut out) {
                    Ok(e) => e,
                    Err(e) => {
                        check(stop)?;
                        if e.kind() != io::ErrorKind::NotFound {
                            out.failed = true
                        }
                        continue;
                    }
                }
            };
            if let Some(j) = entry.job.as_ref() {
                out.jobs.push(j.clone())
            }
            fresh.insert(p, entry);
        }
        self.cache = fresh;
        Ok(out)
    }
}
