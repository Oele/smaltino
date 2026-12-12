//! The emoji the user picked, kept with the account so that every device (and Element, which
//! keeps them in the same place, `io.element.recent_emoji`) offers the same ones first: the
//! most often picked first, and of those picked as often, the one picked last (as in Slack).
//!
//! The account keeps them as Element Web wrote them first: each with how often it was picked,
//! in the order they were last picked; they are written back so, for Element to read as it
//! always did. The order they are offered in is made from that here, in one place for every
//! app. (The SDK's own `get_recent_emojis` reads them in the same order, as Element X offers
//! them; but its `add_recent_emoji` writes the list back in that order, losing the order they
//! were picked in, which decides between those picked as often.) One picked here is counted
//! here at once, before the account's copy comes back with sync; also where the copy written
//! for an earlier pick comes back after it.

use matrix_sdk::ruma::{UInt, events::GlobalAccountDataEventType, serde::Raw};
use serde::Deserialize;
use serde_json::json;

use crate::{App, Result};

/// How many of them are offered.
const OFFERED: usize = 24;

/// How many are kept with the account, as Element keeps them.
const KEPT: usize = 100;

/// Where the account keeps them.
const EVENT_TYPE: &str = "io.element.recent_emoji";

/// An emoji and how often it was picked, as the account keeps it.
type Entry = (String, UInt);

/// What was picked on this device before the account's copy, as sync brings it, had it.
#[derive(Default)]
pub(crate) struct PickedHere {
    picks: std::sync::Mutex<Picks>,
    /// Only the writers wait for one another, and only for this account.
    turn: tokio::sync::Mutex<()>,
}

#[derive(Default)]
struct Picks {
    /// What was picked here that the account's list may not have yet.
    ahead: Option<Ahead>,
    /// How many were picked here: each pick's number, to tell the lists written for them apart.
    counted: u64,
}

struct Ahead {
    /// The account's list as this device held it when one was last picked here.
    held: Vec<Entry>,
    /// That list with what was picked here since counted in, as the account will keep it.
    made: Vec<Entry>,
    /// The number of the last pick counted in `made`.
    last: u64,
    /// The lists written to the account for the picks counted in `made`, each with its pick's
    /// number.
    written: Vec<(u64, Vec<Entry>)>,
}

impl Ahead {
    /// Whether `held`, the account's list as this device holds it now, is behind what was
    /// made here: the list held when one was last picked here, or one written here for a pick
    /// before the last, which came back with sync after that (by then, on a busy machine, a
    /// second or more after it was written). The list written for the last pick has them all.
    fn behind(&self, held: &[Entry]) -> bool {
        self.held == held
            || self
                .written
                .iter()
                .any(|(pick, list)| *pick < self.last && list == held)
    }
}

impl PickedHere {
    /// The list to offer from, given the account's list as this device holds it now: that
    /// list, or, while it is still behind what was picked here, what was made of it.
    fn over(&self, held: Vec<Entry>) -> Vec<Entry> {
        let mut picks = self.picks.lock().unwrap();
        match picks.ahead.as_ref() {
            Some(ahead) if ahead.behind(&held) => ahead.made.clone(),
            _ => {
                // Sync brought a newer list, which has what was picked here (or another
                // device's pick since, which was made on top of it).
                picks.ahead = None;
                held
            }
        }
    }

    /// `emoji` was picked here: counted once more here, from now on. Returns the pick's
    /// number, for [`Self::writing`].
    fn picked(&self, held: Vec<Entry>, emoji: &str) -> u64 {
        let mut picks = self.picks.lock().unwrap();
        picks.counted += 1;
        let last = picks.counted;
        let (mut made, written) = match picks.ahead.take() {
            Some(ahead) if ahead.behind(&held) => (ahead.made, ahead.written),
            _ => (held.clone(), Vec::new()),
        };
        picked_once_more(&mut made, emoji);
        picks.ahead = Some(Ahead {
            held,
            made,
            last,
            written,
        });
        last
    }

    /// Count a pick here and add it to the latest list from the server.
    async fn record(
        &self,
        held: Vec<Entry>,
        emoji: &str,
        fetch: impl Future<Output = Result<Vec<Entry>>>,
        write: impl AsyncFnOnce(Vec<Entry>) -> Result<()>,
    ) -> Result<()> {
        let pick = self.picked(held, emoji);
        // The server replaces the whole list. Wait for the previous write before
        // fetching it, or two quick picks can both add one to the same old count.
        let _turn = self.turn.lock().await;
        let mut recent = fetch.await?;
        picked_once_more(&mut recent, emoji);
        self.writing(pick, recent.clone());
        write(recent).await
    }

    /// `list` is being written to the account for the pick numbered `pick`: when it comes
    /// back while a later pick is not in it, it is behind.
    fn writing(&self, pick: u64, list: Vec<Entry>) {
        if let Some(ahead) = self.picks.lock().unwrap().ahead.as_mut() {
            ahead.written.push((pick, list));
        }
    }
}

