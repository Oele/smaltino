// Copyright 2026 The Matrix.org Foundation C.I.C.
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// Changed for smaltino on 2026-12-26: `ThreadInfo::from_server`, what the server said of the
// thread, which the cache need not hold. See vendor/README.md and vendor/matrix-sdk-base.patch
// in the smaltino repository.

//! Threads types related to the Event Cache.

use ruma::{MilliSecondsSinceUnixEpoch, OwnedEventId};
use serde::{Deserialize, Serialize};

use crate::read_receipts::ReadReceipts;

/// All the information about a thread.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadInfo {
    /// The number of events in the thread.
    ///
    /// This doesn't include:
    /// - the thread root event itself
    /// - events sent by ignored users
    /// - redacted events.
    ///
    /// Thus, it can be zero!
    #[serde(default)] // For backwards compatibility.
    pub number_of_replies: u32,

    /// The ID of the latest event in the thread, if any.
    #[serde(default)] // For backwards compatibility.
    pub latest_event: Option<OwnedEventId>,

    /// Read receipts for the current thread.
    pub read_receipts: ReadReceipts,

    /// (smaltino) What the server said of the thread, when it last gave its
    /// root: the replies that the cache does not hold are counted in it.
    #[serde(default)] // For backwards compatibility.
    pub from_server: Option<ThreadFromServer>,
}

/// (smaltino) The replies of a thread as the server counted them, bundled with
/// the thread's root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadFromServer {
    /// How many replies there were.
    pub number_of_replies: u32,

    /// The latest one, unless it was redacted since.
    pub latest_event: Option<OwnedEventId>,

    /// When the latest one was sent: what is newer is not counted.
    pub latest_at: MilliSecondsSinceUnixEpoch,
}

impl ThreadInfo {
    /// Create a new [`ThreadInfo`].
    pub fn new() -> Self {
        Self {
            number_of_replies: 0,
            latest_event: None,
            read_receipts: ReadReceipts::default(),
            from_server: None,
        }
    }

    /// (smaltino) How many replies the thread has, where those sent at `held`
    /// are held here: those the server counted, and what came after them; or
    /// all that are held, where that is more.
    pub fn count_replies(&self, held: &[MilliSecondsSinceUnixEpoch]) -> u32 {
        let all = u32::try_from(held.len()).unwrap_or(u32::MAX);
        let Some(said) = &self.from_server else { return all };
        let newer = held.iter().filter(|at| **at > said.latest_at).count();
        let newer = u32::try_from(newer).unwrap_or(u32::MAX);
        all.max(said.number_of_replies.saturating_add(newer))
    }
}

impl Default for ThreadInfo {
    fn default() -> Self {
        Self::new()
    }
}
