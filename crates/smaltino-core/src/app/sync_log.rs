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
    use crate::SyncState;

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

    /// What a person wrote, who and where they are, and what lets them in may stand in what
    /// the SDK says of a failure. The log is made to be handed to somebody else: it says
    /// that something failed, and nothing of what the SDK said.
    #[test]
    fn nothing_the_sdk_says_of_a_failure_is_in_the_log() {
        let private = [
            "Shall we meet at Vera's at nine?",
            "Pottery on Tuesdays",
            "@vera:example.org",
            "!kiln:example.org",
            "#pottery:example.org",
            "$aWxsIG1lZXQgeW91IGF0IG5pbmU",
            "syt_dmVyYQ_kHgqVwZrTnLpXcBd_1x2y3z",
            "EsTc 1b9K 7hQm Vw3R",
            "https://matrix.example.org:8448/_matrix/client/v3/sync?access_token=secret",
            "192.0.2.17",
            "vera@example.org",
            "ABCDEFGHIJ",
        ];
        let now = Instant::now();
        let log = SyncLog::default();
        for (i, words) in private.iter().enumerate() {
            let state = State::Error(Arc::new(
                matrix_sdk_ui::room_list_service::Error::UnknownList((*words).to_owned()).into(),
            ));
            // (They are there to be let through: the app's own notice of the state has them.)
            let SyncState::Error { message } = state.clone().into() else {
                panic!("an error");
            };
            assert!(message.contains(words), "{message}");
            log.note(&State::Running, now + Duration::from_secs(2 * i as u64));
            log.note(&state, now + Duration::from_secs(2 * i as u64 + 1));
        }
        let text = log.text();
        assert_eq!(text.matches(" error").count(), private.len(), "{text}");
        for words in private {
            assert!(!text.contains(words), "{words} in {text}");
        }
        for line in text.lines().skip(1) {
            let (seconds, state) = line.split_once("s ").expect("a time and a state");
            assert!(seconds.parse::<u64>().is_ok(), "{line}");
            assert!(
                ["idle", "running", "offline", "stopped", "error"].contains(&state),
                "{line}"
            );
        }
    }
}
