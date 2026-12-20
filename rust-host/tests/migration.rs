//! Migration regressions shared by the production and F8 paths.
//! No access to application profiles or the physical panel.
mod common;
use ai_monitor::{
    audit::{resources, Audit},
    lifecycle::Cycle,
    model::{Groups, Status},
    now_ms,
    sources::{reference::Reference, Cursor, Fold, Reader},
};
use common::*;
use serde_json::json;
use std::{fs, io::Write, path::Path, sync::atomic::AtomicBool, thread, time::Instant};

fn sample<D: Fold>(r: &mut Reader<D>, state: Status) -> u64 {
    let b = r.read(&[], &AtomicBool::new(false)).unwrap();
    assert!(!b.failed);
    assert_eq!(b.jobs.len(), 1);
    assert_eq!(b.jobs[0].state, state);
    b.bytes
}

#[test]
fn large_codex_response_resolves_the_matching_question_after_the_final_byte() {
    let tmp = Sandbox::new();
    let ts = now_ms() - 3000;
    let file = path(&tmp.0, 0, "one");
    emit(&tmp.0, 0, "one", ts, false);
    append(&file, &bytes(0, &[ask(ts + 100, "a", 1)]));
    let mut live = Reader::<Cursor>::new(&tmp.0, 0);
    let mut audit = Reader::<Reference>::new(&tmp.0, 0);
    let size = fs::metadata(&file).unwrap().len();
    assert_eq!(sample(&mut live, Status::Input), size);
    assert_eq!(sample(&mut audit, Status::Input), size);
    let mut row = answer(ts + 200, "a", 0);
    row["payload"]["content"]
        .as_array_mut()
        .unwrap()
        .insert(0, json!({"image_url":"x".repeat(2_200_000)}));
    let mut big = bytes(0, &[row]);
    big.pop();
    let tail = big.pop().unwrap();
    append(&file, &big);
    assert_eq!(sample(&mut live, Status::Input), 0);
    assert_eq!(sample(&mut audit, Status::Input), 0);
    append(&file, &[tail, b'\n']);
    let len = big.len() as u64 + 2;
    assert_eq!(sample(&mut live, Status::Run), len);
    assert_eq!(sample(&mut audit, Status::Run), len);
    assert_eq!(sample(&mut live, Status::Run), 0);
}
#[test]
fn split_compressed_approval_has_no_early_projection() {
    let tmp = Sandbox::new();
    let t = now_ms() - 1000;
    let f = path(&tmp.0, 1, "one");
    emit(&tmp.0, 1, "one", t, false);
    let mut live = Reader::<Cursor>::new(&tmp.0, 1);
    let mut audit = Reader::<Reference>::new(&tmp.0, 1);
    let before = fs::metadata(&f).unwrap().len();
    let events = bytes(
        1,
        &[
            json!({"type":"approval/asked","time":t+200,"data":{"turn":1,"id":"a","toolName":"local"}}),
            json!({"type":"blob","data":"x".repeat(2_200_000)}),
        ],
    );
    let (body, tail) = events.split_at(events.len() - 2);
    append(&f, body);
    assert_eq!(sample(&mut live, Status::Run), before);
    assert_eq!(sample(&mut audit, Status::Run), before);
    append(&f, tail);
    assert_eq!(sample(&mut live, Status::Approve), events.len() as u64);
    assert_eq!(sample(&mut audit, Status::Approve), events.len() as u64);
    let decided = bytes(
        1,
        &[json!({"type":"approval/decided","time":t+300,"data":{"turn":1,"id":"a"}})],
    );
    append(&f, &decided);
    assert_eq!(sample(&mut live, Status::Run), decided.len() as u64);
    assert_eq!(sample(&mut audit, Status::Run), decided.len() as u64);
}
fn fill(home: &Path) {
    let mut row = Vec::with_capacity(2_100_096);
    row.extend_from_slice(b"{\"other\":\"");
    row.resize(2_097_152 + 65_535, b'x');
    row.extend_from_slice(b"\\\"q\\\\z\\n\",\"role\":\"other\"}\r\n");
    let frame = ruzstd::encoding::compress_to_vec(
        &row[..],
        ruzstd::encoding::CompressionLevel::Uncompressed,
    );
    for i in 0..5 {
        let p = path(home, i, "sample-a");
        let mut f = fs::OpenOptions::new().append(true).open(p).unwrap();
        for _ in 0..32 {
            f.write_all(if i == 1 { &frame } else { &row }).unwrap()
        }
        assert!(f.metadata().unwrap().len() > 64 << 20)
    }
}
fn batch<D: Fold + Send>(readers: &mut [Reader<D>; 5]) -> (Groups, [u64; 5]) {
    let mut sizes = [0u64; 5];
    let jobs = thread::scope(|s| {
        let mut threads = readers
            .iter_mut()
            .map(|r| s.spawn(move || r.read(&[], &AtomicBool::new(false)).unwrap()))
            .collect::<Vec<_>>()
            .into_iter();
        std::array::from_fn(|i| {
            let b = threads.next().unwrap().join().unwrap();
            assert!(!b.failed, "read error on {i}");
            assert_eq!(b.jobs.len(), 2);
            sizes[i] = b.bytes;
            b.jobs
        })
    });
    (jobs, sizes)
}

