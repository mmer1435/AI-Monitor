pub mod audit;
pub mod config;
pub mod dashboard;
pub mod desktop;
pub mod gui;
pub mod lifecycle;
pub mod model;
pub mod monitor;
pub mod sources;
pub mod startup;
pub mod uia;
pub mod usb;
pub mod win;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub fn now_ms() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|x| x.as_millis() as i64)
        .unwrap_or_default()
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU32, Ordering},
    };
    static N: AtomicU32 = AtomicU32::new(0);
    pub struct Sandbox(pub PathBuf);
    impl Sandbox {
        pub fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "aim-rs-test-{}-{}-{}",
                std::process::id(),
                crate::now_ms(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Sandbox {
        fn drop(&mut self) {
            if self.0.parent() == Some(std::env::temp_dir().as_path())
                && self
                    .0
                    .file_name()
                    .is_some_and(|s| s.to_string_lossy().starts_with("aim-rs-test-"))
            {
                fs::remove_dir_all(&self.0).unwrap();
                assert!(!self.0.exists())
            }
        }
    }
}
