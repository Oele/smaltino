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
//! A name is let go of again (so that a list may have it anew, here or in another app) once no
//! room has it as a tag any more. That is for the server to say, not for this device, which
//! may not know all the account's rooms yet, or not what changed while it was away
//! ([`OwnLists::finish`]).
//!
//! What this device writes is taken up here at once, and not undone by what the sync still
//! brings from before it ([`Held`]). What it writes of the account's data it makes of what the
//! server has at that moment, so that a device that was away does not undo what another did.
//!
//! A room that was upgraded stands in its lists as the room that came in its place, once the
//! user is in that one ([`now_at`]): the tag may stay with the old room, whether or not the
//! server gives it to the new one too.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    future::Future,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use futures_util::{StreamExt, TryStreamExt, stream};
use matrix_sdk::{
    Client, Room, RoomState,
    ruma::{
        OwnedRoomId, OwnedUserId, RoomId,
        api::client::{
            membership::joined_rooms,
            tag::{create_tag, delete_tag, get_tags},
        },
        events::{
            GlobalAccountDataEvent, GlobalAccountDataEventType, RoomAccountDataEvent,
            macros::EventContent,
            tag::{TagEventContent, TagInfo, TagName, Tags},
        },
        serde::Raw,
        time::Instant,
    },
    sleep::sleep,
};
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast::error::RecvError, watch};

use crate::{
    App, Callback, Error, Result, Subscription, parental::Rules, rooms, stickers::hidden,
    unread_gaps::Filling,
};

/// The type of the account data.
const LISTS_EVENT_TYPE: &str = "net.oele.smaltino.lists";
/// What the specification has a user's own tags begin with.
const OWN: &str = "u.";
/// How long a name may be, in characters: a tag may have 255 bytes, and a character four.
const LONGEST_NAME: usize = 60;
/// How long what was written here holds against what the sync brings.
const SETTLES: Duration = Duration::from_secs(10);
/// How long a name that was given up is left to the device that gave it up, before this one
/// goes on with it; and at most, after it could not be finished again and again.
const GOES_ON_AFTER: Duration = Duration::from_secs(60);
const GOES_ON_AT_LAST: Duration = Duration::from_secs(3600);
/// How long changes are gathered before the lists are told anew.
const GATHERED: Duration = Duration::from_millis(100);
/// How many rooms' tags are asked for at a time.
const ASKED_AT_A_TIME: usize = 8;
/// How many upgrades of a room are followed: more than a room can well have had, for two that
/// each say to be the other's successor.
const UPGRADES: usize = 50;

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
    /// What the sync brought last since it was written here, where that was something else:
    /// from before it, or (where the sync passed over what was written) from after it.
    other: Option<T>,
}

impl<T: PartialEq> Held<T> {
    fn new(now: T) -> Self {
        Self {
            now,
            written: None,
            other: None,
        }
    }

    fn write(&mut self, now: T) {
        self.now = now;
        self.written = Some(Instant::now());
        self.other = None;
    }

    /// Whether it was written here so lately that neither the sync nor the server need have it
    /// everywhere yet (one server can be many, each a moment behind the other).
    fn just_written(&self) -> bool {
        self.written.is_some_and(|at| at.elapsed() < SETTLES)
    }

    /// Takes up what the sync brought, except where that may be from before what was written
    /// here.
    fn synced(&mut self, brought: T) {
        if self.just_written() && brought != self.now {
            self.other = Some(brought);
        } else {
            *self = Self::new(brought);
        }
    }

