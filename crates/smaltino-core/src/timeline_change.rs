//! An open timeline's updates as changes to the list the interface has, rather than the
//! whole list every time (`App::open_timeline_changes` and its siblings).
//!
//! The list itself is made as it always was (`snapshot` in `timeline.rs`): the local copies
//! of messages that are also there as sent are left out, what this device sent stands in the
//! order the server took it, the line above what is new is drawn where the reader left, and
//! everyone is named as far as they are known. None of that maps one SDK change to one
//! change of the list, so the list is not changed along with the SDK: it is compared, item
//! by item, with the one sent before, and what differs goes out. In debug builds (every
//! test) every update is compared so, whichever way it goes out, and the changes are checked
//! to give exactly the new list.

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use serde::Serialize;

use crate::{Callback, TimelineItem};

/// One change to the list of an open timeline's items, as `App::open_timeline_changes` and
/// its siblings tell an interface of them. A batch of them, made in order, each to the list
/// as the one before left it, turns the list the interface had into the one the timeline
/// shows now: every `at` counts in the list as it is when its change is made. An item that
/// no change names is the same as before, so the interface can keep what it made of it.
///
/// An item that moved is taken out where it was and put in where it is. Where an `at` does
/// not fit the interface's list, that list is not what the core thinks it is: `apply_to`
/// says so, and `TimelineHandle::resend` has the whole list sent again.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
// As with `TimelineItem`: sent straight away, never kept in bulk; a box would only complicate
// the generated bindings.
#[allow(clippy::large_enum_variant)]
pub enum TimelineChange {
    /// The whole list, in place of whatever the interface had. The first change of every
    /// timeline is one; so is one where more than half of the list changed at once, one
    /// after the timeline had to be built again, and one the interface asked for
    /// (`TimelineHandle::resend`).
    Reset { items: Vec<TimelineItem> },
    /// `items` go in at `at`: the first of them at `at`, the others after it, in order.
    Insert { at: u32, items: Vec<TimelineItem> },
    /// `count` items go, from the one at `at` on.
    Remove { at: u32, count: u32 },
    /// The item at `at` changed: `item`, which has the same `id`, takes its place.
    Set { at: u32, item: TimelineItem },
}

impl TimelineChange {
    /// Makes this change to `items`, the list as the changes before it left it. False where
    /// it does not fit that list (an `at` past its end, or a count beyond it), which leaves
    /// `items` as it was.
    pub fn apply_to(self, items: &mut Vec<TimelineItem>) -> bool {
        let fits = |at: u32, count: usize| {
            usize::try_from(at)
                .ok()
                .filter(|at| at.checked_add(count).is_some_and(|end| end <= items.len()))
        };
        match self {
            Self::Reset { items: all } => *items = all,
            Self::Insert { at, items: new } => {
                let Some(at) = fits(at, 0) else {
                    return false;
                };
                items.splice(at..at, new);
            }
            Self::Remove { at, count } => {
                let Some(count) = usize::try_from(count).ok() else {
                    return false;
                };
                let Some(at) = fits(at, count) else {
                    return false;
                };
                items.drain(at..at + count);
            }
            Self::Set { at, item } => {
                let Some(at) = fits(at, 1) else {
                    return false;
                };
                items[at] = item;
            }
        }
        true
    }
}

/// An index as the bindings carry it. A list of more than four billion items is not
/// sent anyway.
fn index(at: usize) -> u32 {
    u32::try_from(at).unwrap_or(u32::MAX)
}

