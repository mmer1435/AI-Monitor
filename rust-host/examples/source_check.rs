//! Developer-only, read-only comparison. Never print paths, session IDs or text.
use ai_monitor::{model::*, sources::LiveReader};
use std::{path::PathBuf, sync::atomic::AtomicBool};
fn main() {
    let home = PathBuf::from(std::env::var_os("USERPROFILE").unwrap());
    for (i, name) in NAMES.iter().enumerate() {
        let mut reader = LiveReader::new(&home, i);
        let time = std::time::Instant::now();
        let batch = reader.read(&[], &AtomicBool::new(false)).unwrap();
        let mut states = std::collections::BTreeMap::new();
        for j in &batch.jobs {
            *states.entry(j.state.label()).or_insert(0) += 1;
        }
        let again = reader.read(&[], &AtomicBool::new(false)).unwrap();
        println!(
            "{}: {:?} candidates={} parsed={} failed={} size={} cached-parse={} time={}ms",
            name,
            states,
            batch.candidates,
            batch.parsed,
            batch.failed,
            batch.bytes,
            again.parsed,
            time.elapsed().as_millis()
        );
    }
}
