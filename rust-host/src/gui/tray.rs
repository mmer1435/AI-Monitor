//! Explorer owns the icon. Losing it never changes window visibility or process lifetime.
use super::State;

const CHECK_MS: u64 = 30_000;
const DELAYS: [u64; 4] = [1_000, 2_000, 5_000, 10_000];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Op {
    Add,
    Update,
    Probe,
    Delete,
}

#[derive(Default)]
pub(super) struct Tray {
    shown: Option<State>,
    due: u64,
    failures: usize,
}

impl Tray {
    pub fn reset(&mut self) {
        // Coalesce duplicate TaskbarCreated notifications during a failed attempt.
        if self.shown.take().is_some() {
            self.due = 0;
        }
    }

    pub fn poll(&mut self, now: u64, state: State, mut shell: impl FnMut(Op) -> bool) -> bool {
        let ok = match self.shown {
            None if now < self.due => return false,
            // Explorer may still have the icon after a timeout or a spurious reset.
            None => shell(Op::Add) || shell(Op::Update),
            Some(old) if old != state => shell(Op::Update),
            Some(_) if now < self.due => return true,
            // An overflow icon may have no usable rectangle. Confirm before declaring it lost.
            Some(_) => shell(Op::Probe) || shell(Op::Update),
        };
        if ok {
            self.shown = Some(state);
            self.due = now.saturating_add(CHECK_MS);
            self.failures = 0;
        } else {
            self.shown = None;
            self.due = now.saturating_add(DELAYS[self.failures]);
            self.failures = (self.failures + 1).min(DELAYS.len() - 1);
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::{Op::*, State::*, *};

    #[test]
    fn no_early_retry_even_on_status_changes_and_repeated_resets() {
        let mut t = Tray::default();
        for at in [0, 1000, 3000, 8000, 18000, 28000] {
            if at != 0 {
                t.reset();
                assert!(!t.poll(at - 1, Searching, |_| panic!("retry too early")));
            }
            let mut calls = vec![];
            assert!(!t.poll(at, Ready, |op| {
                calls.push(op);
                false
            }));
            assert_eq!(calls, [Add, Update]);
        }
        assert!(t.poll(38000, Ready, |op| op == Add));
        assert!(!t.poll(38001, Locked, |op| {
            assert_eq!(op, Update);
            false
        }));
        assert!(!t.poll(39000, Ready, |_| panic!("retry too early")));
        assert!(t.poll(39001, Ready, |op| op == Update));
    }

    #[test]
    fn idle_check_and_shell_restart() {
        let mut t = Tray::default();
        assert!(t.poll(0, Ready, |op| op == Add));
        for at in [1, 5000, 10000, 29999] {
            assert!(t.poll(at, Ready, |_| panic!("unchanged tooltip")));
        }
        assert!(t.poll(30000, Ready, |op| {
            assert_eq!(op, Probe);
            true
        }));
        assert!(t.poll(60000, Ready, |op| op == Update));
        assert!(t.poll(60001, Searching, |op| {
            assert_eq!(op, Update);
            true
        }));
        t.reset();
        assert!(t.poll(60002, Searching, |op| op == Add));
        assert!(!t.poll(90002, Searching, |_| false));
        assert!(t.poll(91002, Ready, |op| op == Add));
    }
}