/// The changes that turn `before` into `now`, as few as it takes; or one `Reset` with all
/// of `now`, where more than half of the longer of the two would change.
///
/// Items are matched by `id`. What is the same at the start and at the end is passed over
/// (changed in place where it changed). In between, the items that keep their order among
/// each other stay, as many as can (the longest increasing subsequence, as Vue and ivi find
/// it); what is gone, or moved, is taken out, and what is new, or moved, is put in. The
/// changes come in the order they are to be made: those at the start, then those in
/// between (what goes, from the front, then what comes, from the front), then those at the
/// end. An `id` twice in a list does not make them wrong, only more.
fn changes(before: &[Arc<TimelineItem>], now: &[Arc<TimelineItem>]) -> Vec<TimelineChange> {
    let start = before
        .iter()
        .zip(now)
        .take_while(|(was, is)| Arc::ptr_eq(was, is) || was.id() == is.id())
        .count();
    let end = before[start..]
        .iter()
        .rev()
        .zip(now[start..].iter().rev())
        .take_while(|(was, is)| Arc::ptr_eq(was, is) || was.id() == is.id())
        .count();
    let (old, new) = (
        &before[start..before.len() - end],
        &now[start..now.len() - end],
    );

    let mut out = Vec::new();
    // How many items the changes name: changed, put in, or taken out.
    let mut weight = 0;
    for (at, (was, is)) in before.iter().zip(now).take(start).enumerate() {
        weight += set(&mut out, was, is, at);
    }

    // In between: where each new item is, by id; then, for each old one that is still there,
    // where it is now. Those whose places keep their order stay.
    let place: HashMap<&str, usize> = new
        .iter()
        .enumerate()
        .map(|(at, item)| (item.id(), at))
        .collect();
    let kept: Vec<(usize, usize)> = old
        .iter()
        .enumerate()
        .filter_map(|(at, item)| Some((at, *place.get(item.id())?)))
        .collect();
    // For each new item, the old one that stays as it.
    let mut stays: Vec<Option<usize>> = vec![None; new.len()];
    let mut staying = vec![false; old.len()];
    for (was, is) in increasing(&kept) {
        stays[is] = Some(was);
        staying[was] = true;
    }
    // What goes, in runs, from the front; each `at` after what went before it.
    let mut gone = 0;
    let mut at = 0;
    while at < old.len() {
        if staying[at] {
            at += 1;
            continue;
        }
        let run = staying[at..].iter().take_while(|stays| !**stays).count();
        out.push(TimelineChange::Remove {
            at: index(start + at - gone),
            count: index(run),
        });
        (gone, at, weight) = (gone + run, at + run, weight + run);
    }
    // What comes, in runs, from the front, among what stayed; and what changed of that.
    let mut coming = None;
    for (at, is) in new.iter().enumerate() {
        let Some(was) = stays[at] else {
            coming.get_or_insert(at);
            continue;
        };
        if let Some(from) = coming.take() {
            weight += at - from;
            out.push(TimelineChange::Insert {
                at: index(start + from),
                items: owned(&new[from..at]),
            });
        }
        weight += set(&mut out, &old[was], is, start + at);
    }
    if let Some(from) = coming {
        weight += new.len() - from;
        out.push(TimelineChange::Insert {
            at: index(start + from),
            items: owned(&new[from..]),
        });
    }

    let (old_end, new_end) = (before.len() - end, now.len() - end);
    for (offset, (was, is)) in before[old_end..].iter().zip(&now[new_end..]).enumerate() {
        weight += set(&mut out, was, is, new_end + offset);
    }

    if weight * 2 > before.len().max(now.len()) {
        return vec![TimelineChange::Reset { items: owned(now) }];
    }
    out
}

/// Adds a `Set` of `is` at `at` to `out` where it differs from what `was` there. Gives how
/// many items that names: one or none.
fn set(
    out: &mut Vec<TimelineChange>,
    was: &Arc<TimelineItem>,
    is: &Arc<TimelineItem>,
    at: usize,
) -> usize {
    if Arc::ptr_eq(was, is) || **was == **is {
        return 0;
    }
    out.push(TimelineChange::Set {
        at: index(at),
        item: (**is).clone(),
    });
    1
}

/// Public callbacks own the records they receive. Unchanged rows stay shared inside the core.
fn owned(items: &[Arc<TimelineItem>]) -> Vec<TimelineItem> {
    items.iter().map(|item| (**item).clone()).collect()
}

/// The longest run of `pairs` whose second halves increase, as the pairs; `pairs` are in
/// the order of their first halves.
fn increasing(pairs: &[(usize, usize)]) -> Vec<(usize, usize)> {
    // `ends[n]`: the pair that ends the run of n + 1 found so far whose end is smallest.
    let mut ends: Vec<usize> = Vec::new();
    // For each pair, the one before it in the run it ends.
    let mut before: Vec<Option<usize>> = vec![None; pairs.len()];
    for (at, (_, place)) in pairs.iter().enumerate() {
        let length = ends.partition_point(|end| pairs[*end].1 < *place);
        before[at] = length.checked_sub(1).map(|shorter| ends[shorter]);
        if length == ends.len() {
            ends.push(at);
        } else {
            ends[length] = at;
        }
    }
    let mut run = Vec::with_capacity(ends.len());
    let mut at = ends.last().copied();
    while let Some(here) = at {
        run.push(pairs[here]);
        at = before[here];
    }
    run.reverse();
    run
}

