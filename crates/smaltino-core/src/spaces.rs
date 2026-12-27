//! Spaces: groups of rooms. What a space holds, as the homeserver tells it; putting a room
//! in one and taking it out; and leaving one, with those of its rooms the user chooses.
//!
//! A space can hold spaces, and those can hold each other in a circle: whatever is gone
//! through here goes through each room once. What a space holds is told by the user's own
//! server, which may have to ask others about it, so that it can take long or fail; what
//! the user is in themselves this device knows by itself, and leaving never waits for more
//! than that ([`LEAVING_ASKED_WITHIN`]).
//!
//! The rooms of a space can be on any server, with names and topics chosen there: they are
//! text, cut to a length ([`shown`]).

use std::{
    collections::{HashMap, HashSet, VecDeque},
    time::Duration,
};

use futures_util::future::join_all;
use matrix_sdk::{
    Room, RoomState,
    deserialized_responses::SyncOrStrippedState,
    room::RoomMemberRole,
    ruma::{
        OwnedRoomId, OwnedServerName, OwnedUserId, RoomId, UInt,
        api::{
            client::{
                membership::{joined_rooms, leave_room},
                space::get_hierarchy::v1 as hierarchy,
                state::get_state_event_for_key,
            },
            error::ErrorKind,
        },
        events::{
            StateEventType, SyncStateEvent,
            room::{
                join_rules::{AllowRule, JoinRule},
                member::MembershipState,
            },
            space::{child::SpaceChildEventContent, parent::SpaceParentEventContent},
        },
        room::{RoomSummary, RoomType},
    },
    timeout::timeout,
};
use serde::Serialize;

use crate::{
    App, Error, Failure, PublicRoom, Result,
    rooms::note_gone,
    stickers::hidden,
    words::{t, t_with},
};

/// How many rooms of a space are asked for at a time (a server may give fewer: Synapse
/// gives fifty).
const SPACE_ROOMS: u32 = 200;

/// How many characters are kept of a name and of a topic that a room of a space has.
const NAME_LENGTH: usize = 200;
const TOPIC_LENGTH: usize = 1000;

/// How many spaces are remembered half read, for their next rooms ([`App::space_home`]).
const WALKS: usize = 16;

/// How long the server is given to say what else the user is in below a space they are
/// about to leave, and who runs those rooms with them.
const LEAVING_ASKED_WITHIN: Duration = Duration::from_secs(10);

/// How long the server is given to take the user out of one room.
const LEAVE_WITHIN: Duration = Duration::from_secs(30);

/// After how many rooms in a row for which no answer came the rest is not tried.
const UNANSWERED: usize = 2;

/// A space and what it holds itself: its rooms, and the spaces in it, each with a page of
/// its own. A large space comes in parts.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SpaceHome {
    pub space: PublicRoom,
    pub rooms: Vec<PublicRoom>,
    pub subspaces: Vec<PublicRoom>,
    /// What to ask the next part with, where there is one.
    pub more: Option<String>,
}

/// What becomes of the way back into a room that is left.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WayBack {
    /// Anyone may join it, or ask to.
    Open,
    /// Only by an invitation; so too where being in the space that is left let one in.
    Invited,
    /// None: nobody is left in it to let anyone in.
    Gone,
}

/// A room the user is in that can be left along with a space, and what leaving it means.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LeavingRoom {
    pub id: String,
    /// Empty where the room has none that this device knows.
    pub name: String,
    /// `mxc://` URI.
    pub avatar_url: Option<String>,
    /// How many people have joined.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub members: u64,
    /// Whether it is a space inside the space.
    pub is_space: bool,
    /// The way back into it for someone who leaves the space, but none of what is in it.
    pub way_back: WayBack,
    /// The spaces inside the space whose members it lets in, where that is the way back: with
    /// all of these left too, only an invitation is.
    pub through: Vec<String>,
    /// Whether others stay behind in it with nobody who can run it.
    pub only_admin: bool,
}

/// What leaving a space would mean, and what can be left along with it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SpaceLeaving {
    pub space: LeavingRoom,
    /// The rooms, then the spaces inside it, that the user is in; each by name.
    pub rooms: Vec<LeavingRoom>,
    /// False where the server did not say in time what the space holds: a room the user is
    /// in through a space they are not in may then be missing.
    pub complete: bool,
}

/// A room that was to be left and was not.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NotLeft {
    pub id: String,
    pub name: String,
    /// Why not, in words for the user.
    pub problem: String,
}