/// `emoji` was picked once more: counted, and first in the order they were last picked in.
fn picked_once_more(list: &mut Vec<Entry>, emoji: &str) {
    let count = list
        .iter()
        .position(|(kept, _)| kept == emoji)
        .map_or(UInt::MIN, |at| list.remove(at).1);
    list.insert(
        0,
        (emoji.to_owned(), count.saturating_add(UInt::from(1u32))),
    );
    list.truncate(KEPT);
}

/// The order they are offered in, made from a list in the order they were last picked: the
/// most often picked first, and of those picked as often, the one picked last.
fn most_often_first(mut list: Vec<Entry>) -> Vec<String> {
    // A stable sort: those picked as often keep the order they were picked in.
    list.sort_by(|(_, one), (_, other)| other.cmp(one));
    list.into_iter().map(|(emoji, _)| emoji).collect()
}

/// The emoji in the account's list, each with how often it was picked, in the list's order.
/// One that is not an emoji and a count is passed over, not the whole list.
fn entries(content: &str) -> Vec<Entry> {
    #[derive(Deserialize)]
    struct Content {
        #[serde(default)]
        recent_emoji: Vec<serde_json::Value>,
    }
    serde_json::from_str::<Content>(content).map_or_default(|content| {
        content
            .recent_emoji
            .into_iter()
            .filter_map(|entry| serde_json::from_value(entry).ok())
            .collect()
    })
}

impl App {
    /// The emoji picked, the most often picked first (and of those picked as often, the one
    /// picked last): as this device holds the account's list, with what was picked here
    /// before that came back.
    pub async fn recent_emoji(&self) -> Result<Vec<String>> {
        let held = self.held_recent_emoji().await?;
        Ok(most_often_first(self.emoji_picked_here.over(held))
            .into_iter()
            .take(OFFERED)
            .collect())
    }

    /// The account's list as this device holds it, in the order they were last picked.
    async fn held_recent_emoji(&self) -> Result<Vec<Entry>> {
        let raw = self
            .client
            .account()
            .account_data_raw(GlobalAccountDataEventType::from(EVENT_TYPE))
            .await?;
        Ok(raw.map_or_default(|raw| entries(raw.json().get())))
    }