#[test]
#[ignore = "dedicated five-source stress test, needs 340 MiB of temporary storage"]
fn five_large_sessions_preserve_their_neighbors_and_read_only_the_new_events() {
    let tmp = Sandbox::new();
    let root = &tmp.0;
    let ts = now_ms() - 2000;
    ten(root, ts, false);
    fill(root);
    let mut live: [Reader<Cursor>; 5] = std::array::from_fn(|i| Reader::new(root, i));
    let mut reference: [Reader<Reference>; 5] = std::array::from_fn(|i| Reader::new(root, i));
    let mut a = Audit::new(root.clone(), root.clone());
    let mut cycles: [Cycle; 5] = Default::default();
    let start = Instant::now();
    let (mut main, sizes) = batch(&mut live);
    let live_ms = start.elapsed().as_millis();
    let (truth, compared) = batch(&mut reference);
    let both_ms = start.elapsed().as_millis();
    assert_eq!(sizes, compared);
    assert!(sizes.iter().all(|&size| size > 64 << 20));
    for (i, group) in main.iter_mut().enumerate() {
        assert_eq!(
            sizes[i],
            ["sample-a", "sample-b"]
                .into_iter()
                .map(|sid| fs::metadata(path(root, i, sid)).unwrap().len())
                .sum::<u64>()
        );
        assert!(group.iter().all(|j| j.state == Status::Run));
        cycles[i].update(group, 0, false);
    }
    a.compare(&main, &truth, [true; 5], now_ms());
    assert_eq!((a.diff, a.missed), (0, 0));
    let deltas: [u64; 5] = std::array::from_fn(|i| {
        let p = path(root, i, "sample-a");
        let before = fs::metadata(&p).unwrap().len();
        emit(root, i, "sample-a", ts + 1000, true);
        fs::metadata(p).unwrap().len() - before
    });
    let restart = Instant::now();
    let (mut main, increment) = batch(&mut live);
    let (truth, verified) = batch(&mut reference);
    let us = restart.elapsed().as_micros();
    assert_eq!(increment, verified);
    assert_eq!(increment, deltas);
    assert!(increment.iter().all(|n| (1..4096).contains(n)));
    a.compare(&main, &truth, [true; 5], now_ms());
    assert_eq!((a.diff, a.missed), (0, 0));
    for (i, group) in main.iter_mut().enumerate() {
        for (sid, expected) in [("sample-a", Status::Done), ("sample-b", Status::Run)] {
            let task = group
                .iter()
                .find(|j| j.key.sid == sid)
                .expect("missing session");
            assert_eq!(task.state, expected, "source {i}");
        }
        let first = cycles[i].selected.clone();
        for tick in [4999, 5000, 10000] {
            cycles[i].update(group, tick, false);
            assert_eq!(cycles[i].selected == first, tick != 5000);
        }
    }
    for (cached, count) in [batch(&mut live), batch(&mut reference)] {
        assert_eq!(count, [0; 5]);
        a.compare(&main, &cached, [true; 5], now_ms());
        assert_eq!((a.diff, a.missed), (0, 0));
    }
    drop((main, truth, live, reference, a));
    let r = resources().unwrap();
    eprintln!("five large + five small: bytes={sizes:?} live_ms={live_ms} both_ms={both_ms} appended={increment:?} both_us={us} cached=0 diff=0 peak={}/{} end={}/{}",r.peak_working,r.peak_commit,r.working,r.private);
    let base = tmp.0.clone();
    drop(tmp);
    assert!(!base.exists());
}