/// What came of leaving a space with some of its rooms.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SpaceDeparture {
    /// The rooms the user is no longer in, by ID.
    pub left: Vec<String>,
    /// Those that could not be left; the space itself among them, if it could not.
    pub not_left: Vec<NotLeft>,
    /// Whether the user is out of the space: only once out of every room chosen with it, so
    /// that a room that could not be left can still be found there.
    pub space_left: bool,
}

/// A space being read, part by part: what was seen of it, so that no room comes twice and
/// a server that gives the same part again is not asked for ever.
#[derive(Clone, Debug, Default)]
pub(crate) struct Walk {
    cursors: HashSet<String>,
    seen: HashSet<OwnedRoomId>,
    /// The servers each room can be joined through, as the spaces that hold it say.
    routes: HashMap<OwnedRoomId, Vec<OwnedServerName>>,
}

impl Walk {
    /// Notes through which servers a room can be joined. Several spaces can hold the same
    /// room, each with servers of its own: the first said stay first.
    fn route(&mut self, child: OwnedRoomId, via: Vec<OwnedServerName>) {
        if via.is_empty() {
            return;
        }
        let known = self.routes.entry(child).or_default();
        for server in via {
            if !known.contains(&server) {
                known.push(server);
            }
        }
    }

    /// Whether the room was not seen before.
    fn is_new(&mut self, room: &RoomId) -> bool {
        self.seen.insert(room.to_owned())
    }

    /// Notes where the next part starts.
    fn goes_on(&mut self, cursor: Option<&str>) -> Result<()> {
        if let Some(cursor) = cursor
            && !self.cursors.insert(cursor.to_owned())
        {
            return Err(Error::RepeatedSpacePage);
        }
        Ok(())
    }
}

/// The spaces half read, by where their next part starts: the latest [`WALKS`].
#[derive(Debug, Default)]
pub(crate) struct Walks(VecDeque<(String, HalfRead)>);

#[derive(Clone, Debug)]
struct HalfRead {
    space: PublicRoom,
    walk: Walk,
}

impl Walks {
    fn keep(&mut self, cursor: String, read: HalfRead) {
        self.0.retain(|(known, _)| *known != cursor);
        self.0.push_back((cursor, read));
        if self.0.len() > WALKS {
            self.0.pop_front();
        }
    }

    /// (It stays: the same part may be asked for again, after a failure.)
    fn at(&self, cursor: &str) -> Option<HalfRead> {
        self.0
            .iter()
            .find(|(known, _)| known == cursor)
            .map(|(_, read)| read.clone())
    }
}

/// `text`, which another server chose, as it is shown: at most `most` characters of it, and
/// without what would turn the words around it (`bidi.rs`). Nothing where it holds nothing.
fn shown(text: &str, most: usize) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let cut = match text.char_indices().nth(most) {
        Some((at, _)) => format!("{}…", text[..at].trim_end()),
        None => text.to_owned(),
    };
    Some(crate::bidi::cleaned(cut))
}

/// A name, on one line.
fn shown_name(name: &str) -> Option<String> {
    let line = name
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    shown(&line, NAME_LENGTH)
}

/// The way back into a room with this rule for someone who left the space `leaving`, and the
/// spaces that way goes through, where it goes through any. `others`: whether anyone stays in
/// the room to let someone in. `is_in` says whether the user is in a space.
fn way_back(
    rule: Option<&JoinRule>,
    others: bool,
    leaving: &RoomId,
    is_in: impl Fn(&RoomId) -> bool,
) -> (WayBack, Vec<OwnedRoomId>) {
    if !others {
        return (WayBack::Gone, Vec::new());
    }
    match rule {
        Some(JoinRule::Public | JoinRule::Knock | JoinRule::KnockRestricted(_)) => {
            (WayBack::Open, Vec::new())
        }
        Some(JoinRule::Restricted(rule)) => {
            let through: Vec<_> = rule
                .allow
                .iter()
                .filter_map(|allow| match allow {
                    AllowRule::RoomMembership(member) => Some(member.room_id.clone()),
                    _ => None,
                })
                .filter(|space| space != leaving && is_in(space))
                .collect();
            if through.is_empty() {
                (WayBack::Invited, through)
            } else {
                (WayBack::Open, through)
            }
        }
        _ => (WayBack::Invited, Vec::new()),
    }
}

