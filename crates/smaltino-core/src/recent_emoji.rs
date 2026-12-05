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
//! here at once, before the account's copy comes back with sync.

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
pub(crate) struct PickedHere(std::sync::Mutex<Option<Ahead>>);

struct Ahead {
    /// The account's list as this device held it when one was last picked here.
    held: Vec<Entry>,
    /// That list with what was picked here since counted in, as the account will keep it.
    made: Vec<Entry>,
}

impl PickedHere {
    /// The list to offer from, given the account's list as this device holds it now: that
    /// list, or, while it is still the one an emoji was picked on here, what was made of it.
    fn over(&self, held: Vec<Entry>) -> Vec<Entry> {
        let mut ahead = self.0.lock().unwrap();
        match ahead.as_ref() {
            Some(ahead) if ahead.held == held => ahead.made.clone(),
            _ => {
                // Sync brought a newer list, which has what was picked here (or another
                // device's pick since, which was made on top of it).
                *ahead = None;
                held
            }
        }
    }

    /// `emoji` was picked here: counted once more here, from now on.
    fn picked(&self, held: Vec<Entry>, emoji: &str) {
        let mut ahead = self.0.lock().unwrap();
        let mut made = match ahead.take() {
            Some(ahead) if ahead.held == held => ahead.made,
            _ => held.clone(),
        };
        picked_once_more(&mut made, emoji);
        *ahead = Some(Ahead { held, made });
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
        self.emoji_picked_here.picked(held, emoji);
        let account = self.client.account();
        // What the server holds now, which another device may have changed.
        let mut recent = account
            .fetch_account_data(GlobalAccountDataEventType::from(EVENT_TYPE))
            .await?
            .map_or_default(|raw| entries(raw.json().get()));
        picked_once_more(&mut recent, emoji);
        account
            .set_account_data_raw(
                GlobalAccountDataEventType::from(EVENT_TYPE),
                Raw::new(&json!({ "recent_emoji": recent }))?.cast_unchecked(),
            )
            .await?;
        Ok(())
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
}
