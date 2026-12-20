//! Local, bounded lifecycle evidence. No command lines, session text, exception payloads or paths.
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

const LIMIT: u64 = 128 * 1024;
const PREFIX: &str = "AIM1 ";
const CURRENT: &str = "host-events.log";
const PREVIOUS: &str = "host-events.previous.log";
static LOG: OnceLock<Mutex<Journal>> = OnceLock::new();

struct Journal(PathBuf);

fn regular(path: &Path, directory: bool) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_attributes() & 0x400 == 0 && m.is_dir() == directory => Ok(true),
        Ok(_) => Err(io::Error::other("unexpected type or reparse point")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}
fn existing(path: &Path) -> io::Result<Option<File>> {
    if !regular(path, false)? {
        return Ok(None);
    }
    let mut f = File::open(path)?;
    let mut prefix = [0u8; 5];
    f.read_exact(&mut prefix)?;
    if prefix != PREFIX.as_bytes() {
        return Err(io::Error::other("unrecognized log"));
    }
    Ok(Some(f))
}
impl Journal {
    fn open(root: &Path) -> io::Result<Self> {
        let log = Self(root.join("logs"));
        if !regular(&log.0, true)? {
            fs::create_dir(&log.0)?;
        }
        let previous = match existing(&log.0.join(CURRENT))? {
            None => "no_record",
            Some(mut f) => {
                let size = f.metadata()?.len();
                f.seek(SeekFrom::Start(size.saturating_sub(512)))?;
                let mut tail = String::new();
                f.take(512).read_to_string(&mut tail)?;
                if tail.ends_with('\n')
                    && tail
                        .lines()
                        .last()
                        .is_some_and(|s| s.starts_with(PREFIX) && s.contains(" event=end "))
                {
                    "ended"
                } else {
                    "unknown"
                }
            }
        };
        log.append(&format!("start previous={previous}"))?;
        Ok(log)
    }

    fn append(&self, event: &str) -> io::Result<()> {
        if !regular(&self.0, true)? {
            return Err(io::ErrorKind::NotFound.into());
        }
        let line = format!(
            "{PREFIX}unix_ms={} version={} event={event}\n",
            crate::now_ms(),
            crate::VERSION
        );
        if line.len() > 512 || !event.is_ascii() || event.contains(['\r', '\n']) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let path = self.0.join(CURRENT);
        let size = existing(&path)?
            .map(|f| f.metadata().map(|m| m.len()))
            .transpose()?
            .unwrap_or(0);
        let rotate = size + line.len() as u64 > LIMIT;
        if rotate {
            let prev = self.0.join(PREVIOUS);
            drop(existing(&prev)?);
            fs::rename(&path, &prev)?;
        }
        OpenOptions::new()
            .append(true)
            .create_new(rotate || size == 0)
            .open(&path)?
            .write_all(line.as_bytes())
    }
}

pub(super) fn record(event: &str) {
    if let Some(log) = LOG.get() {
        if let Ok(j) = log.lock() {
            let _ = j.append(event);
        }
    }
}
fn location(file: &str, line: u32, col: u32) -> String {
    let leaf = file.rsplit(['\\', '/']).next().unwrap_or("");
    let name = if leaf.len() <= 64
        && leaf.ends_with(".rs")
        && leaf
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
    {
        leaf
    } else {
        "unknown"
    };
    format!("panic source={name}:{line}:{col}")
}
pub(super) fn start(root: &Path) {
    let Ok(journal) = Journal::open(root) else {
        return;
    };
    if LOG.set(Mutex::new(journal)).is_err() {
        return;
    }
    let original = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // Panic can be caught by a reader. A panic record alone is not a process exit.
        if let Some(log) = LOG.get() {
            if let Ok(j) = log.try_lock() {
                let at = info
                    .location()
                    .map(|l| location(l.file(), l.line(), l.column()))
                    .unwrap_or_else(|| "panic source=unknown".into());
                let _ = j.append(&at);
            }
        }
        original(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Sandbox;
    #[test]
    fn end_unknown_and_privacy() {
        let tmp = Sandbox::new();
        let log = Journal::open(&tmp.0).unwrap();
        log.append("end reason=tray_exit").unwrap();
        let _ = Journal::open(&tmp.0).unwrap();
        let _ = Journal::open(&tmp.0).unwrap();
        let data = fs::read_to_string(log.0.join(CURRENT)).unwrap();
        assert!(data.contains("start previous=no_record\n"));
        assert!(data.contains("start previous=ended\n"));
        assert!(data.ends_with("start previous=unknown\n"));
        assert_eq!(
            location(r"C:\Users\private\src\gui\native.rs", 12, 4),
            "panic source=native.rs:12:4"
        );
        assert_eq!(
            location("secret\nname.rs", 5, 9),
            "panic source=unknown:5:9"
        );
        assert!(log.append("invalid\nevent=end reason=fake").is_err());
    }
    #[test]
    fn bounded_rotation_and_missing_permissions() {
        let tmp = Sandbox::new();
        let dir = tmp.0.join("logs");
        fs::write(&dir, b"occupied").unwrap();
        assert!(Journal::open(&tmp.0).is_err());
        assert_eq!(fs::read(&dir).unwrap(), b"occupied");
        fs::remove_file(&dir).unwrap();
        let j = Journal::open(&tmp.0).unwrap();
        for _ in 0..3 {
            let path = j.0.join(CURRENT);
            let f = OpenOptions::new().write(true).open(path).unwrap();
            f.set_len(LIMIT).unwrap();
            drop(f);
            j.append("tray action=Add result=ok").unwrap();
            assert_eq!(fs::metadata(dir.join(PREVIOUS)).unwrap().len(), LIMIT);
            assert!(fs::metadata(dir.join(CURRENT)).unwrap().len() < 512);
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        fs::write(dir.join(CURRENT), b"other application").unwrap();
        assert!(j.append("test").is_err());
        assert_eq!(fs::read(dir.join(CURRENT)).unwrap(), b"other application");
    }
}
