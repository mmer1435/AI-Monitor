//! Read-only migration check. Compares the complete saved configuration with
//! the actual decoded settings, including optional extension keys in old files.
use ai_monitor::{config::Store, startup};
use std::{env, fs, path::PathBuf};
fn main() {
    let args: Vec<_> = env::args_os().skip(1).collect();
    assert_eq!(args.len(), 1, "pass the application directory");
    let root = PathBuf::from(&args[0]).canonicalize().unwrap();
    let root = PathBuf::from(root.to_str().unwrap().trim_start_matches(r"\\?\"));
    let exe = root.join("AI Monitor.exe");
    assert!(exe.is_file() && !exe.is_symlink());
    let store = Store { root };
    let (cfg, bad) = store.read();
    assert!(!bad && cfg.valid());
    let json: serde_json::Value = serde_json::from_slice(&fs::read(store.file()).unwrap()).unwrap();
    let decoded = serde_json::to_value(&cfg).unwrap();
    let old = json.as_object().unwrap();
    assert!(old.iter().all(|(k, v)| decoded.get(k) == Some(v)));
    let start = startup::enabled(&exe, &startup::folder().unwrap()).unwrap();
    println!("preserved={}/{} monitored={} auto_connect={} reconnect={} background={} existing_login_link={} manual_port={}",old.len(),decoded.as_object().unwrap().len(),cfg.watch.iter().filter(|v|**v).count(),cfg.auto_connect,cfg.reconnect,cfg.background,start,!cfg.port.is_empty());
}