/// Where an open timeline's updates go.
#[derive(Clone)]
pub(crate) enum Sink {
    /// The whole list, every time (`App::open_timeline`).
    Lists(Arc<Callback<Vec<TimelineItem>>>),
    /// What changed (`App::open_timeline_changes`).
    Changes(Arc<Callback<Vec<TimelineChange>>>),
}

impl Sink {
    // In the browser nothing here is `Send`, and nothing needs to be: there is one thread.
    #[allow(clippy::arc_with_non_send_sync)]
    pub(crate) fn lists(on_update: Callback<Vec<TimelineItem>>) -> Self {
        Self::Lists(Arc::new(on_update))
    }

    #[allow(clippy::arc_with_non_send_sync)]
    pub(crate) fn changes(on_changes: Callback<Vec<TimelineChange>>) -> Self {
        Self::Changes(Arc::new(on_changes))
    }
}

/// Sends an open timeline's updates to its sink, and keeps what was sent, to tell the next
/// one as changes to it.
pub(crate) struct Delivery {
    sink: Sink,
    /// The list the interface has: the last one sent, once one was. Kept for a sink of
    /// changes; in debug builds for both, where every update is checked.
    sent: Option<Vec<Arc<TimelineItem>>>,
    /// Whether the next update goes whole, whatever changed: after the timeline was built
    /// again.
    whole: bool,
    /// Asked when the interface wants it whole.
    resend: Arc<Resend>,
}

impl Delivery {
    pub(crate) fn new(sink: Sink) -> Self {
        Self {
            sink,
            sent: None,
            whole: false,
            resend: Arc::default(),
        }
    }

    /// What has the next update go whole when asked (`TimelineHandle::resend`).
    pub(crate) fn resend(&self) -> Arc<Resend> {
        self.resend.clone()
    }

    /// Has the next update go whole, as a `Reset`.
    pub(crate) fn whole_next(&mut self) {
        self.whole = true;
    }

    /// Sends what the timeline shows now: the list itself, or what changed since the list
    /// sent last, if anything did (nothing is sent where nothing changed).
    pub(crate) fn send(&mut self, shown: Vec<Arc<TimelineItem>>) {
        // (Both looked at, and so put back: not `||`.)
        let whole = std::mem::take(&mut self.whole) | self.resend.taken();
        match &self.sink {
            Sink::Lists(on_update) => {
                #[cfg(debug_assertions)]
                {
                    check(
                        self.sent.as_deref(),
                        &changes_since(self.sent.as_deref(), &shown, whole),
                        &shown,
                    );
                    self.sent = Some(shown.clone());
                }
                on_update(owned(&shown));
            }
            Sink::Changes(on_changes) => {
                let changes = changes_since(self.sent.as_deref(), &shown, whole);
                #[cfg(debug_assertions)]
                check(self.sent.as_deref(), &changes, &shown);
                self.sent = Some(shown);
                if !changes.is_empty() {
                    on_changes(changes);
                }
            }
        }
    }
}

/// The changes from what was `sent` to what is shown `now`: all of it the first time, and
/// where it is to go `whole`.
fn changes_since(
    sent: Option<&[Arc<TimelineItem>]>,
    now: &[Arc<TimelineItem>],
    whole: bool,
) -> Vec<TimelineChange> {
    match sent {
        Some(sent) if !whole => changes(sent, now),
        _ => vec![TimelineChange::Reset { items: owned(now) }],
    }
}

/// Fails where `changes`, made to what was `sent`, do not give exactly what is `shown`: an
/// interface would show a wrong list without anyone knowing. Only in debug builds, which
/// every test runs.
#[cfg(debug_assertions)]
fn check(
    sent: Option<&[Arc<TimelineItem>]>,
    changes: &[TimelineChange],
    shown: &[Arc<TimelineItem>],
) {
    let mut list = sent.map_or_else(Vec::new, owned);
    for change in changes {
        assert!(
            change.clone().apply_to(&mut list),
            "TIMELINE CHANGES WRONG: {change:?} does not fit a list of {}",
            list.len()
        );
    }
    assert!(
        list.iter().eq(shown.iter().map(AsRef::as_ref)),
        "TIMELINE CHANGES WRONG: {changes:?} do not give what the timeline shows"
    );
}

