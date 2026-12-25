//! The account keeps emoji in the order they were last picked. Offer the most
//! often picked first, using that order for ties. Count a local pick at once,
//! even while an earlier one is on its way back with sync.
//!
//! The Matrix list is authoritative, even when empty. Until there is one,
//! read Element's tuples. Keep writing both, as other devices can still be
//! picking in Element. Each format keeps its own history once it has one.

use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

use matrix_sdk::ruma::{UInt, events::GlobalAccountDataEventType, serde::Raw};
use serde_json::{Map, Value, json};

use crate::{App, Result};

const OFFERED: usize = 24;
const KEPT: usize = 100;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Format {
    Matrix,
    Element,
}

impl Format {
    fn event_type(self) -> GlobalAccountDataEventType {
        match self {
            Self::Matrix => "m.recent_emoji",
            Self::Element => "io.element.recent_emoji",
        }
        .into()
    }
}

type Entry = (String, UInt);
type Held = Option<(Format, Vec<Entry>)>;

/// Keep extension fields on the event and on each Matrix entry. Only the
/// emoji and count are needed for ordering and matching sync responses.
#[derive(Default)]
struct History {
    list: Option<Vec<Entry>>,
    fields: Map<String, Value>,
    originals: HashMap<String, Value>,
}

impl History {
    fn read(format: Format, content: &str) -> Result<Self> {
        let Value::Object(mut fields) = serde_json::from_str(content)? else {
            return Ok(Self::default());
        };
        let mut originals = HashMap::new();
        let mut seen = HashSet::new();
        let list = match fields.remove("recent_emoji") {
            Some(Value::Array(rows)) => Some(
                rows.into_iter()
                    .filter_map(|row| match format {
                        Format::Matrix => {
                            let emoji = row.get("emoji")?.as_str()?.to_owned();
                            let total = UInt::try_from(row.get("total")?.as_u64()?).ok()?;
                            originals.entry(emoji.clone()).or_insert(row);
                            Some((emoji, total))
                        }
                        Format::Element => serde_json::from_value::<Entry>(row).ok(),
                    })
                    .filter(|(emoji, _)| seen.insert(emoji.clone()))
                    .take(KEPT)
                    .collect(),
            ),
            _ => None,
        };
        Ok(Self {
            list,
            fields,
            originals,
        })
    }

    fn content(mut self, format: Format, list: &[Entry]) -> Value {
        let rows = match format {
            Format::Matrix => Value::Array(
                list.iter()
                    .map(|(emoji, total)| {
                        let mut row = self
                            .originals
                            .remove(emoji)
                            .unwrap_or_else(|| json!({"emoji": emoji}));
                        row["total"] = json!(total);
                        row
                    })
                    .collect(),
            ),
            Format::Element => json!(list),
        };
        self.fields.insert("recent_emoji".to_owned(), rows);
        Value::Object(self.fields)
    }
}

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
    held: Held,
    /// That list with what was picked here since counted in, as the account will keep it.
    made: Vec<Entry>,
    /// The number of the last pick counted in `made`.
    last: u64,
    /// The lists written to the account for the picks counted in `made`, each with its pick's
    /// number.
    written: Vec<(u64, Format, Vec<Entry>)>,
}

impl Ahead {
    /// Whether `held`, the account's list as this device holds it now, is behind what was
    /// made here: the list held when one was last picked here, or one written here for a pick
    /// before the last, which came back with sync after that (by then, on a busy machine, a
    /// second or more after it was written). The list written for the last pick has them all.
    fn behind(&self, held: Option<&(Format, Vec<Entry>)>) -> bool {
        self.held.as_ref() == held
            || held.is_some_and(|(format, list)| {
                self.written.iter().any(|(pick, kind, entries)| {
                    // A compatibility write can come through sync before the first
                    // Matrix list. It cannot acknowledge the authoritative write.
                    (*pick < self.last || *kind == Format::Element)
                        && kind == format
                        && entries == list
                })
            })
    }
}

