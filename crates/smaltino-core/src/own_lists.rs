//! The lists users make of their own conversations ("Work", "Family"): for nobody else to see,
//! and on every device of the account.
//!
//! Which rooms a list holds is kept as the specification has it, with a tag of each of those
//! rooms (`u.NAME`, "Room tagging" in the client-server API), so that other apps can show the
//! same. What a tag cannot hold is in the account's data (`net.oele.smaltino.lists`): which
//! lists there are and in what order, since one may hold nothing yet; and which names were
//! given up. A list renamed or deleted takes requests for each of its rooms, and an app can end
//! halfway through them. So the name given up is written down first: from then on every device
//! shows the list as it is to be, whatever the tags still say, and any device can go on with
//! them.
//!
//! What this device writes is taken up here at once, and not undone by what the sync still
//! brings from before it ([`Held`]).

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    future::Future,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use matrix_sdk::{
    Client, Room, RoomState,
    ruma::{
        OwnedRoomId, RoomId,
        events::{
            GlobalAccountDataEvent, GlobalAccountDataEventType, RoomAccountDataEvent,
            macros::EventContent,
            tag::{TagEventContent, TagInfo, TagName, Tags, UserTagName},
        },
        serde::Raw,
        time::Instant,
    },
    sleep::sleep,
};
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast::error::RecvError, watch};

use crate::{
    App, Callback, Error, Result, Subscription, parental::Rules, rooms, unread_gaps::Filling,
};

/// The type of the account data.
const LISTS_EVENT_TYPE: &str = "net.oele.smaltino.lists";
/// What the specification has a user's own tags begin with.
const OWN: &str = "u.";
/// How long a name may be, in characters: a tag may have 255 bytes, and a character four.
const LONGEST_NAME: usize = 60;
/// How long what was written here holds against what the sync brings.
const SETTLES: Duration = Duration::from_secs(10);
/// How long after the lists are first shown a change that was broken off is gone on with: by then
/// this device knows the account's rooms.
const GOES_ON_AFTER: Duration = Duration::from_secs(60);
/// How long changes are gathered before the lists are told anew.
const GATHERED: Duration = Duration::from_millis(100);

/// A list the user made of their own conversations.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OwnList {
    /// As the user named it; no two are the same.
    pub name: String,
    /// The conversations in it that this device knows and the user is in, for
    /// [`crate::RoomListHandle::set_filter`].
    pub room_ids: Vec<String>,
    /// In how many of them there is something unread.
    pub unread: u32,
    /// In how many of them the user is mentioned in what is unread.
    pub mentions: u32,
}

/// The account data as it is kept; what it does not say is not there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize, EventContent)]
#[ruma_event(type = "net.oele.smaltino.lists", kind = GlobalAccountData)]
struct ListsEventContent {
    /// Their names, in their order.
    #[serde(default)]
    lists: Vec<String>,
    /// The names given up, each with the name it has now, or none where the list was deleted.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    given_up: BTreeMap<String, Option<String>>,
}

impl ListsEventContent {
    /// The list a tag of this name puts its room in now, if any.
    fn now<'a>(&'a self, name: &'a str) -> Option<&'a str> {
        match self.given_up.get(name) {
            Some(now) => now.as_deref(),
            None => Some(name),
        }
    }

    /// The name `from` is given up, for `to` or for none; also for those that were given up
    /// for `from` before.
    fn give_up(&mut self, from: &str, to: Option<&str>) {
        for now in self.given_up.values_mut() {
            if now.as_deref() == Some(from) {
                *now = to.map(str::to_owned);
            }
        }
        self.given_up.insert(from.to_owned(), to.map(str::to_owned));
        if let Some(to) = to {
            self.given_up.remove(to);
        }
    }
}

/// Something this device and the server both have: what holds here, and when it was written
/// here, until the sync has brought it back.
#[derive(Clone, Debug, Default)]
struct Held<T> {
    now: T,
    written: Option<Instant>,
}

impl<T: PartialEq> Held<T> {
    fn write(&mut self, now: T) {
        self.now = now;
        self.written = Some(Instant::now());
    }

    /// Takes up what the sync brought, except where that is from before what was written here.
    fn synced(&mut self, brought: T) {
        if brought == self.now {
            self.written = None;
        } else if self.written.is_none_or(|at| at.elapsed() >= SETTLES) {
            self.now = brought;
            self.written = None;
        }
    }
}