/// Leaves the rooms chosen, one after another, and the space last. One that cannot be left
/// is named, and the others go on; then the space is kept.
///
/// `joined` asks the server what the user is in: before the first room, where anything
/// that is no longer so stops it all, and again before each room, since a room left on
/// another device may have become an invitation, which leaving would decline.
async fn leave_chosen<'a, J, F>(
    space: &'a str,
    rooms: &'a [String],
    mut joined: impl FnMut() -> J,
    mut leave: impl FnMut(&'a str) -> F,
) -> Result<(Vec<String>, Vec<(String, Error)>, bool)>
where
    J: Future<Output = Result<HashSet<String>>>,
    F: Future<Output = Result<()>>,
{
    let now = joined().await?;
    if !now.contains(space) || rooms.iter().any(|id| !now.contains(id)) {
        return Err(Error::SpaceChanged);
    }
    let mut now = Some(now);
    let mut out = async |id: &'a str| -> Result<()> {
        let current = match now.take() {
            Some(first) => first,
            None => joined().await?,
        };
        if current.contains(id) {
            leave(id).await?;
        }
        Ok(())
    };
    let mut left = Vec::new();
    let mut not_left: Vec<(String, Error)> = Vec::new();
    let mut unanswered = 0;
    for id in rooms {
        if unanswered == UNANSWERED {
            not_left.push((id.clone(), Error::NoAnswer));
            continue;
        }
        match out(id).await {
            Ok(()) => {
                unanswered = 0;
                left.push(id.clone());
            }
            Err(e) => {
                unanswered = if answered(&e) { 0 } else { unanswered + 1 };
                not_left.push((id.clone(), e));
            }
        }
    }
    if !not_left.is_empty() {
        return Ok((left, not_left, false));
    }
    match out(space).await {
        Ok(()) => Ok((left, not_left, true)),
        Err(e) => {
            not_left.push((space.to_owned(), e));
            Ok((left, not_left, false))
        }
    }
}

/// Whether the server itself said no, rather than nothing.
fn answered(error: &Error) -> bool {
    match error {
        Error::Http(e) => e.as_client_api_error().is_some(),
        Error::Sdk(e) => e.as_client_api_error().is_some(),
        Error::NoAnswer => false,
        _ => true,
    }
}

impl App {
    /// One part of what a space holds: of the space itself alone (`depth` 1), or of all
    /// that is below it.
    async fn space_page(
        &self,
        space: &RoomId,
        from: Option<String>,
        depth: Option<u32>,
        walk: &mut Walk,
    ) -> Result<hierarchy::Response> {
        let mut request = hierarchy::Request::new(space.to_owned());
        request.limit = Some(UInt::from(SPACE_ROOMS));
        request.from = from;
        request.max_depth = depth.map(UInt::from);
        let mut found = self.client.send(request).await?;
        // (Another app may have listed the room of the user's own emoji in a space.)
        found.rooms.retain(|chunk| {
            let known = self.client.get_room(&chunk.summary.room_id);
            !known.is_some_and(|room| hidden(&room))
        });
        // Each space says through which servers its rooms can be joined; without those a
        // room on another server cannot be found by its ID. (Of a space read by itself only
        // its own word counts: what a space inside it holds is on that one's page.)
        for child in found
            .rooms
            .iter()
            .filter(|chunk| depth.is_none() || chunk.summary.room_id == space)
            .flat_map(|chunk| &chunk.children_state)
        {
            if let Ok(child) = child.deserialize() {
                walk.route(child.state_key, child.content.via);
            }
        }
        walk.goes_on(found.next_batch.as_deref())?;
        Ok(found)
    }

    /// Everything below a space, spaces too, each once and in the order the server has it.
    async fn below(&self, space: &RoomId) -> Result<Vec<RoomSummary>> {
        let mut walk = Walk::default();
        walk.is_new(space);
        let mut below = Vec::new();
        let mut from = None;
        loop {
            let found = self.space_page(space, from, None, &mut walk).await?;
            below.extend(
                found
                    .rooms
                    .into_iter()
                    .map(|chunk| chunk.summary)
                    .filter(|room| walk.is_new(&room.room_id)),
            );
            from = found.next_batch;
            if from.is_none() {
                self.ways_in.lock().unwrap().extend(walk.routes);
                return Ok(below);
            }
        }
    }

    fn told(&self, room: RoomSummary) -> PublicRoom {
        PublicRoom {
            joined: self
                .client
                .get_room(&room.room_id)
                .is_some_and(|known| known.state() == RoomState::Joined),
            id: room.room_id.to_string(),
            name: room.name.as_deref().and_then(shown_name),
            topic: room.topic.and_then(|topic| shown(&topic, TOPIC_LENGTH)),
            alias: room.canonical_alias.map(|alias| alias.to_string()),
            avatar_url: room.avatar_url.map(|url| url.to_string()),
            members: room.num_joined_members.into(),
        }
    }