impl PickedHere {
    /// The list to offer from, given the account's list as this device holds it now: that
    /// list, or, while it is still behind what was picked here, what was made of it.
    fn over(&self, held: Held) -> Option<Vec<Entry>> {
        let mut picks = self.picks.lock().unwrap();
        match picks.ahead.as_ref() {
            Some(ahead) if ahead.behind(held.as_ref()) => Some(ahead.made.clone()),
            _ => {
                // Sync brought a newer list, which has what was picked here (or another
                // device's pick since, which was made on top of it).
                picks.ahead = None;
                held.map(|(_, list)| list)
            }
        }
    }

    /// `emoji` was picked here: counted once more here, from now on. Returns the pick's
    /// number, for [`Self::writing`].
    fn picked(&self, held: Held, emoji: &str) -> u64 {
        let mut picks = self.picks.lock().unwrap();
        picks.counted += 1;
        let last = picks.counted;
        let (mut made, written) = match picks.ahead.take() {
            Some(ahead) if ahead.behind(held.as_ref()) => (ahead.made, ahead.written),
            _ => (
                held.as_ref()
                    .map_or_else(Vec::new, |(_, entries)| entries.clone()),
                Vec::new(),
            ),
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

    /// Serialize the whole read/modify/write sequence for this account.
    async fn record<Read, Write>(
        &self,
        held: Held,
        emoji: &str,
        fetch: impl Fn(Format) -> Read,
        write: impl Fn(Format, Value) -> Write,
    ) -> Result<()>
    where
        Read: Future<Output = Result<History>>,
        Write: Future<Output = Result<()>>,
    {
        let pick = self.picked(held, emoji);
        let _turn = self.turn.lock().await;
        // A failed read is not an empty list. In particular, do not start a
        // new history when the list needed to seed it could not be fetched.
        let mut current = fetch(Format::Matrix).await?;
        let mut recent = match current.list.take() {
            Some(list) => list,
            None => fetch(Format::Element).await?.list.unwrap_or_default(),
        };
        picked_once_more(&mut recent, emoji);
        self.writing(pick, Format::Matrix, &recent);
        write(Format::Matrix, current.content(Format::Matrix, &recent)).await?;

        // The pick has been saved. A failed compatibility update must not
        // invite a retry of it. Fetch again even on migration: another device
        // may have changed Element's list while the Matrix write was pending.
        if let Ok(mut legacy) = fetch(Format::Element).await {
            if let Some(mut own) = legacy.list.take() {
                picked_once_more(&mut own, emoji);
                recent = own;
            }
            // When seeding from Matrix, the new list already includes this pick.
            self.writing(pick, Format::Element, &recent);
            let _ = write(Format::Element, legacy.content(Format::Element, &recent)).await;
        }
        Ok(())
    }

    /// Save a copy before sending: sync can arrive before the write returns.
    fn writing(&self, pick: u64, format: Format, list: &[Entry]) {
        if let Some(ahead) = self.picks.lock().unwrap().ahead.as_mut() {
            // The server can already know more than the local store. Rebase
            // only the latest pick so we never drop another one waiting here.
            if format == Format::Matrix && pick == ahead.last {
                list.clone_into(&mut ahead.made);
            }
            ahead.written.push((pick, format, list.to_vec()));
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
    list.into_iter()
        .map(|(emoji, _)| emoji)
        .filter(|emoji| recognised(emoji))
        .take(OFFERED)
        .collect()
}

/// Preserve unknown strings for other clients, without putting them in a
/// picker or offering them as one-touch reactions on this one.
fn recognised(emoji: &str) -> bool {
    // The mobile apps also offer names without variation selectors. Match
    // these even in keycaps and sequences joined by a zero-width joiner.
    static PLAIN: LazyLock<HashSet<String>> = LazyLock::new(|| {
        emojis::iter()
            .filter(|item| item.as_str().contains('\u{fe0f}'))
            .map(|item| item.as_str().replace('\u{fe0f}', ""))
            .collect()
    });
    emojis::get(emoji).is_some() || PLAIN.contains(emoji)
}

async fn held_list<Read>(fetch: impl Fn(Format) -> Read) -> Result<Held>
where
    Read: Future<Output = Result<History>>,
{
    for format in [Format::Matrix, Format::Element] {
        if let Some(list) = fetch(format).await?.list {
            return Ok(Some((format, list)));
        }
    }
    Ok(None)
}

impl App {
    /// The emoji picked most often, or an empty list if there is no history.
    pub async fn recent_emoji(&self) -> Result<Vec<String>> {
        Ok(self.recent_emoji_if_set().await?.unwrap_or_default())
    }

    /// None only where neither the account nor a pick here supplies a list.
    /// An empty list on the account takes precedence over any device cache.
    pub async fn recent_emoji_if_set(&self) -> Result<Option<Vec<String>>> {
        let held = self.held_recent_emoji().await?;
        Ok(self.emoji_picked_here.over(held).map(most_often_first))
    }

    async fn held_recent_emoji(&self) -> Result<Held> {
        let account = &self.client.account();
        held_list(|format| async move {
            account
                .account_data_raw(format.event_type())
                .await?
                .map(|raw| History::read(format, raw.json().get()))
                .transpose()
                .map(Option::unwrap_or_default)
        })
        .await
    }

    /// Count a pick here at once and update the latest lists on the server.
    pub async fn emoji_picked(&self, emoji: &str) -> Result<()> {
        let held = self.held_recent_emoji().await?;
        let account = &self.client.account();
        self.emoji_picked_here
            .record(
                held,
                emoji,
                |format| async move {
                    account
                        .fetch_account_data(format.event_type())
                        .await?
                        .map(|raw| History::read(format, raw.json().get()))
                        .transpose()
                        .map(Option::unwrap_or_default)
                },
                |format, content| async move {
                    account
                        .set_account_data_raw(
                            format.event_type(),
                            Raw::new(&content)?.cast_unchecked(),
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
    use std::cell::RefCell;

    impl PickedHere {
        fn synced(&self, list: &[Entry]) -> Vec<Entry> {
            self.over(Some((Format::Matrix, list.to_vec()))).unwrap()
        }
    }

    #[derive(Default)]
    struct Account {
        matrix: RefCell<Value>,
        element: RefCell<Value>,
    }

    impl Account {
        fn data(&self, format: Format) -> &RefCell<Value> {
            match format {
                Format::Matrix => &self.matrix,
                Format::Element => &self.element,
            }
        }

        fn read(&self, format: Format) -> History {
            History::read(format, &self.data(format).borrow().to_string()).unwrap()
        }

        async fn held(&self) -> Held {
            held_list(|format| async move { Ok(self.read(format)) })
                .await
                .unwrap()
        }

        async fn pick(&self, emoji: &str) {
            PickedHere::default()
                .record(
                    self.held().await,
                    emoji,
                    |format| async move { Ok(self.read(format)) },
                    |format, value| async move {
                        *self.data(format).borrow_mut() = value;
                        Ok(())
                    },
                )
                .await
                .unwrap();
        }
    }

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
            History::read(Format::Element, content).unwrap().list,
            Some(listed(&[("👍", 1), ("🎉", 10), ("😢", 2)]))
        );
        assert_eq!(History::read(Format::Element, "{}").unwrap().list, None);
        assert!(History::read(Format::Element, "not json").is_err());
    }

    #[test]
    fn matrix_preserves_unknown_emoji_and_extensions_and_limits_totals() {
        let data = json!({
            "vendor": {"colour":"blue"},
            "recent_emoji":[
                {"emoji":"mxc://example.org/cat","total":10,"name":"Cat"},
                {"emoji":"❤","total":UInt::MAX,"favourite":true},
                {"emoji":"👋🏽","total":2}, {"emoji":"🏳‍🌈","total":0},
                {"emoji":"👋🏽","total":20},
                {"emoji":"🎉","total":9_007_199_254_740_992_u64},
                {"emoji":"🎉","total":-1}, {"emoji":"🎉","total":0.5},
                {"emoji":"🎉","total":"1"}, {"emoji":"🎉"},
                {"emoji":false,"total":1}, ["🎉",3], null
            ]
        });
        let mut history = History::read(Format::Matrix, &data.to_string()).unwrap();
        let mut list = history.list.take().unwrap();
        assert_eq!(most_often_first(list.clone()), ["❤", "👋🏽", "🏳‍🌈"]);
        picked_once_more(&mut list, "❤");
        assert_eq!(
            history.content(Format::Matrix, &list),
            json!({
                "vendor":{"colour":"blue"},
                "recent_emoji":[
                    {"emoji":"❤","total":UInt::MAX,"favourite":true},
                    {"emoji":"mxc://example.org/cat","total":10,"name":"Cat"},
                    {"emoji":"👋🏽","total":2}, {"emoji":"🏳‍🌈","total":0}
                ]
            })
        );
    }

    #[test]
    fn both_formats_limit_history_before_ranking_and_skip_unknowns_before_display() {
        let mut rows = listed(&[("future", 100)]);
        rows.extend(
            emojis::iter()
                .take(KEPT)
                .map(|item| (item.as_str().to_owned(), UInt::MIN)),
        );
        let expected = rows[1..=OFFERED]
            .iter()
            .map(|(emoji, _)| emoji.clone())
            .collect::<Vec<_>>();
        for format in [Format::Matrix, Format::Element] {
            let raw = History::default().content(format, &rows);
            let kept = History::read(format, &raw.to_string())
                .unwrap()
                .list
                .unwrap();
            assert_eq!(kept, rows[..KEPT]);
            assert_eq!(most_often_first(kept), expected);
        }
    }

    #[cfg(not(target_family = "wasm"))]
    #[tokio::test]
    async fn an_explicit_empty_or_unknown_list_prevents_fallback() {
        let account = &Account::default();
        let here = PickedHere::default();
        let offered = async || here.over(account.held().await).map(most_often_first);
        assert_eq!(offered().await, None);
        here.picked(None, "🚀");
        assert_eq!(offered().await, Some(vec!["🚀".to_owned()]));
        *account.element.borrow_mut() = json!({"recent_emoji":[["🎉", 3]]});
        assert_eq!(offered().await, Some(vec!["🎉".to_owned()]));
        *account.matrix.borrow_mut() = json!({"recent_emoji":false});
        assert_eq!(offered().await, Some(vec!["🎉".to_owned()]));
        *account.matrix.borrow_mut() = json!({"recent_emoji":[]});
        assert_eq!(offered().await, Some(Vec::new()));
        *account.matrix.borrow_mut() = json!({"recent_emoji":[{"emoji":"future","total":50}]});
        assert_eq!(offered().await, Some(Vec::new()));
        *account.matrix.borrow_mut() = json!({"recent_emoji":[{"emoji":"👍","total":1}]});
        assert_eq!(offered().await, Some(vec!["👍".to_owned()]));
    }

    #[cfg(not(target_family = "wasm"))]
    #[tokio::test]
    async fn migration_seeds_matrix_but_rechecks_element_before_writing() {
        let account = &Account::default();
        *account.element.borrow_mut() = json!({"recent_emoji":[["👍",2],["future",3]]});
        PickedHere::default()
            .record(
                account.held().await,
                "👍",
                |format| async move { Ok(account.read(format)) },
                |format, value| async move {
                    *account.data(format).borrow_mut() = value;
                    if format == Format::Matrix {
                        // Another device picked in Element before our first write finished.
                        *account.element.borrow_mut() =
                            json!({"extra":42,"recent_emoji":[["🚀",5],["👍",7]]});
                    }
                    Ok(())
                },
            )
            .await
            .unwrap();
        assert_eq!(
            *account.matrix.borrow(),
            json!({"recent_emoji":[
                {"emoji":"👍","total":3},{"emoji":"future","total":3}
            ]})
        );
        assert_eq!(
            *account.element.borrow(),
            json!({"extra":42,"recent_emoji":[["👍",8],["🚀",5]]})
        );
        account.pick("🚀").await;
        assert_eq!(
            *account.matrix.borrow(),
            json!({"recent_emoji":[
                {"emoji":"🚀","total":1},{"emoji":"👍","total":3},{"emoji":"future","total":3}
            ]})
        );
        assert_eq!(
            *account.element.borrow(),
            json!({"extra":42,"recent_emoji":[["🚀",6],["👍",8]]})
        );
    }

    #[cfg(not(target_family = "wasm"))]
    #[tokio::test]
    async fn only_a_missing_element_list_is_seeded_from_matrix() {
        let account = &Account::default();
        *account.matrix.borrow_mut() = json!({"recent_emoji":[{"emoji":"👍","total":2}]});
        account.pick("👍").await;
        assert_eq!(
            *account.element.borrow(),
            json!({"recent_emoji":[["👍",3]]})
        );
        *account.element.borrow_mut() = json!({"recent_emoji":[]});
        account.pick("👍").await;
        assert_eq!(
            *account.element.borrow(),
            json!({"recent_emoji":[["👍",1]]})
        );
        assert_eq!(
            *account.matrix.borrow(),
            json!({"recent_emoji":[{"emoji":"👍","total":4}]})
        );
        *account.matrix.borrow_mut() = json!({"recent_emoji":[]});
        account.pick("🚀").await;
        assert_eq!(
            *account.matrix.borrow(),
            json!({"recent_emoji":[{"emoji":"🚀","total":1}]})
        );
        assert_eq!(
            *account.element.borrow(),
            json!({"recent_emoji":[["🚀",1],["👍",1]]})
        );
    }

    #[cfg(not(target_family = "wasm"))]
    #[tokio::test]
    async fn a_failed_authoritative_read_or_write_stops_the_update() {
        for failure in [Some(Format::Matrix), Some(Format::Element), None] {
            let here = PickedHere::default();
            let result = here
                .record(
                    None,
                    "🎉",
                    |format| async move {
                        if Some(format) == failure {
                            return Err(crate::Error::NotSignedIn);
                        }
                        Ok(History::default())
                    },
                    |format, _| async move {
                        assert_eq!(failure, None, "failed reads must not cause writes");
                        assert_eq!(format, Format::Matrix);
                        Err(crate::Error::NotSignedIn)
                    },
                )
                .await;
            assert!(result.is_err());
            assert_eq!(here.over(None), Some(listed(&[("🎉", 1)])));
        }
    }

    #[cfg(not(target_family = "wasm"))]
    #[tokio::test]
    async fn a_legacy_failure_does_not_invalidate_a_saved_pick() {
        for fail_read in [true, false] {
            let account = &Account::default();
            *account.matrix.borrow_mut() = json!({"recent_emoji":[{"emoji":"🎉","total":3}]});
            *account.element.borrow_mut() = json!({"recent_emoji":[["🎉",8]]});
            PickedHere::default()
                .record(
                    account.held().await,
                    "🎉",
                    |format| async move {
                        if fail_read && format == Format::Element {
                            return Err(crate::Error::NotSignedIn);
                        }
                        Ok(account.read(format))
                    },
                    |format, value| async move {
                        if format == Format::Element {
                            assert!(!fail_read);
                            return Err(crate::Error::NotSignedIn);
                        }
                        *account.matrix.borrow_mut() = value;
                        Ok(())
                    },
                )
                .await
                .unwrap();
            assert_eq!(
                *account.matrix.borrow(),
                json!({"recent_emoji":[{"emoji":"🎉","total":4}]})
            );
            assert_eq!(
                *account.element.borrow(),
                json!({"recent_emoji":[["🎉",8]]})
            );
        }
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
        assert_eq!(here.synced(&held), held);
        // Picked here: counted at once, while the account's copy is still the old one. As
        // often as 🎉 now, and picked later: first.
        here.picked(Some((Format::Matrix, held.clone())), "👍");
        assert_eq!(here.synced(&held), listed(&[("👍", 2), ("🎉", 2)]));
        assert_eq!(most_often_first(here.synced(&held)), ["👍", "🎉"]);
        // Another before that came back: on top of the first. Picked once just now, it
        // comes after those picked twice.
        here.picked(Some((Format::Matrix, held.clone())), "🚀");
        assert_eq!(most_often_first(here.synced(&held)), ["👍", "🎉", "🚀"]);
        // And 🎉 once more: three times now, so first.
        here.picked(Some((Format::Matrix, held.clone())), "🎉");
        assert_eq!(
            here.synced(&held),
            listed(&[("🎉", 3), ("🚀", 1), ("👍", 2)])
        );
        assert_eq!(most_often_first(here.synced(&held)), ["🎉", "👍", "🚀"]);
        // The account's copy moved on: that is what is offered from then on.
        let newer = listed(&[("🎉", 3), ("🚀", 1), ("👍", 2), ("🦊", 4)]);
        assert_eq!(here.synced(&newer), newer);
        assert_eq!(here.synced(&held), held);
    }

    #[cfg(not(target_family = "wasm"))]
    #[tokio::test]
    async fn two_quick_picks_count_twice_here_and_on_the_server() {
        use std::pin::pin;

        use futures_util::poll;

        for existing in [false, true] {
            let here = PickedHere::default();
            let server = &Account::default();
            if existing {
                *server.matrix.borrow_mut() = json!({"recent_emoji":[{"emoji":"🦊", "total":2}]});
            }
            let held = server.held().await;
            let pick = async || {
                here.record(
                    held.clone(),
                    "❤️",
                    |format| async move { Ok(server.read(format)) },
                    |format, value| async move {
                        // Pause before the server receives each write.
                        tokio::task::yield_now().await;
                        *server.data(format).borrow_mut() = value;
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
            let expected = |count| {
                let mut list = listed(&[("❤️", count)]);
                if existing {
                    list.extend(listed(&[("🦊", 2)]));
                }
                Some(list)
            };
            // Both count locally even while the first write is still in flight.
            assert_eq!(here.over(held.clone()), expected(2));
            first.await;
            for format in [Format::Matrix, Format::Element] {
                let once = server.read(format).list.unwrap();
                assert_eq!(Some(once.clone()), expected(1));
                assert_eq!(here.over(Some((format, once))), expected(2));
            }
            second.await;
            for format in [Format::Matrix, Format::Element] {
                assert_eq!(server.read(format).list, expected(2));
            }
            assert_eq!(here.over(server.held().await), expected(2));
        }
    }

    /// The copy of the account's list written for one pick came back with sync after the next
    /// pick here: it does not have that one, which still counts. (It was taken for a newer list,
    /// and the heart picked a second time, as often as the fox and later, was offered after it
    /// again: the web's test of the reactions one touch away, once in a full check, 2026-12-08.)
    #[test]
    fn a_copy_written_for_an_earlier_pick_that_comes_back_after_the_next_leaves_that_counted() {
        let here = PickedHere::default();
        let held = listed(&[("🦊", 2)]);
        let first = here.picked(Some((Format::Matrix, held.clone())), "❤️");
        let once = listed(&[("❤️", 1), ("🦊", 2)]);
        here.writing(first, Format::Matrix, &once);
        let second = here.picked(Some((Format::Matrix, held.clone())), "❤️");
        let twice = listed(&[("❤️", 2), ("🦊", 2)]);
        here.writing(second, Format::Matrix, &twice);
        assert_eq!(most_often_first(here.synced(&held)), ["❤️", "🦊"]);
        // The first copy comes back: behind, and the second pick still counts.
        assert_eq!(here.synced(&once), twice);
        assert_eq!(most_often_first(here.synced(&once)), ["❤️", "🦊"]);
        // Picked once more on top of that copy: on top of what was made, not of the copy.
        let third = here.picked(Some((Format::Matrix, once.clone())), "🚀");
        assert_eq!(
            here.synced(&once),
            listed(&[("🚀", 1), ("❤️", 2), ("🦊", 2)])
        );
        let all = listed(&[("🚀", 1), ("❤️", 2), ("🦊", 2)]);
        here.writing(third, Format::Matrix, &all);
        // The second copy comes back, behind the third pick; then the third, which has them all.
        assert_eq!(here.synced(&twice), all);
        assert_eq!(here.synced(&all), all);
        // From then on the account's list is what is offered, whatever comes.
        assert_eq!(here.synced(&twice), twice);
    }
}