/// What is known of the lists: what the account data says, and the user's own tags of each room.
#[derive(Debug, Default)]
struct Known {
    lists: Held<ListsEventContent>,
    tags: HashMap<OwnedRoomId, Held<BTreeSet<String>>>,
}

impl Known {
    /// The lists in their order, each with its rooms: those the account data names, and after
    /// them those there are only tags of (from another app), by name.
    fn arranged(&self) -> Vec<(String, Vec<OwnedRoomId>)> {
        let kept = &self.lists.now;
        let mut rooms: BTreeMap<&str, BTreeSet<&OwnedRoomId>> = BTreeMap::new();
        for (room, tags) in &self.tags {
            for name in tags.now.iter().filter_map(|tag| kept.now(tag)) {
                rooms.entry(name).or_default().insert(room);
            }
        }
        let mut arranged: Vec<(String, Vec<OwnedRoomId>)> = Vec::new();
        for name in &kept.lists {
            if !arranged.iter().any(|(there, _)| there == name) {
                let held = rooms.remove(name.as_str()).unwrap_or_default();
                arranged.push((name.clone(), held.into_iter().cloned().collect()));
            }
        }
        for (name, held) in rooms {
            arranged.push((name.to_owned(), held.into_iter().cloned().collect()));
        }
        arranged
    }

    /// Whether a room is in any of them.
    fn holds(&self, room: &RoomId) -> bool {
        self.tags.get(room).is_some_and(|tags| !tags.now.is_empty())
    }

    fn names(&self) -> Vec<String> {
        self.arranged().into_iter().map(|(name, _)| name).collect()
    }
}

/// The names of a user's own tags, without what they begin with.
fn own_tags(tags: &Tags) -> BTreeSet<String> {
    tags.keys()
        .filter_map(|tag| match tag {
            TagName::User(name) => name.as_ref().strip_prefix(OWN),
            _ => None,
        })
        .filter(|name| !name.trim().is_empty())
        .map(str::to_owned)
        .collect()
}

fn tag_of(name: &str) -> Result<TagName> {
    format!("{OWN}{name}")
        .parse::<UserTagName>()
        .map(TagName::User)
        .map_err(|_| Error::ListName)
}

/// The name as it is kept: on one line, without space around it; refused where nothing is left
/// of it or it is too long.
fn name_kept(name: &str) -> Result<String> {
    let name = crate::bidi::cleaned(name.split_whitespace().collect::<Vec<_>>().join(" "));
    if name.is_empty() || name.chars().count() > LONGEST_NAME || name.chars().any(char::is_control)
    {
        return Err(Error::ListName);
    }
    Ok(name)
}

