use std::{collections::VecDeque, fmt::Write as _, sync::Mutex};

use super::{Instant, State};

const LIMIT: usize = 32;

/// One short history per signed-in client. Do not retain SDK events, even
/// temporarily in the log. Their error messages can include private data.
#[derive(Default)]
pub(super) struct SyncLog(Mutex<VecDeque<(Instant, &'static str)>>);

impl SyncLog {
    pub(super) fn note(&self, state: &State, now: Instant) {
        let name = match state {
            State::Idle => "idle",
            State::Running => "running",
            State::Offline => "offline",
            State::Terminated => "stopped",
            State::Error(_) => "error",
        };
        let mut entries = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if entries.back().is_some_and(|(_, last)| *last == name) {
            return;
        }
        if entries.len() == LIMIT {
            entries.pop_front();
        }
        entries.push_back((now, name));
    }

    pub(super) fn text(&self) -> String {
        let mut text = String::from("Sync log");
        let entries = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((start, _)) = entries.front() {
            for (at, name) in entries.iter() {
                let seconds = at.saturating_duration_since(*start).as_secs();
                write!(text, "\n{seconds}s {name}").expect("writing to a string");
            }
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use super::{Instant, State, SyncLog};

    #[test]
    fn only_status_changes_and_relative_seconds_leave_the_session() {
        let now = Instant::now();
        let log = SyncLog::default();
        for (i, state) in [
            State::Idle,
            State::Running,
            State::Running,
            State::Offline,
            State::Error(Arc::new(matrix_sdk_ui::sync_service::Error::Supervisor)),
            State::Terminated,
        ]
        .iter()
        .enumerate()
        {
            log.note(state, now + Duration::from_secs(i as u64));
        }
        assert_eq!(
            log.text(),
            "Sync log\n0s idle\n1s running\n3s offline\n4s error\n5s stopped"
        );
        let other = SyncLog::default();
        other.note(&State::Running, now);
        assert_eq!(other.text(), "Sync log\n0s running");
    }

    #[test]
    fn the_oldest_retained_change_starts_at_zero() {
        let now = Instant::now();
        let log = SyncLog::default();
        for i in 0..35 {
            let state = if i % 2 == 0 {
                State::Running
            } else {
                State::Offline
            };
            log.note(&state, now + Duration::from_secs(2 * i));
        }
        let text = log.text();
        assert_eq!(text.lines().count(), 33);
        assert!(text.starts_with("Sync log\n0s offline\n2s running\n"));
        assert!(text.ends_with("\n62s running"));
    }
}