    /// The rooms of a space, and of the spaces inside it, as the server tells them: also
    /// those the user has not joined, which is how the rooms of a space are found. The
    /// spaces themselves are left out.
    pub async fn space_rooms(&self, space_id: &str) -> Result<Vec<PublicRoom>> {
        Ok(self
            .below(<&RoomId>::try_from(space_id)?)
            .await?
            .into_iter()
            .filter(|room| room.room_type != Some(RoomType::Space))
            .map(|room| self.told(room))
            .collect())
    }

    /// What a space holds itself, for a page of its own: one level, also of a space the user
    /// is not in, where the server tells of it. A large space comes in parts: `more` is
    /// what the part before said it goes on with ([`SpaceHome::more`]).
    pub async fn space_home(&self, space_id: &str, more: Option<&str>) -> Result<SpaceHome> {
        // Parental control: not while it holds.
        self.parental.check()?;
        let id = <&RoomId>::try_from(space_id)?;
        let (mut space, mut walk) = match more {
            None => (None, Walk::default()),
            Some(cursor) => {
                let read = self.space_walks.lock().unwrap().at(cursor);
                let read = read.ok_or(Error::SpaceChanged)?;
                (Some(read.space), read.walk)
            }
        };
        let found = self
            .space_page(id, more.map(str::to_owned), Some(1), &mut walk)
            .await?;
        // (It may have come to hold while the server was asked.)
        self.parental.check()?;
        let (mut rooms, mut subspaces) = (Vec::new(), Vec::new());
        for room in found.rooms.into_iter().map(|chunk| chunk.summary) {
            let is_space = room.room_type == Some(RoomType::Space);
            if room.room_id == id {
                if is_space && space.is_none() {
                    space = Some(self.told(room));
                }
            } else if walk.routes.contains_key(&room.room_id) && walk.is_new(&room.room_id) {
                if is_space { &mut subspaces } else { &mut rooms }.push(self.told(room));
            }
        }
        let space = space.ok_or(Error::SpaceChanged)?;
        self.ways_in.lock().unwrap().extend(walk.routes.clone());
        if let Some(cursor) = &found.next_batch {
            let space = space.clone();
            let read = HalfRead { space, walk };
            self.space_walks.lock().unwrap().keep(cursor.clone(), read);
        }
        Ok(SpaceHome {
            space,
            rooms,
            subspaces,
            more: found.next_batch,
        })
    }

    /// A space the user is in, with its settings: never one they only look at, or that an
    /// upgrade replaced, also where the page that asks is older than that. A room that is no
    /// space passes as it always did.
    pub(crate) fn room_to_manage(&self, room_id: &str) -> Result<Room> {
        let room = self.room(room_id)?;
        if room.is_space() {
            self.parental.check()?;
            if room.state() != RoomState::Joined || room.is_tombstoned() {
                return Err(Error::SpaceChanged);
            }
        }
        Ok(room)
    }

    /// Lists a room the user is in already in a space. Only the space changes: nobody is
    /// invited, and who may join the room stays as it is.
    pub async fn add_room_to_space(&self, space_id: &str, room_id: &str) -> Result<()> {
        self.parental.check()?;
        let space = self.room(space_id)?;
        let room = self.room(room_id)?;
        let fits = || {
            space.is_space()
                && space.state() == RoomState::Joined
                && !space.is_tombstoned()
                && room.state() == RoomState::Joined
                && !room.is_tombstoned()
                && room
                    .create_content()
                    .is_some_and(|content| content.room_type.is_none())
        };
        if !fits() || room.is_direct().await.unwrap_or(true) || !may_list_in(&space).await {
            return Err(Error::SpaceChanged);
        }
        // Not over a link that is there: that one may have its own place or be suggested. A
        // link without servers is one taken away.
        let request = get_state_event_for_key::v3::Request::new(
            space.room_id().to_owned(),
            StateEventType::SpaceChild,
            room_id.to_owned(),
        );
        match self.client.send(request).await {
            Ok(found) => {
                let content: serde_json::Value =
                    serde_json::from_str(found.event_or_content.get())?;
                if content
                    .get("via")
                    .is_some_and(|via| via.as_array().is_none_or(|servers| !servers.is_empty()))
                {
                    return Err(Error::SpaceChanged);
                }
            }
            Err(error) if matches!(error.client_api_error_kind(), Some(ErrorKind::NotFound)) => {}
            Err(error) => return Err(error.into()),
        }
        // The server's own word on both memberships, last before the space's members learn
        // of the room: it may have been left on another device a moment ago.
        let joined = self.joined_at_server().await?;
        if !joined.contains(space_id) || !joined.contains(room_id) || !fits() {
            return Err(Error::SpaceChanged);
        }
        self.parental.check()?;
        space
            .send_state_event_for_key(room.room_id(), SpaceChildEventContent::new(self.via()?))
            .await?;
        Ok(())
    }