/// Whether two names are the same to who reads them.
fn alike(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

/// The user's own lists, as this device knows them.
#[derive(Debug, Default)]
pub(crate) struct OwnLists {
    /// Nothing before they were asked for.
    known: Mutex<Option<Known>>,
    reading: tokio::sync::OnceCell<()>,
    changed: watch::Sender<()>,
    /// Held while they are changed: each change goes by what the one before it left.
    changing: tokio::sync::Mutex<()>,
}

impl OwnLists {
    /// Has what the sync brings of them taken up, for as long as the client lasts.
    pub(crate) fn follow(self: &Arc<Self>, client: &Client) {
        client.add_event_handler({
            let lists = Arc::downgrade(self);
            move |event: GlobalAccountDataEvent<ListsEventContent>| {
                if let Some(lists) = lists.upgrade() {
                    lists.change(|known| known.lists.synced(event.content));
                }
                async {}
            }
        });
        client.add_event_handler({
            let lists = Arc::downgrade(self);
            move |event: RoomAccountDataEvent<TagEventContent>, room: Room| {
                if let Some(lists) = lists.upgrade() {
                    lists.change(|known| {
                        known
                            .tags
                            .entry(room.room_id().to_owned())
                            .or_default()
                            .synced(own_tags(&event.content.tags));
                    });
                }
                async {}
            }
        });
    }

    fn known(&self) -> MutexGuard<'_, Option<Known>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, change: impl FnOnce(&mut Known)) {
        if let Some(known) = self.known().as_mut() {
            change(known);
        }
        self.changed.send_replace(());
    }

    /// What `ask` makes of what is known, once that was read.
    fn ask<T>(&self, ask: impl FnOnce(&Known) -> T) -> T {
        match self.known().as_ref() {
            Some(known) => ask(known),
            None => ask(&Known::default()),
        }
    }

    /// Reads from this device's store what is there of them, the first time.
    async fn read(&self, client: &Client) {
        self.reading
            .get_or_init(|| async {
                // (What the sync brings from here on is taken up, and not read over.)
                *self.known() = Some(Known::default());
                let kept = kept(client).await;
                self.change(|known| {
                    if known.lists.now == ListsEventContent::default() {
                        known.lists.synced(kept);
                    }
                });
                for room in client.rooms() {
                    let tags = match room.tags().await {
                        Ok(Some(tags)) => own_tags(&tags),
                        _ => continue,
                    };
                    self.change(|known| {
                        known.tags.entry(room.room_id().to_owned()).or_insert(Held {
                            now: tags,
                            written: None,
                        });
                    });
                }
            })
            .await;
    }

    /// Writes the account data.
    async fn write(&self, client: &Client, lists: ListsEventContent) -> Result<()> {
        client
            .account()
            .set_account_data_raw(
                GlobalAccountDataEventType::from(LISTS_EVENT_TYPE),
                Raw::new(&lists)?.cast_unchecked(),
            )
            .await?;
        self.change(|known| known.lists.write(lists));
        Ok(())
    }

    /// Puts a room in the list of this name or takes it out, by its tag.
    async fn tag(&self, room: &Room, name: &str, on: bool) -> Result<()> {
        let there = self.ask(|known| {
            known
                .tags
                .get(room.room_id())
                .is_some_and(|tags| tags.now.contains(name))
        });
        if there == on {
            return Ok(());
        }
        if on {
            room.set_tag(tag_of(name)?, TagInfo::new()).await?;
        } else {
            room.remove_tag(tag_of(name)?).await?;
        }
        self.change(|known| {
            let held = known.tags.entry(room.room_id().to_owned()).or_default();
            let mut tags = held.now.clone();
            if on {
                tags.insert(name.to_owned());
            } else {
                tags.remove(name);
            }
            held.write(tags);
        });
        Ok(())
    }

    /// Gives the rooms whose tags still have a name that was given up the one it has now.
    async fn finish(&self, client: &Client) -> Result<()> {
        let left: Vec<(OwnedRoomId, String, Option<String>)> = self.ask(|known| {
            let given_up = &known.lists.now.given_up;
            known
                .tags
                .iter()
                .flat_map(|(room, tags)| tags.now.iter().map(move |tag| (room, tag)))
                .filter_map(|(room, tag)| {
                    Some((room.clone(), tag.clone(), given_up.get(tag)?.clone()))
                })
                .collect()
        });
        for (room, from, to) in left {
            let Some(room) = client
                .get_room(&room)
                .filter(|room| room.state() == RoomState::Joined)
            else {
                continue;
            };
            if let Some(to) = to {
                self.tag(&room, &to, true).await?;
            }
            self.tag(&room, &from, false).await?;
        }
        Ok(())
    }
}

/// What the account's data says now, as this device has it.
async fn kept(client: &Client) -> ListsEventContent {
    match client
        .account()
        .account_data_raw(GlobalAccountDataEventType::from(LISTS_EVENT_TYPE))
        .await
    {
        Ok(Some(raw)) => raw.deserialize_as_unchecked().unwrap_or_default(),
        _ => ListsEventContent::default(),
    }
}

impl OwnLists {
    /// The lists as they are told: only with what parental control lets through.
    async fn told(&self, client: &Client, rules: &Rules, gaps: &Filling) -> Vec<OwnList> {
        let mut told = Vec::new();
        for (name, held) in self.ask(Known::arranged) {
            let mut list = OwnList {
                name,
                room_ids: Vec::new(),
                unread: 0,
                mentions: 0,
            };
            for room in held.iter().filter_map(|id| client.get_room(id)) {
                if room.state() != RoomState::Joined
                    || room.is_space()
                    || rooms::has_joined_successor(&room)
                    || !rules.allows(&room)
                {
                    continue;
                }
                let count = rooms::unread(&room, gaps).await;
                let new = count.messages > 0 || count.notifications > 0 || count.mentions > 0;
                list.unread += u32::from(new || room.is_marked_unread());
                list.mentions += u32::from(count.mentions > 0);
                list.room_ids.push(room.room_id().to_string());
            }
            // (Its name alone would say something of what is not to be seen.)
            if !rules.locked || !list.room_ids.is_empty() {
                told.push(list);
            }
        }
        told
    }