/// An interface's request to have the whole list of an open timeline sent again
/// (`TimelineHandle::resend`).
#[derive(Debug, Default)]
pub(crate) struct Resend {
    asked: AtomicBool,
    /// Wakes the timeline's task, which may have nothing else to do.
    pub(crate) told: tokio::sync::Notify,
}

impl Resend {
    pub(crate) fn ask(&self) {
        self.asked.store(true, Ordering::SeqCst);
        self.told.notify_one();
    }

    /// Whether it was asked since the last time this was looked at.
    fn taken(&self) -> bool {
        self.asked.swap(false, Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::{Delivery, Sink, TimelineChange, changes};
    use crate::{EventBody, Person, Reaction, Reader, SendState, TimelineItem};

    /// A message by its item ID, with `text` for what it says.
    fn message(id: &str, text: &str) -> TimelineItem {
        TimelineItem::Event {
            id: id.to_owned(),
            event_id: Some(format!("${id}")),
            sender: "@them:example.org".to_owned(),
            sender_name: Some("Them".to_owned()),
            sender_name_ambiguous: false,
            sender_avatar: Some("mxc://example.org/them".to_owned()),
            timestamp: 1_764_700_000_000,
            is_own: false,
            body: EventBody::Text {
                text: text.to_owned(),
                html: None,
            },
            edited: false,
            send_state: None,
            reactions: Vec::new(),
            reply_to: None,
            forwarded_from: None,
            thread: None,
            editable: false,
            actionable: true,
            read_by: Vec::new(),
            highlighted: false,
            names_room: false,
            effect: None,
            effect_until: None,
            emoji_only: false,
            words: None,
            links: None,
            typed: None,
            shield: None,
            shared_by: None,
            link_preview: crate::BundledPreview::Absent,
            folds: false,
        }
    }

    fn messages(ids: &[&str]) -> Vec<TimelineItem> {
        ids.iter().map(|id| message(id, id)).collect()
    }

    fn new_line() -> TimelineItem {
        TimelineItem::ReadMarker {
            id: "new-line".to_owned(),
        }
    }

    fn person(user_id: &str, name: Option<&str>) -> Person {
        Person {
            user_id: user_id.to_owned(),
            display_name: name.map(str::to_owned),
            avatar_url: None,
        }
    }

    /// `item` with a reaction by `by`.
    fn reacted(mut item: TimelineItem, by: Person) -> TimelineItem {
        if let TimelineItem::Event { reactions, .. } = &mut item {
            reactions.push(Reaction {
                key: "👍".to_owned(),
                count: 1,
                own: false,
                by: vec![by],
            });
        }
        item
    }

    fn shared(items: &[TimelineItem]) -> Vec<Arc<TimelineItem>> {
        items.iter().cloned().map(Arc::new).collect()
    }

    /// The changes made to `before`, checked to give `now`.
    fn applied(before: &[TimelineItem], changes: &[TimelineChange]) -> Vec<TimelineItem> {
        let mut list = before.to_vec();
        for change in changes {
            assert!(
                change.clone().apply_to(&mut list),
                "{change:?} does not fit"
            );
        }
        list
    }

    /// Changes from `before` to `now`, which must give `now`.
    fn checked(before: &[TimelineItem], now: &[TimelineItem]) -> Vec<TimelineChange> {
        let changes = changes(&shared(before), &shared(now));
        assert_eq!(applied(before, &changes), now, "{changes:?}");
        changes
    }

    /// The changes in short: `+at:n` for n put in at `at`, `-at:n` for n taken out from
    /// `at`, `=at` for one changed at `at`, `*n` for a reset to n items.
    fn short(changes: &[TimelineChange]) -> Vec<String> {
        changes
            .iter()
            .map(|change| match change {
                TimelineChange::Reset { items } => format!("*{}", items.len()),
                TimelineChange::Insert { at, items } => format!("+{at}:{}", items.len()),
                TimelineChange::Remove { at, count } => format!("-{at}:{count}"),
                TimelineChange::Set { at, .. } => format!("={at}"),
            })
            .collect()
    }

    const TEN: [&str; 10] = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"];

    #[test]
    fn nothing_changed_is_no_change() {
        let list = messages(&TEN);
        assert_eq!(checked(&list, &list), []);
        assert_eq!(checked(&[], &[]), []);
    }

    #[test]
    fn what_comes_in_goes_in_where_it_comes() {
        let before = messages(&TEN);
        // At the end: a message that came in.
        let mut now = before.clone();
        now.push(message("k", "k"));
        assert_eq!(short(&checked(&before, &now)), ["+10:1"]);
        // At the start: older ones loaded, in one go.
        let now: Vec<_> = messages(&["x", "y", "z"])
            .into_iter()
            .chain(before.clone())
            .collect();
        assert_eq!(short(&checked(&before, &now)), ["+0:3"]);
        // In between, at two places.
        let now = messages(&[
            "a", "b", "x", "c", "d", "e", "f", "y", "z", "g", "h", "i", "j",
        ]);
        assert_eq!(short(&checked(&before, &now)), ["+2:1", "+7:2"]);
    }

    #[test]
    fn what_goes_is_taken_out_in_runs() {
        let before = messages(&TEN);
        let now = messages(&["a", "b", "e", "f", "g", "i", "j"]);
        // c and d go from 2; h, then at 7, is at 5 once they are gone.
        assert_eq!(short(&checked(&before, &now)), ["-2:2", "-5:1"]);
        let now = messages(&["b", "c", "d", "e", "f", "g", "h", "i", "j"]);
        assert_eq!(short(&checked(&before, &now)), ["-0:1"]);
        let now = messages(&TEN[..9]);
        assert_eq!(short(&checked(&before, &now)), ["-9:1"]);
    }

    #[test]
    fn a_changed_item_is_set_where_it_is() {
        let before = messages(&TEN);
        let mut now = before.clone();
        now[3] = message("d", "d, edited");
        now[9] = reacted(now[9].clone(), person("@you:example.org", None));
        assert_eq!(short(&checked(&before, &now)), ["=3", "=9"]);
        // And among what comes in and goes, where it stands then.
        let mut now = messages(&["a", "x", "b", "c", "e", "f", "g", "h", "i", "j"]);
        now[4] = message("e", "e, edited");
        now[0] = message("a", "a, edited");
        assert_eq!(short(&checked(&before, &now)), ["=0", "-3:1", "+1:1", "=4"]);
    }

    #[test]
    fn a_moved_item_is_taken_out_and_put_in() {
        // The line above what is new, as the reader leaves further down (`mark_left_at`).
        let mut before = messages(&TEN);
        before.insert(3, new_line());
        let mut now = messages(&TEN);
        now.insert(8, new_line());
        assert_eq!(short(&checked(&before, &now)), ["-3:1", "+8:1"]);
        // Two of one's own messages that change places (`SentOrder::restore`): one moves.
        let before = messages(&TEN);
        let now = messages(&["a", "b", "c", "d", "e", "f", "g", "h", "j", "i"]);
        assert_eq!(short(&checked(&before, &now)), ["-8:1", "+9:1"]);
        // One that moves far, past many that stay.
        let now = messages(&["b", "c", "d", "e", "f", "g", "h", "i", "a", "j"]);
        assert_eq!(short(&checked(&before, &now)), ["-0:1", "+8:1"]);
    }

    /// A message being sent becomes the sent one: the SDK keeps the copy's item ID, so it
    /// changes in place. Where the sent one came in as an item of its own beside the copy
    /// (matrix-org/matrix-rust-sdk#7432), the copy is left out (`snapshot`): the one goes and
    /// the other comes.
    #[test]
    fn a_local_echo_gives_way_to_what_was_sent() {
        let mut before = messages(&TEN);
        let TimelineItem::Event {
            event_id,
            send_state,
            is_own,
            ..
        } = &mut before[9]
        else {
            unreachable!()
        };
        (*event_id, *send_state, *is_own) = (None, Some(SendState::Sending), true);
        let mut now = messages(&TEN);
        if let TimelineItem::Event {
            send_state, is_own, ..
        } = &mut now[9]
        {
            (*send_state, *is_own) = (Some(SendState::Sent), true);
        }
        assert_eq!(short(&checked(&before, &now)), ["=9"]);

        let mut replaced = messages(&TEN[..9]);
        replaced.push(message("remote-j", "j"));
        assert_eq!(short(&checked(&before, &replaced)), ["-9:1", "+9:1"]);
    }

    /// Someone learned (`Known`): every item where they reacted shows their name now, with
    /// no change from the SDK.
    #[test]
    fn a_person_learned_changes_their_reactions() {
        let (unknown, known) = (
            person("@new:example.org", None),
            person("@new:example.org", Some("New")),
        );
        let mut before = messages(&TEN);
        let mut now = messages(&TEN);
        for at in [2, 5, 6] {
            before[at] = reacted(before[at].clone(), unknown.clone());
            now[at] = reacted(now[at].clone(), known.clone());
        }
        assert_eq!(short(&checked(&before, &now)), ["=2", "=5", "=6"]);
        // And who read up to where, where that is told too.
        if let TimelineItem::Event { read_by, .. } = &mut now[7] {
            read_by.push(Reader {
                person: known,
                timestamp: None,
            });
        }
        assert_eq!(short(&checked(&before, &now)), ["=2", "=5", "=6", "=7"]);
    }

    /// Where more than half of the list changed, it goes whole: so it does on loading many
    /// older messages into a short room, and where everything has new IDs (a timeline built
    /// again).
    #[test]
    fn much_changed_goes_whole() {
        let before = messages(&TEN);
        // Five of ten: not more than half.
        let mut now = before.clone();
        for item in &mut now[..5] {
            *item = message(item.id(), "changed");
        }
        assert_eq!(checked(&before, &now).len(), 5);
        // Six of ten: more.
        now[5] = message("f", "changed");
        assert_eq!(short(&checked(&before, &now)), ["*10"]);
        // Ten older ones loaded above ten: half of twenty.
        let older: Vec<String> = (0..10).map(|n| format!("old{n}")).collect();
        let mut now: Vec<_> = older.iter().map(|id| message(id, id)).collect();
        now.extend(before.clone());
        assert_eq!(short(&checked(&before, &now)), ["+0:10"]);
        // Eleven: more.
        now.insert(0, message("older", "older"));
        assert_eq!(short(&checked(&before, &now)), ["*21"]);
        // All new.
        let renamed: Vec<_> = TEN
            .iter()
            .map(|id| message(&format!("{id}2"), id))
            .collect();
        assert_eq!(short(&checked(&before, &renamed)), ["*10"]);
        // Everything gone, and the first of all.
        assert_eq!(short(&checked(&before, &[])), ["*0"]);
        assert_eq!(short(&checked(&[], &before)), ["*10"]);
    }

    /// Lists made at random from a seed, with what moves, comes, goes and changes, and IDs
    /// twice now and then: the changes always give the new list.
    #[test]
    fn random_changes_always_give_the_new_list() {
        // xorshift64*: enough for this, without another dependency.
        let mut state: u64 = 0x2545_f491_4f6c_dd1d;
        let mut next = move |below: usize| {
            state ^= state >> 12;
            state ^= state << 25;
            state ^= state >> 27;
            usize::try_from(state.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33).unwrap() % below
        };
        let mut resets = 0;
        for round in 0..3000 {
            let length = next(if round % 10 == 0 { 200 } else { 40 });
            let mut before: Vec<TimelineItem> = (0..length)
                .map(|n| message(&format!("i{n}"), "said"))
                .collect();
            if next(20) == 0 && length > 1 {
                // The same ID twice.
                let (from, to) = (next(length), next(length));
                before[to] = before[from].clone();
            }
            let mut now = before.clone();
            let mut fresh = 0;
            for _ in 0..next(6) {
                match next(5) {
                    0 => {
                        fresh += 1;
                        let at = next(now.len() + 1);
                        now.insert(at, message(&format!("new{fresh}"), "new"));
                    }
                    1 if !now.is_empty() => {
                        now.remove(next(now.len()));
                    }
                    2 if !now.is_empty() => {
                        let at = next(now.len());
                        now[at] = message(now[at].id(), "changed");
                    }
                    3 if !now.is_empty() => {
                        let moved = now.remove(next(now.len()));
                        now.insert(next(now.len() + 1), moved);
                    }
                    _ if now.len() > 1 => {
                        let (from, to) = (next(now.len()), next(now.len()));
                        now[to] = now[from].clone();
                    }
                    _ => {}
                }
            }
            let changes = checked(&before, &now);
            if matches!(changes.as_slice(), [TimelineChange::Reset { .. }]) {
                resets += 1;
            }
        }
        // Most are changes, not the whole list.
        assert!(resets < 1000, "{resets} resets");
    }

    /// A timeline's first update goes whole, every one after it as what changed, and nothing
    /// where nothing changed; whole again when asked.
    #[test]
    fn a_delivery_sends_the_whole_first_and_then_what_changed() {
        let got = std::sync::Arc::new(Mutex::new(Vec::new()));
        let mut delivery = Delivery::new(Sink::changes(Box::new({
            let got = got.clone();
            move |changes| got.lock().unwrap().push(short(&changes))
        })));
        delivery.send(shared(&messages(&["a", "b"])));
        delivery.send(shared(&messages(&["a", "b", "c"])));
        delivery.send(shared(&messages(&["a", "b", "c"])));
        delivery.whole_next();
        delivery.send(shared(&messages(&["a", "b", "c"])));
        delivery.send(shared(&messages(&["a", "c"])));
        assert_eq!(
            *got.lock().unwrap(),
            [vec!["*2"], vec!["+2:1"], vec!["*3"], vec!["-1:1"]]
        );
    }

    /// What `changes` costs at the length of a long room read back (800 items), next to
    /// `snapshot`, which takes about 1.3 ms there (.lab/diffapi/plan.md). Run it built for
    /// release: `cargo test -p smaltino-core --release --lib timeline_change -- --ignored
    /// --nocapture`.
    #[test]
    #[ignore = "a measurement, for a release build"]
    fn what_changes_costs() {
        use std::time::Instant;
        let reader = |n: usize| Reader {
            person: person(&format!("@reader{n}:example.org"), Some("A reader")),
            timestamp: Some(1_764_700_000_000),
        };
        let item = |n: usize| {
            let mut item = message(
                &format!("{n}"),
                "Something someone said in a conversation, of an ordinary length.",
            );
            if n.is_multiple_of(3) {
                item = reacted(item, person("@someone:example.org", Some("Someone")));
            }
            if let TimelineItem::Event { read_by, .. } = &mut item
                && n.is_multiple_of(5)
            {
                read_by.push(reader(n));
            }
            Arc::new(item)
        };
        let median = |mut times: Vec<f64>| {
            times.sort_by(f64::total_cmp);
            times[times.len() / 2]
        };
        let time = |what: &str, before: &[Arc<TimelineItem>], now: &[Arc<TimelineItem>]| {
            let mut times = Vec::new();
            let mut sent = 0;
            for _ in 0..300 {
                let started = Instant::now();
                let changes = changes(before, now);
                times.push(started.elapsed().as_secs_f64() * 1000.0);
                sent = changes.len();
            }
            let median = median(times);
            println!("{what}: {median:.3} ms, {sent} changes");
            median
        };
        for length in [800, 1000] {
            let before: Vec<_> = (0..length).map(item).collect();
            // A live update: three items changed (a reaction, receipts moved), one came in.
            let mut now = before.clone();
            for at in [length - 1, length - 4, length - 30] {
                now[at] = Arc::new(reacted(
                    (*now[at]).clone(),
                    person("@new:example.org", None),
                ));
            }
            now.push(item(length));
            let live = time(&format!("{length} items, 3 set + 1 in"), &before, &now);
            assert!(live < 0.3, "{live} ms");
            let mut sets = before.clone();
            for at in [length - 1, length - 4, length - 30] {
                sets[at] = Arc::new(reacted(
                    (*sets[at]).clone(),
                    person("@new:example.org", None),
                ));
            }
            time(&format!("{length} items, 3 set"), &before, &sets);
            // The new line moves down.
            let mut lined = before.clone();
            lined.insert(length / 2, Arc::new(new_line()));
            let mut moved = before.clone();
            moved.insert(length - 10, Arc::new(new_line()));
            time(&format!("{length} items, the line moved"), &lined, &moved);
            // A page of older messages loaded at the top.
            let mut paged: Vec<_> = (0..100).map(|n| item(length + 1000 + n)).collect();
            paged.extend(before.clone());
            time(&format!("{length} items, 100 older"), &before, &paged);
            // For comparison: all the owned records a whole-list listener receives.
            let mut times = Vec::new();
            for _ in 0..300 {
                let started = Instant::now();
                let copy = super::owned(&before);
                times.push(started.elapsed().as_secs_f64() * 1000.0);
                drop(copy);
            }
            println!("{length} items, a copy of all: {:.3} ms", median(times));
        }
    }
}