    /// Once what was written here has had its time, what the sync brought after all holds.
    fn settle(&mut self) {
        if !self.just_written() {
            self.written = None;
            if let Some(other) = self.other.take() {
                self.now = other;
            }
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
    /// them those there are only tags of (from another app), by name. `now_at` says which room
    /// one with a tag is now, if any.
    fn arranged(
        &self,
        now_at: impl Fn(&RoomId) -> Option<OwnedRoomId>,
    ) -> Vec<(String, BTreeSet<OwnedRoomId>)> {
        let kept = &self.lists.now;
        let mut rooms: BTreeMap<&str, BTreeSet<OwnedRoomId>> = BTreeMap::new();
        for (room, tags) in self.tags.iter().filter(|(_, tags)| !tags.now.is_empty()) {
            let Some(room) = now_at(room) else { continue };
            for name in tags.now.iter().filter_map(|tag| kept.now(tag)) {
                rooms.entry(name).or_default().insert(room.clone());
            }
        }
        let mut arranged: Vec<(String, BTreeSet<OwnedRoomId>)> = Vec::new();
        for name in &kept.lists {
            if !arranged.iter().any(|(there, _)| there == name) {
                let held = rooms.remove(name.as_str()).unwrap_or_default();
                arranged.push((name.clone(), held));
            }
        }
        arranged.extend(
            rooms
                .into_iter()
                .map(|(name, held)| (name.to_owned(), held)),
        );
        arranged
    }

    /// Whether a room is in any of them.
    fn holds(&self, room: &RoomId) -> bool {
        self.tags.get(room).is_some_and(|tags| !tags.now.is_empty())
    }

    /// The rooms with a tag that is one of these names.
    fn tagged(&self, names: &[String]) -> Vec<OwnedRoomId> {
        self.tags
            .iter()
            .filter(|(_, tags)| names.iter().any(|name| tags.now.contains(name)))
            .map(|(room, _)| room.clone())
            .collect()
    }
}

/// The conversation that a room is now: itself, or the one it was upgraded to where the user
/// is in that; none where they are in neither, or it is a space.
fn now_at(client: &Client, room_id: &RoomId) -> Option<Room> {
    let joined = |id: &RoomId| {
        client
            .get_room(id)
            .filter(|room| room.state() == RoomState::Joined)
    };
    let mut room = client.get_room(room_id)?;
    for _ in 0..UPGRADES {
        match room.successor_room().and_then(|next| joined(&next.room_id)) {
            Some(next) => room = next,
            None => break,
        }
    }
    (room.state() == RoomState::Joined && !room.is_space()).then_some(room)
}

/// Whether the user is in a room, as this device knows it.
fn is_in(client: &Client, room_id: &RoomId) -> bool {
    client
        .get_room(room_id)
        .is_some_and(|room| room.state() == RoomState::Joined)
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

fn own_id(client: &Client) -> Result<OwnedUserId> {
    client
        .user_id()
        .map(ToOwned::to_owned)
        .ok_or(Error::NotSignedIn)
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
    /// Held while names that were given up are finished with, for longer and never within
    /// `changing`, which that takes for each room.
    finishing: tokio::sync::Mutex<()>,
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

    /// The lists, each with the rooms in it that the user is in.
    fn arranged(&self, client: &Client) -> Vec<(String, BTreeSet<OwnedRoomId>)> {
        self.ask(|known| {
            known.arranged(|room| now_at(client, room).map(|room| room.room_id().to_owned()))
        })
    }

    fn names(&self, client: &Client) -> Vec<String> {
        self.arranged(client)
            .into_iter()
            .map(|(name, _)| name)
            .collect()
    }

    /// Whether what changed in a room can change the lists: it is in one, or came in the place
    /// of one that is.
    fn concerns(&self, client: &Client, room_id: &RoomId) -> bool {
        let mut at = room_id.to_owned();
        for _ in 0..UPGRADES {
            if self.ask(|known| known.holds(&at)) {
                return true;
            }
            match client
                .get_room(&at)
                .and_then(|room| room.predecessor_room())
            {
                Some(before) => at = before.room_id,
                None => return false,
            }
        }
        false
    }

    /// Reads from this device's store what is there of them, the first time.
    async fn read(&self, client: &Client) {
        self.reading
            .get_or_init(|| async {
                // (What the sync brings from here on is taken up, and not read over.)
                *self.known() = Some(Known::default());
                let kept = client
                    .account()
                    .account_data_raw(GlobalAccountDataEventType::from(LISTS_EVENT_TYPE))
                    .await;
                if let Ok(Some(kept)) = kept {
                    let kept = kept.deserialize_as_unchecked().unwrap_or_default();
                    self.change(|known| {
                        if known.lists.now == ListsEventContent::default() {
                            known.lists.synced(kept);
                        }
                    });
                }
                for room in client.rooms() {
                    let Ok(Some(tags)) = room.tags().await else {
                        continue;
                    };
                    self.change(|known| {
                        known
                            .tags
                            .entry(room.room_id().to_owned())
                            .or_insert_with(|| Held::new(own_tags(&tags)));
                    });
                }
            })
            .await;
    }

    /// The account data as the server has it now, or as it was written here a moment ago: what
    /// a change of it is made from.
    async fn fresh(&self, client: &Client) -> Result<ListsEventContent> {
        let here = self.ask(|known| {
            let lists = &known.lists;
            lists.just_written().then(|| lists.now.clone())
        });
        if let Some(here) = here {
            return Ok(here);
        }
        let lists: ListsEventContent = client
            .account()
            .fetch_account_data(GlobalAccountDataEventType::from(LISTS_EVENT_TYPE))
            .await?
            .and_then(|raw| raw.deserialize_as_unchecked().ok())
            .unwrap_or_default();
        self.change(|known| {
            if known.lists.now != lists {
                known.lists.write(lists.clone());
            }
        });
        Ok(lists)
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

    /// Asks the server which tags a room has.
    async fn ask_tags(&self, client: &Client, room_id: OwnedRoomId) -> Result<()> {
        let request = get_tags::v3::Request::new(own_id(client)?, room_id.clone());
        let tags = own_tags(&client.send(request).await?.tags);
        self.change(|known| {
            let held = known.tags.entry(room_id).or_default();
            if !held.just_written() && held.now != tags {
                held.write(tags);
            }
        });
        Ok(())
    }

    /// Gives a room the tag of this name or takes it away.
    async fn tag(&self, client: &Client, room_id: &RoomId, name: &str, on: bool) -> Result<()> {
        let there = self.ask(|known| {
            known
                .tags
                .get(room_id)
                .is_some_and(|tags| tags.now.contains(name))
        });
        if there == on {
            return Ok(());
        }
        let (user, room, tag) = (own_id(client)?, room_id.to_owned(), format!("{OWN}{name}"));
        if on {
            let request = create_tag::v3::Request::new(user, room, tag, TagInfo::new());
            client.send(request).await?;
        } else {
            client
                .send(delete_tag::v3::Request::new(user, room, tag))
                .await?;
        }
        self.change(|known| {
            let held = known.tags.entry(room_id.to_owned()).or_default();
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

    /// Gives a room whose tags still have a name that was given up the one it has now.
    async fn renew(&self, client: &Client, room_id: &RoomId) -> Result<()> {
        let old: Vec<(String, Option<String>)> = self.ask(|known| {
            let given_up = &known.lists.now.given_up;
            let tags = known.tags.get(room_id).into_iter();
            tags.flat_map(|tags| &tags.now)
                .filter_map(|tag| Some((tag.clone(), given_up.get(tag)?.clone())))
                .collect()
        });
        for (from, to) in old {
            if let Some(to) = to {
                self.tag(client, room_id, &to, true).await?;
            }
            self.tag(client, room_id, &from, false).await?;
        }
        Ok(())
    }

    /// Finishes with names that were given up: every room that still has one as its tag gets
    /// the one it has now, and then the name is let go of. With a `name`, that one, which was
    /// given up here just now: this device knows of its own rooms which have it, and asks the
    /// server of those it does not know. Without, all there are: this device may have been away
    /// since, so that the server is asked of every room.
    async fn finish(&self, client: &Client, name: Option<&str>) -> Result<()> {
        let _finishing = self.finishing.lock().await;
        let mut names: Vec<String> = {
            let _changing = self.changing.lock().await;
            self.fresh(client).await?.given_up.into_keys().collect()
        };
        names.retain(|there| name.is_none_or(|name| name == there));
        if names.is_empty() {
            return Ok(());
        }
        let joined = client.send(joined_rooms::v3::Request::new()).await?;
        let joined: BTreeSet<OwnedRoomId> = joined.joined_rooms.into_iter().collect();
        let unsure: Vec<OwnedRoomId> = joined
            .iter()
            .filter(|id| name.is_none() || !is_in(client, id))
            .cloned()
            .collect();
        stream::iter(unsure)
            .map(|id| self.ask_tags(client, id))
            .buffer_unordered(ASKED_AT_A_TIME)
            .try_collect::<()>()
            .await?;
        for room_id in self.ask(|known| known.tagged(&names)) {
            let _changing = self.changing.lock().await;
            match self.renew(client, &room_id).await {
                // (A room that was left keeps its tags for when the user is in it again; a
                // server need not let them be changed until then.)
                Err(e) if !joined.contains(&room_id) => {
                    tracing::info!("the tags of a room that was left stay as they are: {e}");
                }
                renewed => renewed?,
            }
        }
        let _changing = self.changing.lock().await;
        let mut lists = self.fresh(client).await?;
        // (Not those another device gave up meanwhile.)
        lists.given_up.retain(|there, _| !names.contains(there));
        self.write(client, lists).await
    }

    /// Whether a name was given up and is not finished with yet.
    fn unfinished(&self) -> bool {
        self.ask(|known| !known.lists.now.given_up.is_empty())
    }

    /// After a change: goes on, without anybody waiting for it, with the name that it gave up,
    /// if it did; and lets what was written settle.
    fn go_on(self: &Arc<Self>, client: &Client, given_up: Option<String>) {
        let (lists, client) = (self.clone(), client.clone());
        matrix_sdk::executor::spawn(async move {
            if let Some(name) = given_up
                && let Err(e) = lists.finish(&client, Some(&name)).await
            {
                // (Every device shows it as it is to be, and goes on with it by and by.)
                tracing::warn!("a list that changed is not finished yet: {e}");
            }
            // (Neither is kept for this by an account that is signed out meanwhile.)
            let after = Arc::downgrade(&lists);
            drop((lists, client));
            sleep(SETTLES).await;
            if let Some(lists) = after.upgrade() {
                lists.change(|known| {
                    known.lists.settle();
                    known.tags.values_mut().for_each(Held::settle);
                });
            }
        });
    }

    /// The lists as they are told: only with what parental control lets through.
    async fn told(&self, client: &Client, rules: &Rules, gaps: &Filling) -> Vec<OwnList> {
        let mut told = Vec::new();
        for (name, held) in self.arranged(client) {
            let mut list = OwnList {
                name,
                room_ids: Vec::new(),
                unread: 0,
                mentions: 0,
            };
            for room in held.iter().filter_map(|id| client.get_room(id)) {
                if !rules.allows(&room) || hidden(&room) {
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

    /// Begins a change after which there is a list of this name (as [`name_kept`] has it),
    /// which was `besides` so far where it is there already. No other may have the name. And
    /// if it was given up, that is finished with first, for rooms that still have it as their
    /// tag would be in the list; but not where it was given up for `besides`, whose rooms those
    /// are.
    async fn begin(
        &self,
        client: &Client,
        name: &str,
        besides: Option<&str>,
    ) -> Result<(tokio::sync::MutexGuard<'_, ()>, ListsEventContent)> {
        let mut changing = self.changing.lock().await;
        let mut lists = self.fresh(client).await?;
        let there = self.names(client);
        if there
            .iter()
            .any(|there| Some(there.as_str()) != besides && alike(there, name))
        {
            return Err(Error::ListNameTaken);
        }
        let given_up = lists.given_up.get(name);
        if given_up.is_some_and(|now| besides.is_none() || now.as_deref() != besides) {
            drop(changing);
            self.finish(client, None).await?;
            changing = self.changing.lock().await;
            lists = self.fresh(client).await?;
            lists.given_up.remove(name);
        }
        // (With those only another app's tags told of.)
        lists.lists = self.names(client);
        Ok((changing, lists))
    }

    async fn make(&self, client: &Client, name: &str) -> Result<String> {
        self.read(client).await;
        let name = name_kept(name)?;
        let (_changing, mut lists) = self.begin(client, &name, None).await?;
        lists.lists.push(name.clone());
        self.write(client, lists).await?;
        Ok(name)
    }

    async fn rename(&self, client: &Client, from: &str, to: &str) -> Result<String> {
        self.read(client).await;
        let to = name_kept(to)?;
        let (_changing, mut lists) = self.begin(client, &to, Some(from)).await?;
        let Some(at) = lists.lists.iter().position(|there| there == from) else {
            return Err(Error::NoSuchList);
        };
        if to != from {
            lists.lists[at].clone_from(&to);
            lists.give_up(from, Some(&to));
            self.write(client, lists).await?;
        }
        Ok(to)
    }

    async fn delete(&self, client: &Client, name: &str) -> Result<()> {
        self.read(client).await;
        let _changing = self.changing.lock().await;
        let mut lists = self.fresh(client).await?;
        lists.lists = self.names(client);
        let there = lists.lists.len();
        lists.lists.retain(|other| other != name);
        if lists.lists.len() == there {
            return Ok(());
        }
        lists.give_up(name, None);
        self.write(client, lists).await
    }

    async fn order(&self, client: &Client, names: &[String]) -> Result<()> {
        self.read(client).await;
        let _changing = self.changing.lock().await;
        let mut lists = self.fresh(client).await?;
        let mut left = self.names(client);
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

    /// Has the list hold `chosen` of the rooms that were `shown`, and leaves the others as they
    /// are. A room that was left meanwhile is passed over.
    async fn hold(
        &self,
        client: &Client,
        name: &str,
        shown: &[String],
        chosen: &[String],
    ) -> Result<()> {
        self.read(client).await;
        let _changing = self.changing.lock().await;
        if !self.names(client).iter().any(|there| there == name) {
            return Err(Error::NoSuchList);
        }
        // The rooms with tags, by the conversation they are now: an old room can be what puts
        // the one that came in its place in the list.
        let mut before: HashMap<OwnedRoomId, Vec<OwnedRoomId>> = HashMap::new();
        for tagged in self.ask(|known| known.tags.keys().cloned().collect::<Vec<_>>()) {
            if let Some(now) = now_at(client, &tagged) {
                let now = now.room_id().to_owned();
                before.entry(now).or_default().push(tagged);
            }
        }
        for shown in shown {
            let on = chosen.contains(shown);
            let room_id = RoomId::parse(shown.as_str())?;
            if !is_in(client, &room_id) {
                continue;
            }
            for tagged in before.remove(&room_id).unwrap_or_default() {
                // (A tag with a name that was given up puts its room in too.)
                self.renew(client, &tagged).await?;
                if !on {
                    self.tag(client, &tagged, name, false).await?;
                }
            }
            self.tag(client, &room_id, name, on).await?;
        }
        Ok(())
    }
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
            // When this device goes on with a name that was given up and not finished with, by
            // whichever device; and how long it waits for that.
            let mut goes_on: Option<Instant> = None;
            let mut after = GOES_ON_AFTER;
            loop {
                changed.mark_unchanged();
                let allowed = rules.borrow_and_update().clone();
                let now = lists.told(&client, &allowed, &gaps).await;
                if last.as_ref() != Some(&now) {
                    last = Some(now.clone());
                    on_change(now);
                }
                if lists.unfinished() {
                    goes_on.get_or_insert_with(|| Instant::now() + after);
                } else {
                    goes_on = None;
                    after = GOES_ON_AFTER;
                }
                loop {
                    let wait = goes_on.map(|at| at.saturating_duration_since(Instant::now()));
                    tokio::select! {
                        // (Both senders last as long as the app.)
                        _ = changed.changed() => break,
                        done = rules.changed() => {
                            if done.is_err() {
                                return;
                            }
                            break;
                        }
                        note = noted.recv() => match note {
                            Ok(note) if lists.concerns(&client, &note.room_id) => break,
                            Ok(_) => {}
                            Err(RecvError::Lagged(_)) => break,
                            Err(RecvError::Closed) => return,
                        },
                        () = sleep(wait.unwrap_or_default()), if wait.is_some() => {
                            after = (after * 2).min(GOES_ON_AT_LAST);
                            goes_on = Some(Instant::now() + after);
                            let (lists, client) = (lists.clone(), client.clone());
                            matrix_sdk::executor::spawn(async move {
                                if let Err(e) = lists.finish(&client, None).await {
                                    tracing::warn!("a list that changed is not finished yet: {e}");
                                }
                            });
                        }
                    }
                }
                sleep(GATHERED).await;
            }
        })
    }

    /// Makes a list with nothing in it yet, after the others; its name comes back as it is
    /// kept.
    pub async fn make_own_list(&self, name: &str) -> Result<String> {
        self.parental.check()?;
        let (lists, client, name) = (self.own_lists.clone(), self.client.clone(), name.to_owned());
        seen_through(async move {
            let made = lists.make(&client, &name).await;
            lists.go_on(&client, None);
            made
        })
        .await
    }

    /// Gives a list another name; it comes back as it is kept. Every device shows it so from
    /// then on; the tags of its rooms are changed after that.
    pub async fn rename_own_list(&self, name: &str, to: &str) -> Result<String> {
        self.parental.check()?;
        let (lists, client) = (self.own_lists.clone(), self.client.clone());
        let (name, to) = (name.to_owned(), to.to_owned());
        seen_through(async move {
            let renamed = lists.rename(&client, &name, &to).await;
            let given_up = renamed.as_ref().is_ok_and(|now| *now != name);
            lists.go_on(&client, given_up.then_some(name));
            renamed
        })
        .await
    }

    /// Deletes a list; its conversations stay as they are.
    pub async fn delete_own_list(&self, name: &str) -> Result<()> {
        self.parental.check()?;
        let (lists, client, name) = (self.own_lists.clone(), self.client.clone(), name.to_owned());
        seen_through(async move {
            let deleted = lists.delete(&client, &name).await;
            lists.go_on(&client, deleted.is_ok().then_some(name));
            deleted
        })
        .await
    }

    /// Puts the lists in this order.
    pub async fn order_own_lists(&self, names: Vec<String>) -> Result<()> {
        self.parental.check()?;
        let (lists, client) = (self.own_lists.clone(), self.client.clone());
        seen_through(async move {
            let ordered = lists.order(&client, &names).await;
            lists.go_on(&client, None);
            ordered
        })
        .await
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
        seen_through(async move {
            let held = lists.hold(&client, &name, &shown, &chosen).await;
            lists.go_on(&client, None);
            held
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(lists: &[&str], tags: &[(&str, &[&str])]) -> Known {
        Known {
            lists: Held::new(ListsEventContent {
                lists: lists.iter().map(ToString::to_string).collect(),
                given_up: BTreeMap::new(),
            }),
            tags: tags
                .iter()
                .map(|(room, names)| {
                    let names = names.iter().map(ToString::to_string).collect();
                    (RoomId::parse(room).unwrap(), Held::new(names))
                })
                .collect(),
        }
    }

    /// The lists as "name: its rooms", where `!old:x` was upgraded to `!a:x` and `!left:x`
    /// was left.
    fn shown(known: &Known) -> Vec<String> {
        known
            .arranged(|room| match room.as_str() {
                "!left:x" => None,
                "!old:x" => Some(RoomId::parse("!a:x").unwrap()),
                _ => Some(room.to_owned()),
            })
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
    fn a_room_that_was_upgraded_or_left_counts_as_what_it_is_now() {
        let known = known(
            &["Work"],
            &[
                ("!a:x", &["Work"]),
                ("!old:x", &["Family", "Work"]),
                ("!left:x", &["Choir", "Work"]),
            ],
        );
        assert_eq!(shown(&known), ["Work: !a:x", "Family: !a:x"]);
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
        // The sync passed over what was written: what came instead holds in the end.
        held.write(5);
        held.synced(6);
        held.settle();
        assert_eq!(held.now, 5, "it has its time first");
        held.written = Some(Instant::now().checked_sub(SETTLES).unwrap());
        held.settle();
        assert_eq!(held.now, 6);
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
        assert!(OWN.len() + "🏺".repeat(LONGEST_NAME).len() <= 255);
    }
}