    /// The name, as it is kept, for a list that is made or renamed (`besides` is its own name
    /// so far): one that no other has.
    fn name_free(&self, name: &str, besides: Option<&str>) -> Result<String> {
        let name = name_kept(name)?;
        let taken = self
            .ask(Known::names)
            .iter()
            .any(|there| Some(there.as_str()) != besides && alike(there, &name));
        if taken {
            return Err(Error::ListNameTaken);
        }
        Ok(name)
    }

    /// Finishes with the names that were given up; from then on they can be used anew.
    async fn finish_all(&self, client: &Client) -> Result<()> {
        if self.ask(|known| known.lists.now.given_up.is_empty()) {
            return Ok(());
        }
        self.finish(client).await?;
        let mut lists = self.ask(|known| known.lists.now.clone());
        lists.given_up.clear();
        self.write(client, lists).await
    }

    async fn make(&self, client: &Client, name: &str, room_ids: &[String]) -> Result<String> {
        self.read(client).await;
        let _changing = self.changing.lock().await;
        let name = self.name_free(name, None)?;
        // (Rooms still tagged with this name, from a list that had it before, would be in it.)
        self.finish_all(client).await?;
        let mut lists = self.ask(|known| known.lists.now.clone());
        lists.lists = self.ask(Known::names);
        lists.lists.push(name.clone());
        self.write(client, lists).await?;
        for room in room_ids {
            self.tag(&room_of(client, room)?, &name, true).await?;
        }
        Ok(name)
    }

    async fn rename(&self, client: &Client, from: &str, to: &str) -> Result<String> {
        self.read(client).await;
        let _changing = self.changing.lock().await;
        let to = self.name_free(to, Some(from))?;
        if to == from {
            return Ok(to);
        }
        if self.ask(|known| known.lists.now.given_up.contains_key(&to)) {
            self.finish_all(client).await?;
        }
        let mut lists = self.ask(|known| known.lists.now.clone());
        lists.lists = self.ask(Known::names);
        let Some(at) = lists.lists.iter().position(|there| there == from) else {
            return Err(Error::NoSuchList);
        };
        lists.lists[at].clone_from(&to);
        lists.give_up(from, Some(&to));
        self.write(client, lists).await?;
        // Every device shows it as renamed from here on. What is left of it goes on by itself
        // where it fails now.
        if let Err(e) = self.finish_all(client).await {
            tracing::warn!("a renamed list is not finished yet: {e}");
        }
        Ok(to)
    }

    async fn delete(&self, client: &Client, name: &str) -> Result<()> {
        self.read(client).await;
        let _changing = self.changing.lock().await;
        let mut lists = self.ask(|known| known.lists.now.clone());
        lists.lists = self.ask(Known::names);
        let there = lists.lists.len();
        lists.lists.retain(|other| other != name);
        if lists.lists.len() == there {
            return Ok(());
        }
        lists.give_up(name, None);
        self.write(client, lists).await?;
        if let Err(e) = self.finish_all(client).await {
            tracing::warn!("a deleted list is not finished yet: {e}");
        }
        Ok(())
    }

    async fn order(&self, client: &Client, names: &[String]) -> Result<()> {
        self.read(client).await;
        let _changing = self.changing.lock().await;
        let mut lists = self.ask(|known| known.lists.now.clone());
        let mut left = self.ask(Known::names);
        let mut ordered = Vec::with_capacity(left.len());
        for name in names {
            if let Some(at) = left.iter().position(|there| there == name) {
                ordered.push(left.remove(at));
            }
        }
        // (Those made on another device meanwhile come last.)
        ordered.append(&mut left);
        if lists.lists == ordered {
            return Ok(());
        }
        lists.lists = ordered;
        self.write(client, lists).await
    }

    /// Has the list hold these rooms of those that `shown` gives, and leaves the others as they
    /// are.
    async fn hold(
        &self,
        client: &Client,
        name: &str,
        shown: &[String],
        chosen: &[String],
    ) -> Result<()> {
        self.read(client).await;
        let _changing = self.changing.lock().await;
        if !self.ask(Known::names).iter().any(|there| there == name) {
            return Err(Error::NoSuchList);
        }
        // (A tag with a name given up still puts its room in: it gets its own first.)
        self.finish_all(client).await?;
        for room_id in shown {
            let room = room_of(client, room_id)?;
            self.tag(&room, name, chosen.contains(room_id)).await?;
        }
        Ok(())
    }
}