    /// Takes a room, or a space, out of a space. It stays as it is: whoever is in it stays
    /// in it, and who may join does not change. Where the user may, the room no longer says
    /// that it belongs to the space either.
    pub async fn remove_room_from_space(&self, space_id: &str, room_id: &str) -> Result<()> {
        let space = self.room_to_manage(space_id)?;
        let id = <&RoomId>::try_from(room_id)?;
        if !space.is_space() || !may_list_in(&space).await {
            return Err(Error::SpaceChanged);
        }
        // (A link that names no servers is one taken away: there is no other way.)
        let nothing = || serde_json::json!({});
        space
            .send_state_event_raw("m.space.child", id.as_str(), nothing())
            .await?;
        let Some(room) = self.client.get_room(id) else {
            return Ok(());
        };
        let says_so = room
            .get_state_event_static_for_key::<SpaceParentEventContent, _>(space.room_id())
            .await
            .is_ok_and(|link| link.is_some());
        if says_so
            && room.state() == RoomState::Joined
            && room
                .power_levels_or_default()
                .await
                .user_can_send_state(room.own_user_id(), StateEventType::SpaceParent)
            && let Err(e) = room
                .send_state_event_raw("m.space.parent", space_id, nothing())
                .await
        {
            // The space is what lists it: it is out of it either way.
            tracing::warn!("a room taken out of a space still says it is in it: {e}");
        }
        Ok(())
    }

    /// What the user is in, as the server has it now.
    async fn joined_at_server(&self) -> Result<HashSet<String>> {
        let answer = self.client.send(joined_rooms::v3::Request::new()).await?;
        Ok(answer
            .joined_rooms
            .iter()
            .map(ToString::to_string)
            .collect())
    }

    /// The rooms and spaces below a space that the user is in, as far as this device knows
    /// by itself: through the spaces they are in.
    async fn joined_below(&self, space: &Room) -> Vec<Room> {
        let mut seen = HashSet::from([space.room_id().to_owned()]);
        let mut spaces = VecDeque::from([space.clone()]);
        let mut below = Vec::new();
        while let Some(space) = spaces.pop_front() {
            for child in children_of(&space).await {
                if !seen.insert(child.clone()) {
                    continue;
                }
                let Some(room) = self.client.get_room(&child) else {
                    continue;
                };
                if room.state() != RoomState::Joined || hidden(&room) {
                    continue;
                }
                if room.is_space() {
                    spaces.push_back(room.clone());
                }
                below.push(room);
            }
        }
        below
    }

    /// As [`App::joined_below`], with what the server knows besides: rooms in a space that
    /// the user is not in. And whether it said so in time.
    async fn all_joined_below(&self, space: &Room) -> (Vec<Room>, bool) {
        let mut below = self.joined_below(space).await;
        let told = timeout(self.below(space.room_id()), LEAVING_ASKED_WITHIN).await;
        let Ok(Ok(told)) = told else {
            return (below, false);
        };
        let known: HashSet<_> = below.iter().map(|room| room.room_id().to_owned()).collect();
        below.extend(
            told.into_iter()
                .filter(|room| !known.contains(&room.room_id))
                .filter_map(|room| self.client.get_room(&room.room_id))
                .filter(|room| room.state() == RoomState::Joined),
        );
        (below, true)
    }

    /// What leaving a space would mean, and what can be left along with it: the rooms the
    /// user is in below it, and for each whether there is a way back, and whether anyone
    /// would be left to run it. Nothing is left by asking.
    pub async fn space_leaving(&self, space_id: &str) -> Result<SpaceLeaving> {
        let space = self.space_to_leave(space_id)?;
        let (below, complete) = self.all_joined_below(&space).await;
        let leaving = space.room_id();
        let (space_itself, mut rooms) = futures_util::join!(
            leaving_room(&space, leaving, &below),
            join_all(below.iter().map(|room| leaving_room(room, leaving, &below))),
        );
        rooms.sort_by_cached_key(|room| (room.is_space, room.name.to_lowercase(), room.id.clone()));
        Ok(SpaceLeaving {
            space: space_itself,
            rooms,
            complete,
        })
    }

