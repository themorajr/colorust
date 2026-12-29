//! One answer for several processes.
//!
//! Explorer starts one process per selected folder. Without coordination a
//! question about 20 folders would open 20 windows.

use crate::cache::Store;
use crate::error::{Context, Result};
use crate::win;
use std::fs;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const TICKS_PER_SECOND: u64 = 10_000_000;
/// Processes created this close together belong to the same click.
const WINDOW: u64 = 3 * TICKS_PER_SECOND;

/// Calls `ask`, unless a process of the same click already did. In that case
/// waits for it and returns its answer. An answer is a single line of text.
pub fn ask_once(
    store: &Store,
    topic: &str,
    ask: impl FnOnce() -> Result<String>,
) -> Result<String> {
    let started = win::process_start_time()?;
    fs::create_dir_all(store.root())
        .context(|| format!("cannot create {}", store.root().display()))?;
    let _lock = win::lock_mutex(&format!(r"Local\folder-color-{topic}"))?;

    let path = store.root().join(format!("last_{topic}.txt"));
    let last = fs::read_to_string(&path).ok().and_then(|s| Answer::parse(&s));
    if let Some(answer) = last.filter(|a| a.covers(started)) {
        return Ok(answer.text);
    }
    let text = ask()?;
    let answer = Answer { started, finished: now(), text };
    fs::write(&path, answer.to_string()).context(|| format!("cannot write {}", path.display()))?;
    Ok(answer.text)
}

/// Times are in 100 ns ticks since 1601, like process creation times.
#[derive(Debug, PartialEq, Eq)]
struct Answer {
    started: u64,
    finished: u64,
    text: String,
}

impl Answer {
    /// Whether a process created at `other` belongs to the same click: it was
    /// started together with the one that asked, and before the user answered.
    fn covers(&self, other: u64) -> bool {
        other.abs_diff(self.started) < WINDOW && other < self.finished
    }

    fn parse(s: &str) -> Option<Self> {
        let mut parts = s.splitn(3, ' ');
        Some(Self {
            started: parts.next()?.parse().ok()?,
            finished: parts.next()?.parse().ok()?,
            text: parts.next()?.to_owned(),
        })
    }
}

impl std::fmt::Display for Answer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {} {}", self.started, self.finished, self.text)
    }
}

fn now() -> u64 {
    const FROM_1601_TO_1970: Duration = Duration::from_secs(11_644_473_600);
    let since_1970 = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    ((since_1970 + FROM_1601_TO_1970).as_nanos() / 100) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answer_covers_only_the_same_click() {
        let at = |seconds: u64| (1000 + seconds) * TICKS_PER_SECOND;
        let answer = |finished| Answer { started: at(0), finished, text: "x".into() };
        assert!(answer(at(20)).covers(at(1)));
        assert!(!answer(at(20)).covers(at(10)), "a later click while the window was open");
        assert!(!answer(at(1)).covers(at(2)), "a new click right after answering");
    }

    #[test]
    fn answer_round_trips() {
        for text in ["cancelled", "#010203", ""] {
            let answer = Answer { started: 5, finished: 9, text: text.into() };
            assert_eq!(Answer::parse(&answer.to_string()), Some(answer));
        }
        assert_eq!(Answer::parse("junk"), None);
    }

    #[test]
    fn clock_matches_process_times() {
        let started = win::process_start_time().unwrap();
        assert!(started < now() && now() - started < 600 * TICKS_PER_SECOND);
    }
}