fn room_of(client: &Client, room_id: &str) -> Result<Room> {
    client
        .get_room(<&RoomId>::try_from(room_id)?)
        .filter(|room| room.state() == RoomState::Joined)
        .ok_or_else(|| Error::UnknownRoom(room_id.to_owned()))
}

/// Has a change go on when the one who asked for it no longer waits: a screen that is closed
/// leaves no list half changed.
async fn seen_through<T: Send + 'static>(
    change: impl Future<Output = Result<T>> + matrix_sdk::SendOutsideWasm + 'static,
) -> Result<T> {
    matrix_sdk::executor::spawn(change)
        .await
        .map_err(|e| matrix_sdk::Error::UnknownError(e.to_string().into()))?
}

impl App {
    /// The user's own lists, as this device knows them.
    pub async fn own_lists(&self) -> Vec<OwnList> {
        self.own_lists.read(&self.client).await;
        let rules = self.parental.rules().borrow().clone();
        self.own_lists.told(&self.client, &rules, &self.gaps).await
    }

    /// Calls `on_change` with the user's own lists, now and whenever they change (from any
    /// device), or what is unread in them does.
    pub async fn subscribe_own_lists(&self, on_change: Callback<Vec<OwnList>>) -> Subscription {
        let (lists, client, gaps) = (
            self.own_lists.clone(),
            self.client.clone(),
            self.gaps.clone(),
        );
        // Watched before they are read, so that no change falls in between.
        let mut changed = lists.changed.subscribe();
        let mut rules = self.parental.rules();
        let mut noted = client.room_info_notable_update_receiver();
        lists.read(&client).await;
        Subscription::spawn(async move {
            let mut last: Option<Vec<OwnList>> = None;
            let mut going_on = std::pin::pin!(async {
                sleep(GOES_ON_AFTER).await;
                let _changing = lists.changing.lock().await;
                if let Err(e) = lists.finish_all(&client).await {
                    tracing::warn!("a changed list is not finished yet: {e}");
                }
            });
            let mut gone_on = false;
            loop {
                changed.mark_unchanged();
                let allowed = rules.borrow_and_update().clone();
                let now = lists.told(&client, &allowed, &gaps).await;
                if last.as_ref() != Some(&now) {
                    last = Some(now.clone());
                    on_change(now);
                }
                loop {
                    tokio::select! {
                        () = &mut going_on, if !gone_on => gone_on = true,
                        // (Both senders last as long as the app.)
                        _ = changed.changed() => break,
                        done = rules.changed() => {
                            if done.is_err() {
                                return;
                            }
                            break;
                        }
                        note = noted.recv() => match note {
                            Ok(note) if lists.ask(|known| known.holds(&note.room_id)) => break,
                            Ok(_) => {}
                            Err(RecvError::Lagged(_)) => break,
                            Err(RecvError::Closed) => return,
                        },
                    }
                }
                sleep(GATHERED).await;
            }
        })
    }

    /// Makes a list with these conversations in it, after the others; its name comes back as
    /// it is kept.
    pub async fn make_own_list(&self, name: &str, room_ids: Vec<String>) -> Result<String> {
        self.parental.check()?;
        let (lists, client, name) = (self.own_lists.clone(), self.client.clone(), name.to_owned());
        seen_through(async move { lists.make(&client, &name, &room_ids).await }).await
    }

    /// Gives a list another name; it comes back as it is kept.
    pub async fn rename_own_list(&self, name: &str, to: &str) -> Result<String> {
        self.parental.check()?;
        let (lists, client) = (self.own_lists.clone(), self.client.clone());
        let (name, to) = (name.to_owned(), to.to_owned());
        seen_through(async move { lists.rename(&client, &name, &to).await }).await
    }

    /// Deletes a list; its conversations stay as they are.
    pub async fn delete_own_list(&self, name: &str) -> Result<()> {
        self.parental.check()?;
        let (lists, client, name) = (self.own_lists.clone(), self.client.clone(), name.to_owned());
        seen_through(async move { lists.delete(&client, &name).await }).await
    }