    fn space_to_leave(&self, space_id: &str) -> Result<Room> {
        // Parental control: not while it holds.
        self.parental.check()?;
        let space = self.room(space_id)?;
        if !space.is_space() || space.state() != RoomState::Joined {
            return Err(Error::SpaceChanged);
        }
        Ok(space)
    }

    /// Leaves a space, and with it exactly the rooms chosen (`room_ids`), of those
    /// [`App::space_leaving`] names. Where one of them is not in the space, or the user not
    /// in it, nothing is left at all. A room that then cannot be left is named, the others
    /// go on, and the user stays in the space.
    pub async fn leave_space(&self, space_id: &str, room_ids: &[String]) -> Result<SpaceDeparture> {
        let space = self.space_to_leave(space_id)?;
        let mut below = self.joined_below(&space).await;
        let missing = |below: &[Room]| {
            room_ids
                .iter()
                .any(|id| !below.iter().any(|room| room.room_id() == id))
        };
        if missing(&below) {
            below = self.all_joined_below(&space).await.0;
        }
        let once: HashSet<_> = room_ids.iter().collect();
        if missing(&below) || once.len() != room_ids.len() {
            return Err(Error::SpaceChanged);
        }
        // The rooms first, then the spaces they are in.
        let mut chosen = room_ids.to_vec();
        chosen.sort_by_key(|id| {
            below
                .iter()
                .any(|room| room.room_id() == id && room.is_space())
        });
        let joined = || async {
            timeout(self.joined_at_server(), LEAVE_WITHIN)
                .await
                .unwrap_or(Err(Error::NoAnswer))
        };
        let leave = |id: &str| {
            let id = id.to_owned();
            async move {
                self.parental.check()?;
                let room = self.room(&id)?;
                // `Room::leave` would leave the rooms this one replaced as well, which nobody
                // chose. Sync takes it off the lists.
                let request = leave_room::v3::Request::new(room.room_id().to_owned());
                timeout(self.client.send(request).into_future(), LEAVE_WITHIN)
                    .await
                    .map_err(|_| Error::NoAnswer)??;
                note_gone(&room);
                Ok(())
            }
        };
        let (left, not_left, space_left) = leave_chosen(space_id, &chosen, joined, leave).await?;
        Ok(SpaceDeparture {
            left,
            not_left: not_left
                .into_iter()
                .map(|(id, error)| NotLeft {
                    name: self.room(&id).map_or_default(|room| name_of(&room)),
                    id,
                    problem: why_not(&error),
                })
                .collect(),
            space_left,
        })
    }
}

/// Whether the user may list rooms in a space, and take them out.
async fn may_list_in(space: &Room) -> bool {
    space
        .power_levels_or_default()
        .await
        .user_can_send_state(space.own_user_id(), StateEventType::SpaceChild)
}

/// What a space holds itself, as this device has its state: the links that name a server.
async fn children_of(space: &Room) -> Vec<OwnedRoomId> {
    space
        .get_state_events_static::<SpaceChildEventContent>()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|raw| match raw.deserialize() {
            Ok(SyncOrStrippedState::Sync(SyncStateEvent::Original(event)))
                if !event.content.via.is_empty() =>
            {
                Some(event.state_key)
            }
            _ => None,
        })
        .collect()
}

/// Why a room was not left, in the words the apps have for a failed action (`errorWords`): what
/// the core says of it, with the request's address or the server's codes, is for the log.
fn why_not(error: &Error) -> String {
    let failure = error.failure();
    if failure != Failure::Other {
        tracing::warn!("a room was not left: {}", error.message());
    }
    match failure {
        Failure::NoConnection => t("Smaltino could not reach your server. Try again."),
        Failure::Refused(None) => t("Your server refused this."),
        Failure::Refused(Some(words)) => t_with(
            "Your server refused this. It said: {words}",
            &[("words", &words)],
        ),
        Failure::Other => error.message(),
    }
}

/// What a room the user is in is called, as the room list has it.
fn name_of(room: &Room) -> String {
    room.cached_display_name()
        .map_or_default(|name| crate::bidi::cleaned(name.to_string()))
}