    /// Tells the account that an emoji was picked: counted once more, on every device (on
    /// this one at once), and first in the order they were last picked in. (As the SDK's own
    /// `add_recent_emoji`, which fails where the account has kept none yet, and puts the
    /// rest in the order of how often they were picked.)
    pub async fn emoji_picked(&self, emoji: &str) -> Result<()> {
        let held = self.held_recent_emoji().await?;
        let account = self.client.account();
        self.emoji_picked_here
            .record(
                held,
                emoji,
                async {
                    Ok(account
                        .fetch_account_data(GlobalAccountDataEventType::from(EVENT_TYPE))
                        .await?
                        .map_or_default(|raw| entries(raw.json().get())))
                },
                async |recent| {
                    account
                        .set_account_data_raw(
                            GlobalAccountDataEventType::from(EVENT_TYPE),
                            Raw::new(&json!({ "recent_emoji": recent }))?.cast_unchecked(),
                        )
                        .await?;
                    Ok(())
                },
            )
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(emoji: &[(&str, u32)]) -> Vec<Entry> {
        emoji
            .iter()
            .map(|(e, count)| ((*e).to_owned(), UInt::from(*count)))
            .collect()
    }

    #[test]
    fn the_list_is_read_in_its_own_order_passing_over_what_is_no_emoji() {
        let content =
            r#"{"recent_emoji": [["👍", 1], ["🎉", 10], "🚀", ["😮"], [3, 2], ["😢", 2]]}"#;
        assert_eq!(
            entries(content),
            listed(&[("👍", 1), ("🎉", 10), ("😢", 2)])
        );
        assert_eq!(entries("{}"), Vec::new());
        assert_eq!(entries("not json"), Vec::new());
    }

    #[test]
    fn the_most_often_picked_come_first_and_of_those_picked_as_often_the_latest() {
        // Picked twice long ago stays ahead of picked once just now.
        assert_eq!(
            most_often_first(listed(&[("🚀", 1), ("🦊", 2)])),
            ["🦊", "🚀"]
        );
        assert_eq!(
            most_often_first(listed(&[
                ("👍", 1),
                ("🎉", 10),
                ("😢", 2),
                ("🚀", 1),
                ("🦊", 2),
            ])),
            ["🎉", "😢", "🦊", "👍", "🚀"]
        );
        assert_eq!(most_often_first(Vec::new()), Vec::<String>::new());
    }

    #[test]
    fn a_pick_is_counted_once_more_and_is_the_latest() {
        let mut list = listed(&[("🎉", 3), ("👍", 1)]);
        picked_once_more(&mut list, "👍");
        assert_eq!(list, listed(&[("👍", 2), ("🎉", 3)]));
        picked_once_more(&mut list, "🚀");
        assert_eq!(list, listed(&[("🚀", 1), ("👍", 2), ("🎉", 3)]));
        // No more than the account keeps: the one picked longest ago goes, however often.
        let mut full: Vec<Entry> = (0..KEPT)
            .map(|n| (n.to_string(), UInt::from(5u32)))
            .collect();
        picked_once_more(&mut full, "🦊");
        assert_eq!(full.len(), KEPT);
        assert_eq!(full[0], ("🦊".to_owned(), UInt::from(1u32)));
        assert_eq!(full[KEPT - 1].0, (KEPT - 2).to_string());
    }

    #[test]
    fn one_picked_here_is_counted_at_once_until_the_account_has_a_newer_list() {
        let here = PickedHere::default();
        let held = listed(&[("🎉", 2), ("👍", 1)]);
        assert_eq!(here.over(held.clone()), held);
        // Picked here: counted at once, while the account's copy is still the old one. As
        // often as 🎉 now, and picked later: first.
        here.picked(held.clone(), "👍");
        assert_eq!(here.over(held.clone()), listed(&[("👍", 2), ("🎉", 2)]));
        assert_eq!(most_often_first(here.over(held.clone())), ["👍", "🎉"]);
        // Another before that came back: on top of the first. Picked once just now, it
        // comes after those picked twice.
        here.picked(held.clone(), "🚀");
        assert_eq!(
            most_often_first(here.over(held.clone())),
            ["👍", "🎉", "🚀"]
        );
        // And 🎉 once more: three times now, so first.
        here.picked(held.clone(), "🎉");
        assert_eq!(
            here.over(held.clone()),
            listed(&[("🎉", 3), ("🚀", 1), ("👍", 2)])
        );
        assert_eq!(
            most_often_first(here.over(held.clone())),
            ["🎉", "👍", "🚀"]
        );
        // The account's copy moved on: that is what is offered from then on.
        let newer = listed(&[("🎉", 3), ("🚀", 1), ("👍", 2), ("🦊", 4)]);
        assert_eq!(here.over(newer.clone()), newer);
        assert_eq!(here.over(held.clone()), held);
    }

    #[cfg(not(target_family = "wasm"))]
    #[tokio::test]
    async fn two_quick_picks_count_twice_here_and_on_the_server() {
        use std::{cell::RefCell, pin::pin};

        use futures_util::poll;

        let here = PickedHere::default();
        let held = listed(&[("🦊", 2)]);
        let server = RefCell::new(held.clone());
        let pick = async || {
            here.record(
                held.clone(),
                "❤️",
                async { Ok(server.borrow().clone()) },
                async |list| {
                    // Stop just before the server receives the new list.
                    tokio::task::yield_now().await;
                    *server.borrow_mut() = list;
                    Ok(())
                },
            )
            .await
            .unwrap();
        };
        let mut first = pin!(pick());
        let mut second = pin!(pick());
        assert!(poll!(first.as_mut()).is_pending());
        assert!(poll!(second.as_mut()).is_pending());
        // Both count locally even while the first write is still in flight.
        let twice = listed(&[("❤️", 2), ("🦊", 2)]);
        assert_eq!(here.over(held.clone()), twice);
        first.await;
        assert_eq!(*server.borrow(), listed(&[("❤️", 1), ("🦊", 2)]));
        assert_eq!(here.over(server.borrow().clone()), twice);
        second.await;
        assert_eq!(*server.borrow(), twice);
    }

    /// The copy of the account's list written for one pick came back with sync after the next
    /// pick here: it does not have that one, which still counts. (It was taken for a newer list,
    /// and the heart picked a second time, as often as the fox and later, was offered after it
    /// again: the web's test of the reactions one touch away, once in a full check, 2026-12-08.)
    #[test]
    fn a_copy_written_for_an_earlier_pick_that_comes_back_after_the_next_leaves_that_counted() {
        let here = PickedHere::default();
        let held = listed(&[("🦊", 2)]);
        let first = here.picked(held.clone(), "❤️");
        let once = listed(&[("❤️", 1), ("🦊", 2)]);
        here.writing(first, once.clone());
        let second = here.picked(held.clone(), "❤️");
        let twice = listed(&[("❤️", 2), ("🦊", 2)]);
        here.writing(second, twice.clone());
        assert_eq!(most_often_first(here.over(held.clone())), ["❤️", "🦊"]);
        // The first copy comes back: behind, and the second pick still counts.
        assert_eq!(here.over(once.clone()), twice);
        assert_eq!(most_often_first(here.over(once.clone())), ["❤️", "🦊"]);
        // Picked once more on top of that copy: on top of what was made, not of the copy.
        let third = here.picked(once.clone(), "🚀");
        assert_eq!(
            here.over(once.clone()),
            listed(&[("🚀", 1), ("❤️", 2), ("🦊", 2)])
        );
        let all = listed(&[("🚀", 1), ("❤️", 2), ("🦊", 2)]);
        here.writing(third, all.clone());
        // The second copy comes back, behind the third pick; then the third, which has them all.
        assert_eq!(here.over(twice.clone()), all);
        assert_eq!(here.over(all.clone()), all);
        // From then on the account's list is what is offered, whatever comes.
        assert_eq!(here.over(twice.clone()), twice);
    }
}