    /// Puts the lists in this order.
    pub async fn order_own_lists(&self, names: Vec<String>) -> Result<()> {
        self.parental.check()?;
        let (lists, client) = (self.own_lists.clone(), self.client.clone());
        seen_through(async move { lists.order(&client, &names).await }).await
    }

    /// Has a list hold `chosen` of the conversations that were `shown` to choose from; the
    /// others are left as they are.
    pub async fn choose_in_own_list(
        &self,
        name: &str,
        shown: Vec<String>,
        chosen: Vec<String>,
    ) -> Result<()> {
        self.parental.check()?;
        let (lists, client, name) = (self.own_lists.clone(), self.client.clone(), name.to_owned());
        seen_through(async move { lists.hold(&client, &name, &shown, &chosen).await }).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(lists: &[&str], tags: &[(&str, &[&str])]) -> Known {
        Known {
            lists: Held {
                now: ListsEventContent {
                    lists: lists.iter().map(ToString::to_string).collect(),
                    given_up: BTreeMap::new(),
                },
                written: None,
            },
            tags: tags
                .iter()
                .map(|(room, names)| {
                    let held = Held {
                        now: names.iter().map(ToString::to_string).collect(),
                        written: None,
                    };
                    (RoomId::parse(room).unwrap(), held)
                })
                .collect(),
        }
    }

    fn shown(known: &Known) -> Vec<String> {
        known
            .arranged()
            .into_iter()
            .map(|(name, rooms)| {
                let rooms: Vec<_> = rooms.iter().map(ToString::to_string).collect();
                format!("{name}: {}", rooms.join(" "))
            })
            .collect()
    }

    #[test]
    fn the_lists_come_in_their_order_and_what_another_app_tagged_after_them() {
        let known = known(
            &["Work", "Later"],
            &[
                ("!a:x", &["Family", "Work"]),
                ("!b:x", &["Work"]),
                ("!c:x", &["Choir"]),
            ],
        );
        assert_eq!(
            shown(&known),
            ["Work: !a:x !b:x", "Later: ", "Choir: !c:x", "Family: !a:x"]
        );
    }

    #[test]
    fn a_name_given_up_is_the_new_one_whatever_the_tags_still_say() {
        let mut known = known(
            &["Job", "Later"],
            &[("!a:x", &["Work"]), ("!b:x", &["Job"]), ("!c:x", &["Old"])],
        );
        let kept = &mut known.lists.now;
        kept.give_up("Work", Some("Job"));
        kept.give_up("Old", None);
        assert_eq!(shown(&known), ["Job: !a:x !b:x", "Later: "]);
        // Renamed once more before the rooms had it: both names before are the newest one.
        known.lists.now.lists[0] = "Kiln".to_owned();
        known.lists.now.give_up("Job", Some("Kiln"));
        assert_eq!(shown(&known), ["Kiln: !a:x !b:x", "Later: "]);
        // And back to the first.
        known.lists.now.lists[0] = "Work".to_owned();
        known.lists.now.give_up("Kiln", Some("Work"));
        assert_eq!(shown(&known), ["Work: !a:x !b:x", "Later: "]);
        // Deleted: what was given up for it goes with it.
        known.lists.now.lists.remove(0);
        known.lists.now.give_up("Work", None);
        assert_eq!(shown(&known), ["Later: "]);
    }

    #[test]
    fn what_was_written_here_holds_until_the_sync_has_it() {
        let mut held = Held::<u8>::default();
        held.synced(1);
        assert_eq!(held.now, 1);
        held.write(3);
        held.synced(2);
        assert_eq!(held.now, 3, "from before it was written");
        held.synced(3);
        held.synced(4);
        assert_eq!(held.now, 4, "from after it");
    }

    #[test]
    fn a_name_is_one_line_of_at_most_sixty_characters() {
        assert_eq!(name_kept("  Pots\n and  pans ").unwrap(), "Pots and pans");
        assert_eq!(name_kept("👩‍🍳 Klei").unwrap(), "👩‍🍳 Klei");
        assert!(name_kept(" \t ").is_err());
        assert!(name_kept(&"é".repeat(60)).is_ok());
        assert!(name_kept(&"é".repeat(61)).is_err());
        assert!(alike("KLEI", "klei") && !alike("Klei", "Kleien"));
        // Sixty of the longest characters still make a tag that a server takes.
        assert!(tag_of(&"🏺".repeat(60)).unwrap().to_string().len() <= 255);
    }
}