/// What it means to leave `room` along with the space `leaving`; `below` is what the user is in
/// below that space.
async fn leaving_room(room: &Room, leaving: &RoomId, below: &[Room]) -> LeavingRoom {
    let members = room.joined_members_count();
    let others = members > 1;
    let client = room.client();
    let is_in = |id: &RoomId| {
        client
            .get_room(id)
            .is_some_and(|room| room.state() == RoomState::Joined)
    };
    let (way_back, through) = way_back(room.join_rule().as_ref(), others, leaving, is_in);
    // A space elsewhere that lets them in is not left here.
    let elsewhere = |id: &OwnedRoomId| !below.iter().any(|room| room.room_id() == id);
    let through = if through.iter().any(elsewhere) {
        Vec::new()
    } else {
        through.iter().map(ToString::to_string).collect()
    };
    LeavingRoom {
        id: room.room_id().to_string(),
        name: name_of(room),
        avatar_url: room.avatar_url().map(|url| url.to_string()),
        members,
        is_space: room.is_space(),
        way_back,
        through,
        only_admin: others && is_only_admin(room).await,
    }
}

/// Whether the user runs the room and nobody else in it does. Where it cannot be found out
/// whether someone else who may is still in it, it is not said that they are the only one.
async fn is_only_admin(room: &Room) -> bool {
    let own = room.own_user_id();
    let levels = room.power_levels_or_default().await;
    let runs = |user: &OwnedUserId| {
        matches!(
            RoomMemberRole::suggested_role_for_power_level(levels.for_user(user)),
            RoomMemberRole::Creator | RoomMemberRole::Administrator
        )
    };
    if !runs(&own.to_owned()) {
        return false;
    }
    let others: HashSet<OwnedUserId> = levels
        .users
        .keys()
        .cloned()
        .chain(room.creators().unwrap_or_default())
        .filter(|user| user != own && runs(user))
        .collect();
    // Some(true) for someone in it, Some(false) for someone who is not, None where that is
    // not known here.
    let is_in = async |user: &OwnedUserId| {
        room.get_member_no_sync(user)
            .await
            .ok()
            .flatten()
            .map(|member| *member.membership() == MembershipState::Join)
    };
    for asked in [false, true] {
        if asked {
            match timeout(room.sync_members(), LEAVING_ASKED_WITHIN).await {
                Ok(Ok(())) => {}
                _ => return false,
            }
        }
        let mut unknown = false;
        for user in &others {
            match is_in(user).await {
                Some(true) => return false,
                Some(false) => {}
                // Once all members are known, someone who is not among them never was one.
                None => unknown = !asked,
            }
        }
        if !unknown {
            return true;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, collections::HashSet, future::ready};

    use matrix_sdk::ruma::{
        events::room::join_rules::{AllowRule, JoinRule, Restricted},
        owned_room_id, room_id, server_name,
    };

    use super::{NAME_LENGTH, Walk, WayBack, leave_chosen, shown, shown_name, way_back};
    use crate::Error;

    #[test]
    fn a_space_keeps_all_routes_to_one_child_and_sees_each_room_once() {
        let child = room_id!("!pottery:example.org");
        let first = server_name!("first.example.org").to_owned();
        let second = server_name!("second.example.org").to_owned();
        let mut walk = Walk::default();
        walk.route(child.to_owned(), vec![]);
        assert!(walk.routes.is_empty());
        walk.route(child.to_owned(), vec![first.clone()]);
        walk.route(child.to_owned(), vec![second.clone(), first.clone()]);
        walk.route(child.to_owned(), vec![]);
        assert_eq!(walk.routes[child], vec![first, second]);
        assert!(walk.is_new(child));
        assert!(!walk.is_new(child));
        walk.goes_on(Some("next")).unwrap();
        walk.goes_on(None).unwrap();
        assert!(matches!(
            walk.goes_on(Some("next")),
            Err(Error::RepeatedSpacePage)
        ));
    }

    #[test]
    fn a_name_from_elsewhere_is_one_line_of_bounded_length() {
        assert_eq!(
            shown_name(" Two\n\tlines\u{0} "),
            Some("Two lines".to_owned())
        );
        assert_eq!(shown_name(" \n "), None);
        assert_eq!(shown_name("\u{202E}evil"), Some("evil".to_owned()));
        let long = shown_name(&"é".repeat(NAME_LENGTH + 1)).unwrap();
        assert_eq!(long.chars().count(), NAME_LENGTH + 1);
        assert!(long.ends_with('…'));
        assert_eq!(
            shown("two\nlines", NAME_LENGTH),
            Some("two\nlines".to_owned())
        );
    }

    #[test]
    fn the_way_back_goes_through_the_spaces_one_stays_in() {
        let (left, inner) = (
            room_id!("!left:example.org"),
            owned_room_id!("!in:example.org"),
        );
        let of = |spaces: &[&matrix_sdk::ruma::RoomId]| {
            JoinRule::Restricted(Restricted::new(
                spaces
                    .iter()
                    .map(|space| AllowRule::room_membership((*space).to_owned()))
                    .collect(),
            ))
        };
        let back = |rule: &JoinRule| way_back(Some(rule), true, left, |space| space != "!not:here");
        assert_eq!(back(&JoinRule::Public), (WayBack::Open, vec![]));
        assert_eq!(back(&JoinRule::Knock), (WayBack::Open, vec![]));
        assert_eq!(back(&JoinRule::Invite), (WayBack::Invited, vec![]));
        assert_eq!(back(&of(&[left])), (WayBack::Invited, vec![]));
        assert_eq!(
            back(&of(&[left, room_id!("!not:here")])),
            (WayBack::Invited, vec![])
        );
        assert_eq!(back(&of(&[left, &inner])), (WayBack::Open, vec![inner]));
        // Nobody left in it to let anyone in, whatever its rule.
        assert_eq!(
            way_back(Some(&JoinRule::Public), false, left, |_| true),
            (WayBack::Gone, vec![])
        );
    }

    fn ids<const N: usize>(ids: [&str; N]) -> HashSet<String> {
        ids.into_iter().map(String::from).collect()
    }

    #[tokio::test]
    async fn leaving_a_space_checks_the_whole_choice_before_the_first_leave() {
        let mut tried = Vec::new();
        let rooms = ["one", "two"].map(String::from);
        let first = leave_chosen(
            "space",
            &rooms,
            || ready(Ok(ids(["one", "space"]))),
            |id| {
                tried.push(id.to_owned());
                ready(Ok(()))
            },
        )
        .await;
        assert!(matches!(first, Err(Error::SpaceChanged)));
        assert_eq!(tried, Vec::<String>::new());
        let offline = leave_chosen(
            "space",
            &rooms,
            || ready(Err(Error::NoAnswer)),
            |_| ready(Ok(())),
        )
        .await;
        assert!(matches!(offline, Err(Error::NoAnswer)));
    }

    #[tokio::test]
    async fn a_room_left_elsewhere_meanwhile_is_not_left_again() {
        let server = RefCell::new(ids(["one", "two", "space"]));
        let mut tried = Vec::new();
        let rooms = ["one", "two"].map(String::from);
        let (left, not_left, space_left) = leave_chosen(
            "space",
            &rooms,
            || ready(Ok(server.borrow().clone())),
            |id| {
                tried.push(id.to_owned());
                // Another device leaves the second room while the first is being left.
                *server.borrow_mut() = ids(["space"]);
                ready(Ok(()))
            },
        )
        .await
        .unwrap();
        assert_eq!(tried, ["one", "space"]);
        assert_eq!(left, rooms);
        assert!(not_left.is_empty() && space_left);
    }

    #[tokio::test]
    async fn a_room_that_cannot_be_left_keeps_the_space_and_not_the_others() {
        let rooms = ["one", "two", "three"].map(String::from);
        for stuck in ["two", "space", "none"] {
            let mut tried = Vec::new();
            let (left, not_left, space_left) = leave_chosen(
                "space",
                &rooms,
                || ready(Ok(ids(["one", "two", "three", "space"]))),
                |id| {
                    tried.push(id.to_owned());
                    ready(if id == stuck {
                        Err(Error::SpaceChanged)
                    } else {
                        Ok(())
                    })
                },
            )
            .await
            .unwrap();
            let not: Vec<_> = not_left.iter().map(|(id, _)| id.as_str()).collect();
            if stuck == "two" {
                assert_eq!(tried, ["one", "two", "three"]);
                assert_eq!(left, ["one", "three"]);
            } else {
                assert_eq!(tried, ["one", "two", "three", "space"]);
                assert_eq!(left, rooms);
            }
            assert_eq!(not.is_empty(), stuck == "none");
            assert!(not.is_empty() || not == [stuck]);
            assert_eq!(space_left, stuck == "none");
        }
    }

    #[tokio::test]
    async fn a_server_that_is_gone_is_not_asked_for_every_room() {
        let rooms = ["one", "two", "three", "four"].map(String::from);
        let mut tried = Vec::new();
        let (left, not_left, space_left) = leave_chosen(
            "space",
            &rooms,
            || ready(Ok(ids(["one", "two", "three", "four", "space"]))),
            |id| {
                tried.push(id.to_owned());
                ready(Err(Error::NoAnswer))
            },
        )
        .await
        .unwrap();
        assert_eq!(tried, ["one", "two"]);
        assert!(left.is_empty() && !space_left);
        assert_eq!(not_left.len(), 4);
    }
}
