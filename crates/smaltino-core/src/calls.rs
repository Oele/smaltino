//! Being in a room's call: the Matrix side of it, which is vermiculatum's work.
//!
//! A call here is the membership of this device in the call of a room, kept alive for as
//! long as its [`CallHandle`] is, with what the media layer needs to know passed on: who
//! else is there, the keys their media is encrypted with and our own, and how to get into
//! the SFU. The media itself (the SFU's client, the microphone, what is heard) belongs to
//! each client: the browser's is JavaScript, Android's is native.

use std::{
    collections::{BTreeSet, HashSet, VecDeque},
    sync::{Arc, OnceLock},
    time::Duration,
};

use futures_util::{StreamExt, stream::FuturesUnordered};
use matrix_sdk::{
    room::MessagesOptions,
    ruma::{OwnedUserId, UserId, events::AnySyncTimelineEvent, serde::Raw, time::Instant},
    sleep::sleep,
};
use matrix_sdk_ui::sync_service::State;
use serde::Serialize;
use tokio::sync::{broadcast::error::RecvError, mpsc, oneshot};
use vermiculatum::notification::Kind;
use vermiculatum::{MatrixClient as _, Member, Slot, call::Event, upkeep::Status};
use vermiculatum_matrix_sdk::SfuAccess;

use crate::{
    App, Callback, Error, Person, Result, Subscription,
    call_away::{CallAway, Waiting},
    call_unheard::{self, Unheard},
    gestures::{self, Gestures, Wanted},
    late_keys::{InCall, OfACall},
    read_late,
    ring_again::RingAgain,
    rings::{AUDIO, Rung, VIDEO, heard_of, in_two},
    rooms::{call_members_as_read, in_call, membership_since},
    status::is_one_emoji,
};

/// How long before the call was joined its ring may have gone out, by the homeserver's
/// clock, for a decline of it to count: the two clocks need not agree.
const RING_CLOCK_SLACK_MS: u64 = 60_000;

/// How long a list of who is in the call waits before it goes to the apps, for a newer one
/// to take its place. One sync answer can change the list twice: vermiculatum (since
/// bc51585) takes sticky memberships (MSC4354) from the SDK as soon as the SDK has them,
/// before the room's state is handed out, so our own membership in room state and someone's
/// sticky membership that came back in one answer were told as her alone and then, a moment
/// later, as the two of them. vermiculatum cannot cheaply put the two together; its author
/// suggests that a client bundles the lists for a few tens of milliseconds.
///
/// That bundles most of them, not all: the moment is the SDK's, which stores the answer in
/// its event cache in between, 5 to 40 ms in a test build here and more than 50 with the
/// machine busy (2026-12-02). Nothing shows when it does not: the apps leave their own
/// device out of who they show in the call, so her alone and the two of them look alike.
///
/// Every list waits, the first of a call too: that is the one told twice, when our own
/// membership comes back beside someone else's. And a leave as well: nobody notices 50 ms,
/// and the one thing an app decides by the list at once, whether a declined ring leaves it
/// alone, has the list passed on before it.
const MEMBERS_SETTLE: Duration = Duration::from_millis(50);

/// How often a call of two looks whether the other is still in it (see [`Company`]).
const LOOK_FOR_COMPANY_EVERY: Duration = Duration::from_secs(1);

/// How many looks in a row a call of two finds the other gone before it ends: one look
/// could fall between two memberships of theirs. (The first is taken as soon as the call's
/// list loses them, the next a look later: see [`Company::lost`].)
const GONE_FOR_LOOKS: u8 = 2;

/// How long a call of two keeps waiting for the other, once this device reaches its
/// homeserver again after it could not: the homeserver may have ended their membership by
/// their delayed leave meanwhile, as it does when it has not heard from a device for a
/// while ([`LEAVE_HELD_MS`]), and they put it back once they get through again:
/// at their next try, three to five seconds apart (as this device puts its own back).
/// Twice that, and a little more. A real leave then ends the call that much later.
///
/// Without it, a homeserver that was gone for five seconds ended every call of two: each
/// side read the other's leave, sent by the homeserver as it came back, two looks before
/// the other's membership was back, and left; then the other read that leave and left too
/// (the web's `@lab-restart` test, 2 of 8 runs, 8 December 2026).
const BACK_AFTER_AN_OUTAGE: Duration = Duration::from_secs(12);

/// For how long our homeserver holds the leave it is to send for this device (its delayed
/// leave, MSC4140) without hearing from it, in milliseconds. It is started over every five
/// seconds, so a silence of a little less than this, on our side or the homeserver's, ends
/// no membership of ours: nobody is told anything, no key changes, and both go on hearing
/// each other. Once it has gone out, a call of two with a smaltino at the other end waits for
/// us (`call_away.rs`), but our key is replaced there meanwhile, and we hear nothing; other
/// clients take us for gone.
///
/// It was vermiculatum's own eight seconds until 25 December 2026, which left three for
/// whatever went wrong: a homeserver that was busy or restarted for ten ended every call on
/// it. The price is that a device that dies in a call, or an app that is killed, stands in
/// it for that much longer. For as long as the SFU takes to notice as well: livekit-server and
/// musivum both let go of a device after some twenty seconds of silence (measured, 20.4 to
/// 20.5 s), and until then its tile stands there anyway. Hanging up is not touched: it sends
/// the leave at once.
const LEAVE_HELD_MS: u64 = 20_000;

/// Where our own membership in a call stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "snake_case")]
pub enum CallStatus {
    Joining,
    Joined,
    /// The homeserver has not been reached for so long that it has probably ended the
    /// membership; it is restored when it is reached again.
    Disconnected,
    Leaving,
    Left,
    Failed,
}

/// A device that is in the call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct CallMember {
    pub user_id: String,
    pub device_id: String,
    /// The id the device goes by in the call, which a media key names it by.
    pub member_id: String,
    /// Whether it is this device.
    pub own: bool,
    /// Every identity the device may have on an SFU, of which the SFU shows one: how the
    /// media layer tells whose sound and pictures it has.
    pub identities: Vec<String>,
}

/// A key that media is encrypted with, for the media layer.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct CallKey {
    pub user_id: String,
    pub device_id: String,
    /// Every identity that device may have on the SFU, of which the SFU shows one: the
    /// key is to be set under each.
    pub identities: Vec<String>,
    /// The index media encrypted with this key carries.
    pub index: u8,
    pub key: Vec<u8>,
    /// Whether it is our own: the one to encrypt with from now on, at this index.
    pub own: bool,
}

impl std::fmt::Debug for CallKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Not the key itself.
        f.debug_struct("CallKey")
            .field("user_id", &self.user_id)
            .field("device_id", &self.device_id)
            .field("index", &self.index)
            .field("own", &self.own)
            .finish_non_exhaustive()
    }
}

/// Someone who was in the call while this device was, and left it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct CallLeaver {
    pub user_id: String,
    /// Their display name in the room, if they have one.
    pub name: Option<String>,
}

/// An emoji someone in a call shows, for a moment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct CallEmoji {
    /// Whose it is, by the id their device goes by in the call.
    pub member_id: String,
    pub emoji: String,
}

/// Something that happened in a call this device is in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CallUpdate {
    Status {
        status: CallStatus,
    },
    /// The devices in the call now, longest in it first.
    Members {
        /// Also whoever is waited for (`away`): they are in the call for whoever looks at it.
        members: Vec<CallMember>,
        /// Those of them whose membership of the call the homeserver has ended while the SFU
        /// has them still, as when it did not hear from them for a while: to be said so, that
        /// they are waited for. They are back soon, or gone from the list (`call_away.rs`).
        away: Vec<CallAway>,
        /// Of those who were in the call with this device (other people than the user), the
        /// one who left it last, if anyone has. With nobody else in it, the call is then not
        /// waiting for anyone to come: the apps say who left, not that they are calling. In
        /// a call of two that stands until the call ends here, a second or two later (it
        /// looks twice that the other is gone: `Company`); an iPhone showed "Calling …" then
        /// (4 December 2026).
        left: Option<CallLeaver>,
        /// Whoever of them hears and sees nothing of this device, longest in it first: they came
        /// into the call with another identity than the one the user had verified, and get no
        /// key until the user has verified them again or withdrawn the verification, and then at
        /// once (`call_unheard.rs`). To be said so, with those two ways to settle it.
        unheard: Vec<Person>,
    },
    Key {
        key: CallKey,
    },
    /// Someone the call rang declined it. With nobody else in the call, there is no one to
    /// wait for any more: the interface says so and leaves.
    Declined {
        user_id: String,
        /// Their display name in the room, if they have one.
        name: Option<String>,
    },
    /// What is said without a sound, all of it as it is now (`gestures.rs`): who has a hand
    /// up, by the ids the devices go by, longest up first, and the emoji shown for a moment.
    Gestures {
        hands: Vec<String>,
        emoji: Vec<CallEmoji>,
    },
    /// The call is over for this device; with why, if it was not left on purpose.
    Ended {
        problem: Option<String>,
    },
}

/// Where the media of a call goes to and comes from: an SFU (of the `LiveKit` kind) and a token for it.
/// The token does not last: ask again for each connection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct CallSfu {
    pub url: String,
    pub token: String,
}

impl From<SfuAccess> for CallSfu {
    fn from(access: SfuAccess) -> Self {
        Self {
            url: access.url,
            token: access.jwt,
        }
    }
}

enum Asked {
    OwnSfu(oneshot::Sender<Result<CallSfu>>),
    /// The SFU of the member that goes by this id, if it has one we can get into.
    SfuOf(String, oneshot::Sender<Result<Option<CallSfu>>>),
    Gesture(Wanted, oneshot::Sender<Result<()>>),
    /// Not asked but told: whom the SFU has.
    AtSfu(Option<Vec<String>>),
    Leave,
}

/// This device in a call. Dropping it leaves the call.
#[derive(Debug)]
pub struct CallHandle {
    asked: mpsc::UnboundedSender<Asked>,
    /// Why the call ended, once it has for a reason worth telling.
    why: Arc<OnceLock<String>>,
    _running: Subscription,
}

impl CallHandle {
    /// What is asked of a call that is over fails with why it ended, where that is known: an
    /// app may be told of this failure before it gets to the end that its listener was told
    /// ([`CallUpdate::Ended`]), and shows whichever comes first.
    fn over(&self) -> Error {
        let why = self.why.get().cloned();
        Error::Call(why.unwrap_or_else(|| crate::words::t("the call is over")))
    }

    /// How to get into the SFU that our own media goes to.
    pub async fn own_sfu(&self) -> Result<CallSfu> {
        let (answer, answered) = oneshot::channel();
        self.asked
            .send(Asked::OwnSfu(answer))
            .map_err(|_| self.over())?;
        answered.await.map_err(|_| self.over())?
    }

    /// How to get into the SFU that a member's media comes from: `None` when it is on
    /// none that we can get into. Members of one homeserver usually share one, so compare
    /// the URL with those already connected to. One this device may not use (on plain HTTP
    /// elsewhere) fails with [`Error::MemberCallNotSecure`], which says who, for the apps to
    /// show beside the call.
    pub async fn sfu_of(&self, member_id: &str) -> Result<Option<CallSfu>> {
        let (answer, answered) = oneshot::channel();
        self.asked
            .send(Asked::SfuOf(member_id.to_owned(), answer))
            .map_err(|_| self.over())?;
        answered.await.map_err(|_| self.over())?
    }

    /// Tells whom the SFU has besides this device: all of them, by the identities they go by
    /// there (those of [`CallMember::identities`]), at every change; `None` while this device
    /// is not connected to it itself, and cannot know. With more than one SFU, those of all.
    ///
    /// Someone whose membership of the call goes while the SFU has them is waited for, rather
    /// than gone ([`CallUpdate::Members`], `call_away.rs`): a short silence of theirs, or of the
    /// homeserver, ends no call that both sides still hear each other in.
    pub fn at_sfu(&self, identities: Option<Vec<String>>) {
        let _ = self.asked.send(Asked::AtSfu(identities));
    }

    /// Raises our hand, or lowers it. It is up, as the listener is told
    /// ([`CallUpdate::Gestures`]), once the homeserver has it.
    pub async fn set_hand(&self, raised: bool) -> Result<()> {
        self.gesture(Wanted::Hand(raised)).await
    }

    /// Shows an emoji to everybody in the call for a moment, and here.
    pub async fn react(&self, emoji: &str) -> Result<()> {
        if !is_one_emoji(emoji) {
            return Err(Error::Call(crate::words::t("Could not send the reaction.")));
        }
        self.gesture(Wanted::Emoji(emoji.to_owned())).await
    }

    async fn gesture(&self, wanted: Wanted) -> Result<()> {
        let (answer, answered) = oneshot::channel();
        self.asked
            .send(Asked::Gesture(wanted, answer))
            .map_err(|_| self.over())?;
        answered.await.map_err(|_| self.over())?
    }

    /// Leaves the call. What follows is told to the listener: leaving, left, ended.
    pub fn leave(&self) {
        let _ = self.asked.send(Asked::Leave);
    }
}

impl App {
    /// Whether a call joined in `room` now rings the others, and whether it ends when the
    /// other leaves (see [`beginning`]). A call joined where a ring is on, or was answered a
    /// moment ago, answers it.
    async fn beginning(
        &self,
        room: &matrix_sdk::Room,
        config: &mut vermiculatum::call::Config,
    ) -> Result<Option<Company>> {
        let answering = match self.answered_ring(room.room_id()) {
            Some(rung) if rung.caller.is_none() || rung.sent.is_none() => {
                Some(who_rang(room, rung).await)
            }
            other => other,
        };
        let (notify, company) = beginning(room, answering.as_ref()).await;
        let in_state = matches!(config.membership, vermiculatum::Format::RoomState);
        let stable = if let Some(rung) = &answering {
            // In the format of the caller's membership that the ring references, where that is
            // a live stable one; else stable where this member may not answer in room state.
            let referenced = match (&rung.caller, &rung.membership) {
                (Some(caller), Some(membership)) => {
                    crate::call_answer::can_answer_stably(room, caller, membership).await?
                }
                _ => false,
            };
            referenced || (in_state && crate::call_answer::must_answer_stably(room).await?)
        } else {
            notify.is_some() && in_state && crate::call_answer::must_start_stably(room).await?
        };
        if stable {
            config.membership = vermiculatum::Format::Sticky;
            config.sticky_event_type = vermiculatum_matrix_sdk::StickyEventType::Stable;
        }
        config.notify = notify;
        // What it says of itself: what the ring it answers said. One that said nothing, and a
        // call that rings, is one to talk, unless it is begun as a video call
        // ([`App::join_person_call`]).
        if answering.is_some() || notify == Some(Kind::Ring) {
            let video = answering.as_ref().and_then(|rung| rung.video) == Some(true);
            config.upkeep.intent = Some(if video { VIDEO } else { AUDIO }.to_owned());
        }
        tracing::info!(
            room_id = %room.room_id(),
            ?notify,
            answering = answering.as_ref().map(|rung| rung.event_id.as_str()),
            "joining a call"
        );
        Ok(company)
    }

    /// Joins the call of a room, or starts it if nobody is in one, and calls `on_update`
    /// with what happens in it from then on. The media is the caller's to see to, with
    /// the keys and the SFU it is told of. Refused where somebody's changed identity holds back
    /// what is sent ([`Error::CallNotBegun`], `held.rs`); a call that is going on when that
    /// happens goes on, without its media key for the devices of the new identity, which is told
    /// ([`CallUpdate::Members`], `unheard`).
    pub async fn join_call(
        &self,
        room_id: &str,
        on_update: Callback<CallUpdate>,
    ) -> Result<CallHandle> {
        self.join_call_in(room_id, None, on_update).await
    }

    /// Calls one person: as [`App::join_call`], but only in an encrypted conversation with just
    /// them (`person_calls.rs`), which is looked at again right before the call is joined;
    /// refused otherwise ([`Error::NotAPersonCall`]). `video`: whether to say that it is a
    /// video call. The camera itself is the caller's to see to.
    pub async fn join_person_call(
        &self,
        room_id: &str,
        user_id: &str,
        video: bool,
        on_update: Callback<CallUpdate>,
    ) -> Result<CallHandle> {
        let person = <&UserId>::try_from(user_id)?;
        let room = self.room(room_id)?;
        self.parental.check_room(&room)?;
        // (Before anything is asked of the call service, too.)
        self.check_person(&room, person).await?;
        self.join_call_in(room_id, Some((person, video)), on_update)
            .await
    }

    // One task that hears all that the call is told, in one place: in parts, they would
    // pass the call, its list and its company back and forth.
    #[allow(clippy::too_many_lines)]
    async fn join_call_in(
        &self,
        room_id: &str,
        person: Option<(&UserId, bool)>,
        on_update: Callback<CallUpdate>,
    ) -> Result<CallHandle> {
        let room = self.room(room_id)?;
        // Parental control: only in a room it allows, while it holds.
        self.parental.check_room(&room)?;
        // Nor where somebody's changed identity holds back what is sent (`held.rs`).
        crate::held::refuse_where_held(&room)
            .await
            .map_err(crate::held::not_begun)?;
        let own = (
            self.client.user_id().map(ToString::to_string),
            self.client.device_id().map(ToString::to_string),
        );
        let mut config = vermiculatum_matrix_sdk::default_config(&room)
            .await
            .map_err(|e| Error::Call(e.to_string()))?;
        config.upkeep.delayed_leave_ms = LEAVE_HELD_MS;
        // The homeserver's SFU (MSC4143), asked for as vermiculatum's `join` asks when it is
        // told of no transports: at `/_matrix/client/v1/rtc/transports` as Matrix 1.20 has it,
        // else at the proposal's unstable route, else in the well-known
        // (`org.matrix.msc4143.rtc_foci`); a route that answers 404, with `M_UNRECOGNIZED` or
        // `M_NOT_FOUND`, is one the homeserver does not have. Not through the SDK's
        // `Client::discover_rtc_transports`. (`a_call_finds_its_sfu_*` in tests/faults.rs,
        // web/e2e/chat.spec.ts.) Asked here, so that one on plain HTTP elsewhere, where the app
        // takes HTTPS only, is refused before anything is asked of it, or our membership names
        // it (`transport.rs`).
        //
        // Meanwhile the homeserver is asked for the identities of those the user has verified: a
        // call taken from the lock screen can be the first this device does after a long time.
        let sfus =
            vermiculatum_matrix_sdk::SdkClient::new(room.client()).ok_or(Error::NotSignedIn)?;
        let (offered, ()) = futures_util::try_join!(
            async {
                sfus.rtc_transports()
                    .await
                    .map_err(crate::transport::call_error)
            },
            async {
                crate::held::ask_and_refuse_where_held(&room)
                    .await
                    .map_err(crate::held::not_begun)
            },
        )?;
        config.transports = crate::transport::call_transports(offered)?;
        let mut company = self.beginning(&room, &mut config).await?;
        if let Some((person, video)) = person {
            config.upkeep.intent = Some(if video { VIDEO } else { AUDIO }.to_owned());
            // Someone may have been invited, or parental control locked, while the homeserver
            // was asked for its SFU.
            self.check_person(&room, person).await?;
            self.parental.check_room(&room)?;
        }
        // Where the homeserver offers no SFU to publish on (the lab Synapse), the call ends
        // here, as it would in vermiculatum: at once (why, in our words: `problem_of`). Not
        // through `join`, which, told of no transports, asks the homeserver for them again
        // (and its call once more), past what was refused above
        // (`a_call_at_a_homeserver_without_an_sfu_ends_at_once_and_asks_for_one_once`).
        if vermiculatum::livekit::select(&config.transports).is_none() {
            return Ok(ended_at_once(
                &vermiculatum_matrix_sdk::CallError::NoTransport,
                on_update,
            ));
        }
        // (Listening before the ring goes out, so that no decline of it is missed.)
        let mut declines = self.ringer.declines.subscribe();
        // Whether this call rings, and rings again after a silence of this device.
        let own_rings = self.ringer.own_rings.clone();
        let mut ringing = (config.notify == Some(Kind::Ring)).then(RingAgain::default);
        // Hands and emoji, from before anyone can see that this device is in the call.
        let (hear, mut to_hear) = mpsc::unbounded_channel();
        let hearing = room
            .client()
            .event_handler_drop_guard(room.add_event_handler({
                let (hear, room, clock) = (hear.clone(), room.clone(), self.clock().clone());
                move |raw: Raw<AnySyncTimelineEvent>| {
                    if let Some(heard) = gestures::heard(&raw, &room, clock.by(&raw)) {
                        let _ = hear.send(heard);
                    }
                    async {}
                }
            }));
        // (An emoji is encrypted as a message is, and can be the first its sender writes in the
        // room: it is read when the key to it has come.)
        let hearing_late = Subscription::spawn(read_late::each(room.client(), {
            let (hear, room_id) = (hear.clone(), room.room_id().to_owned());
            let clock = self.clock().clone();
            move |raw, room| {
                if room.room_id() == room_id
                    && let Some(heard) = gestures::heard(raw, room, clock.by_late(raw))
                {
                    let _ = hear.send(heard);
                }
            }
        }));
        // Every event of the room reaches the call from here on, also while the room is not
        // open: who joins, a decline of the ring (see `FullRooms`).
        let in_full = self.full_rooms.hold(room.room_id()).await;
        // (By the homeserver's clock, as the ring it is compared with.)
        let clock = self.clock().clone();
        let joined_at = clock.now();
        // The keys to the others' media, where there are to be any.
        let mut keys = config
            .keys
            .is_some()
            .then(|| OfACall::new(&self.nudging.nudges));
        // And whom the key to ours is kept from.
        let mut unheard = config.keys.is_some().then(|| Unheard::of(&room));
        let mut call = vermiculatum_matrix_sdk::join(&room, Slot::room_call(), Some(config))
            .await
            .map_err(|e| Error::Call(e.to_string()))?;
        let (asked, mut asking) = mpsc::unbounded_channel();
        let why = Arc::new(OnceLock::new());
        let ended_for = why.clone();
        // Whether the homeserver is out of reach, as syncing tells it (see `Company::reach`).
        let mut syncing = self.sync.state();
        if let Some(company) = company.as_mut() {
            company.reach(&syncing.get());
        }
        let running = Subscription::spawn(async move {
            // For as long as the call goes on here.
            let _in_full = in_full;
            let _hearing = (hearing, hearing_late);
            let mut seen = Seen::default();
            // The list of who is in it as the apps are to be told, while it settles.
            let mut held: Option<Held> = None;
            let mut hearing_declines = true;
            let mut hearing_sync = true;
            let mine = |m: &&Member| {
                Some(&m.user_id) == own.0.as_ref() && Some(&m.device_id) == own.1.as_ref()
            };
            let mut gestures = Gestures::default();
            // What our user wants to say, one after the other; and what goes out now.
            let mut wanting: VecDeque<(Wanted, Option<oneshot::Sender<Result<()>>>)> =
                VecDeque::new();
            let mut saying = FuturesUnordered::new();
            // The hands that were up before: asked for once the call is seen, and again when the
            // homeserver was out of reach.
            let mut asking_hands: Option<Subscription> = None;
            let mut out_of_reach = false;
            let problem = loop {
                if saying.is_empty()
                    && let Some((wanted, answer)) = wanting.pop_front()
                {
                    if let Some(me) = seen.members.iter().find(mine) {
                        saying.push(gestures.steps(wanted, me).run(room.clone(), answer));
                    } else if let Some(answer) = answer {
                        let _ = answer.send(Err(Error::Call(crate::words::t(
                            "Could not send the reaction.",
                        ))));
                    }
                }
                if let Some(now) = gestures.tell(Instant::now()) {
                    // (Who is in the call first: a hand is one of theirs.)
                    pass_on(&mut held, &on_update);
                    on_update(now);
                }
                let shown_for = gestures
                    .next()
                    .map(|goes| goes.saturating_duration_since(Instant::now()));
                let settles_in = held
                    .as_ref()
                    .map(|held| held.until.saturating_duration_since(Instant::now()));
                let look_in = company
                    .as_ref()
                    .map(|company| company.next_look.saturating_duration_since(Instant::now()));
                // Somebody has been in the call: the ring is answered.
                if company.as_ref().is_some_and(|company| company.had) {
                    ringing = None;
                }
                let rings_in = ringing
                    .as_ref()
                    .and_then(RingAgain::decides_at)
                    .map(|at| at.saturating_duration_since(Instant::now()));
                let away_in = seen
                    .waiting
                    .next_look()
                    .map(|at| at.saturating_duration_since(Instant::now()));
                tokio::select! {
                    () = sleep(settles_in.unwrap_or_default()), if settles_in.is_some() => {
                        pass_on(&mut held, &on_update);
                    }
                    () = sleep(look_in.unwrap_or_default()), if look_in.is_some() => {
                        if let Some(company) = company.as_mut()
                            && company.look(&seen.present(), &room).await
                        {
                            tracing::debug!("the other left the call of two: leaving it too");
                            break call.leave().await.err().map(|e| e.to_string());
                        }
                    }
                    () = sleep(away_in.unwrap_or_default()), if away_in.is_some() => {
                        seen.look(&room, &own, company.as_mut(), &mut held).await;
                    }
                    () = sleep(rings_in.unwrap_or_default()), if rings_in.is_some() => {
                        if let Some(ringing) = ringing.as_mut() {
                            // (With anyone else in it there is nobody to ring.)
                            let ours = seen.members.iter().find(mine).filter(|_| seen.members.len() == 1);
                            let last = own_rings.last_in(room.room_id(), joined_at.saturating_sub(RING_CLOCK_SLACK_MS));
                            ringing.decide(&room, ours, last).await;
                        }
                    }
                    () = sleep(shown_for.unwrap_or_default()), if shown_for.is_some() => {}
                    without = async {
                        match unheard.as_mut() {
                            Some(unheard) => unheard.changed().await,
                            None => std::future::pending().await,
                        }
                    } => {
                        seen.without = without;
                        seen.tell(&room, &own, &mut held).await;
                    }
                    Some(heard) = to_hear.recv() => {
                        gestures.hear(heard, Instant::now(), clock.here());
                    }
                    Some((answer, heard, said)) = saying.next(), if !saying.is_empty() => {
                        for heard in heard {
                            gestures.hear(heard, Instant::now(), clock.here());
                        }
                        if let Err(e) = &said {
                            tracing::warn!("could not say it in the call: {e}");
                        }
                        if let Some(answer) = answer {
                            let _ = answer.send(said);
                        }
                    }
                    state = syncing.next(), if hearing_sync => match state {
                        Some(state) => {
                            let offline = matches!(state, State::Offline);
                            if out_of_reach && !offline && asking_hands.is_some() {
                                let others = gestures.others(&seen.members, seen.members.iter().find(mine));
                                asking_hands = Some(Subscription::spawn(gestures::ask(room.clone(), others, hear.clone())));
                            }
                            out_of_reach = offline;
                            if let Some(company) = company.as_mut() {
                                company.reach(&state);
                            }
                        }
                        None => hearing_sync = false,
                    },
                    heard = declines.recv(), if hearing_declines => match heard {
                        Ok(no) => {
                            if no.room_id == room.room_id()
                                && no.sent + RING_CLOCK_SLACK_MS >= joined_at
                            {
                                ringing = None;
                                let name = room
                                    .get_member_no_sync(&no.by)
                                    .await
                                    .ok()
                                    .flatten()
                                    .and_then(|member| member.display_name().map(str::to_owned));
                                // (Who is in the call first: with nobody else in it, the
                                // apps leave.)
                                pass_on(&mut held, &on_update);
                                on_update(CallUpdate::Declined {
                                    user_id: no.by.to_string(),
                                    name,
                                });
                            }
                        }
                        Err(RecvError::Lagged(_)) => {}
                        Err(RecvError::Closed) => hearing_declines = false,
                    },
                    event = call.events().next() => match event {
                        Some(Event::Members(now)) => {
                            seen.change(now, &room, &own, company.as_mut(), &mut held).await;
                            if let (Some(keys), Some(unheard)) = (keys.as_mut(), &unheard) {
                                let others = seen.members.iter().filter(|m| !mine(m));
                                let others: BTreeSet<InCall> = others.map(|m| (m.user_id.clone(), m.device_id.clone())).collect();
                                unheard.members(others.clone());
                                keys.members(others);
                            }
                            gestures.members(&seen.members, Instant::now());
                            let me = seen.members.iter().find(mine);
                            if let (Some(ringing), Some(me)) = (ringing.as_mut(), me) {
                                ringing.ours(me);
                            }
                            let others = gestures.others(&seen.members, me);
                            if asking_hands.is_none() && !others.is_empty() {
                                asking_hands = Some(Subscription::spawn(gestures::ask(room.clone(), others, hear.clone())));
                            }
                            // Our membership was said anew, for someone who joined say: they
                            // are to see that our hand is up.
                            if me.is_some_and(|me| gestures.behind(me))
                                && !wanting.iter().any(|(wanted, _)| *wanted == Wanted::Renew)
                            {
                                wanting.push_back((Wanted::Renew, None));
                            }
                        }
                        Some(event) => {
                            if let (Some(keys), Event::Key(key)) = (&keys, &event) {
                                keys.came((key.user_id.clone(), key.device_id.clone()));
                            }
                            report(event, &mut held, &on_update);
                        }
                        // The stream ends when the call does.
                        None => break call.ended().await.err().map(|e| problem_of(&e)),
                    },
                    wanted = asking.recv() => match wanted {
                        Some(Asked::OwnSfu(answer)) => {
                            let _ = answer.send(own_sfu(&call).await);
                        }
                        Some(Asked::SfuOf(member_id, answer)) => {
                            let found = match seen.members.iter().find(|m: &&Member| m.member_id == member_id) {
                                Some(member) => sfu_of(&call, member, &room).await,
                                None => Ok(None),
                            };
                            let _ = answer.send(found);
                        }
                        Some(Asked::Gesture(wanted, answer)) => wanting.push_back((wanted, Some(answer))),
                        Some(Asked::AtSfu(identities)) => {
                            seen.waiting.at_sfu(identities);
                            seen.look(&room, &own, company.as_mut(), &mut held).await;
                        }
                        // Asked to leave, or the handle was dropped.
                        Some(Asked::Leave) | None => break call.leave().await.err().map(|e| problem_of(&e)),
                    },
                }
            };
            // In words for the user where it is known what happened.
            let problem = problem.map(|told| {
                if told.contains("Permanent") {
                    crate::words::t("The homeserver refused. In this room, not everyone may take part in calls: someone who runs it has to allow that.")
                } else {
                    told
                }
            });
            pass_on(&mut held, &on_update);
            // (Before `asking` goes, as whatever is asked from then on fails with it.)
            if let Some(problem) = &problem {
                let _ = ended_for.set(problem.clone());
            }
            on_update(CallUpdate::Ended { problem });
        });
        Ok(CallHandle {
            asked,
            why,
            _running: running,
        })
    }
}

/// A call that ended before it was joined, with `ended`: told so as a call that ends by
/// itself is, from a task of its own. An app that asks for its SFU as soon as it has the
/// handle (all three do) may get that answer before it gets to what its listener was told:
/// it fails with why the call ended too ([`CallHandle::over`]).
fn ended_at_once(
    ended: &vermiculatum_matrix_sdk::CallError,
    on_update: Callback<CallUpdate>,
) -> CallHandle {
    let problem = problem_of(ended);
    let why = Arc::new(OnceLock::from(problem.clone()));
    let (asked, asking) = mpsc::unbounded_channel::<Asked>();
    let running = Subscription::spawn(async move {
        on_update(CallUpdate::Ended {
            problem: Some(problem),
        });
        drop(asking);
    });
    CallHandle {
        asked,
        why,
        _running: running,
    }
}

/// How to get into the SFU that our own media goes to, as vermiculatum gets in: not one on
/// plain HTTP elsewhere where the app takes HTTPS only, as the token service of our
/// homeserver may name one (`transport.rs`). (What the homeserver offers was looked at as
/// the call was joined.)
async fn own_sfu(call: &vermiculatum_matrix_sdk::Call) -> Result<CallSfu> {
    let access = call.own_sfu().await.map_err(crate::transport::call_error)?;
    crate::transport::check_sfu(&access.url)?;
    Ok(access.into())
}

/// How to get into the SFU that `member`'s media comes from, as vermiculatum gets in: not
/// one on plain HTTP elsewhere where the app takes HTTPS only, as their membership may name
/// one, which is refused before a token for it is asked, or their token service may
/// (`transport.rs`). Refused, it says who, by their name in `room`
/// ([`Error::MemberCallNotSecure`]): the apps show that beside the call, rather than leave
/// them unheard and unseen without a word (as they did until 23 December 2026).
async fn sfu_of(
    call: &vermiculatum_matrix_sdk::Call,
    member: &Member,
    room: &matrix_sdk::Room,
) -> Result<Option<CallSfu>> {
    match reach(call, member).await {
        Err(Error::CallNotSecure) => Err(Error::MemberCallNotSecure(
            name_in(room, &member.user_id).await,
        )),
        found => found,
    }
}

/// The name `user_id` goes by in `room`: their display name there, else the first part of
/// their user ID, as the apps name them where they have no name.
async fn name_in(room: &matrix_sdk::Room, user_id: &str) -> String {
    let Ok(user) = <&matrix_sdk::ruma::UserId>::try_from(user_id) else {
        return user_id.to_owned();
    };
    room.get_member_no_sync(user)
        .await
        .ok()
        .flatten()
        .and_then(|member| member.display_name().map(str::to_owned))
        .unwrap_or_else(|| user.localpart().to_owned())
}

/// [`sfu_of`], with a refusal said of the SFU alone ([`Error::CallNotSecure`]).
async fn reach(call: &vermiculatum_matrix_sdk::Call, member: &Member) -> Result<Option<CallSfu>> {
    let allowed = crate::transport::plain_http_allowed();
    if member
        .transport()
        .is_some_and(|transport| !crate::transport::may_use_transport(transport, allowed))
    {
        return Err(Error::CallNotSecure);
    }
    let Some(access) = call
        .sfu_of(member)
        .await
        .map_err(crate::transport::call_error)?
    else {
        return Ok(None);
    };
    crate::transport::check_sfu(&access.url)?;
    Ok(Some(access.into()))
}

/// What a call ended with, as vermiculatum says it; in our own words where the homeserver
/// offers no SFU to publish on, which vermiculatum says in a developer's ("no `LiveKit`
/// transport to publish on", which the apps showed until 23 December 2026), and the refusal of
/// plain HTTP where that lies beneath (`transport.rs`).
fn problem_of(ended: &vermiculatum_matrix_sdk::CallError) -> String {
    if matches!(ended, vermiculatum_matrix_sdk::CallError::NoTransport) {
        Error::NoCallServer.to_string()
    } else if crate::transport::refused(ended) {
        Error::CallNotSecure.to_string()
    } else {
        ended.to_string()
    }
}

/// Whether the other one of a call of two is in it, as it looks every
/// [`LOOK_FOR_COMPANY_EVERY`].
struct Company {
    /// Only members whose events follow the start of a new outgoing call can answer it.
    waiting: Option<Outgoing>,
    /// Whether someone else was in the call while this device was, or as it joined.
    had: bool,
    /// How many looks in a row found nobody else since.
    gone_for: u8,
    /// When it looks next.
    next_look: Instant,
    /// The one whose ring this call answered, and when they rang, while they have not been
    /// seen in it: they are in it all the same (they rang from it), until a membership of
    /// theirs since then that this device reads says otherwise.
    presumed: Option<(OwnedUserId, u64)>,
    /// Whether this device cannot reach its homeserver now (its sync is offline).
    cut_off: bool,
    /// Until when, after this device reached its homeserver again, the other's absence
    /// does not count ([`BACK_AFTER_AN_OUTAGE`]).
    patient_until: Option<Instant>,
}

impl Company {
    /// The call's own list no longer has the other: the next look is now, not up to a
    /// second later; unless a look found them gone already, which the next follows a whole
    /// look later all the same. Two looks a second apart still end the call: it ends up to
    /// a second sooner, not on less.
    ///
    /// Not sooner on the SFU's word that they left as well ([`CallHandle::at_sfu`]): one whose
    /// connection breaks for a while is gone from the SFU, and their membership ended by their
    /// homeserver (its delayed leave), in the same moment, and they come back to both. While the
    /// SFU has them still, they are not lost at all (`call_away.rs`).
    fn lost(&mut self) {
        self.had = true;
        if self.gone_for == 0 {
            self.next_look = Instant::now();
        }
    }

    /// Syncing is in `state`: offline, the homeserver is out of reach, and when it is
    /// reached again the other is waited for a while ([`BACK_AFTER_AN_OUTAGE`]).
    fn reach(&mut self, state: &State) {
        let cut_off = matches!(state, State::Offline);
        if self.cut_off && !cut_off {
            self.patient_until = Some(Instant::now() + BACK_AFTER_AN_OUTAGE);
        }
        self.cut_off = cut_off;
    }

    /// Whether the other's absence does not count now: the homeserver was out of reach,
    /// and may have ended their membership by their delayed leave, as it did ours.
    fn patient(&self) -> bool {
        self.cut_off
            || self
                .patient_until
                .is_some_and(|until| Instant::now() < until)
    }

    /// Looks whether the other is in the call: in the call's own list of who is in it
    /// (vermiculatum's, and whoever is waited for: `members`), or in the room's, which reads
    /// what the call could not (yet). True once both have said for [`GONE_FOR_LOOKS`] looks
    /// that they are gone, after they were there: the call is to end.
    ///
    /// The one whose ring was answered here is there before they are seen: their membership
    /// may not be readable here yet, where its key has not come (an iPhone that answered from
    /// the lock screen stayed in the call alone when Element X hung up, "Calling phonetest…",
    /// build 1238, 3 December 2026). They are gone once a membership of theirs that this
    /// device reads comes after their ring and does not put them in the call: their leave.
    /// (One it cannot read says nothing: a call sends its membership again, as vermiculatum
    /// does when someone joins, and a leave that cannot be read is not told from that. Where
    /// none of their memberships can ever be read here, the call stays until it is left.)
    async fn look(&mut self, members: &[Member], room: &matrix_sdk::Room) -> bool {
        self.next_look = Instant::now() + LOOK_FOR_COMPANY_EVERY;
        let own = room.own_user_id().as_str();
        let in_room = someone_else_in_call(room).await;
        if let Some(waiting) = &self.waiting {
            if !in_room && waiting.confirmed(room, members.iter()).await != Some(true) {
                return false;
            }
            self.waiting = None;
        }
        if members.iter().any(|m| m.user_id != own) || in_room {
            self.had = true;
            self.gone_for = 0;
            self.presumed = None;
        } else if self.patient() {
            tracing::debug!(
                "the other is not in the call since the homeserver was out of reach: waiting"
            );
            self.gone_for = 0;
        } else if let Some((caller, since)) = &self.presumed {
            if membership_since(room, caller, *since).await == Some(true) {
                tracing::debug!(%caller, "the one whose ring was answered left the call");
                self.presumed = None;
                self.had = true;
                self.gone_for = 1;
            }
        } else if self.had {
            self.gone_for += 1;
        }
        self.had && self.gone_for >= GONE_FOR_LOOKS
    }
}

/// The room history before a new outgoing call. Sliding Sync can replay the previous
/// call's join and leave while opening a room. Both can arrive after this call started.
struct Outgoing {
    start: Option<String>,
}

impl Outgoing {
    // Limit both the dial-time checkpoint and a lookup in the live call.
    const LOOKUP_TIMEOUT: Duration = Duration::from_secs(1);

    async fn starting(room: &matrix_sdk::Room) -> Self {
        let mut options = MessagesOptions::backward();
        options.limit = 1u32.into();
        let start = matrix_sdk::timeout::timeout(room.messages(options), Self::LOOKUP_TIMEOUT)
            .await
            .ok()
            .and_then(std::result::Result::ok)
            .map(|page| page.start);
        Self { start }
    }

    /// Check the exact event IDs in room order. This also handles a real answer and
    /// immediate hang-up from the same user and device as the previous call. An unavailable
    /// history or a capped search cannot prove a departure and must not interrupt media.
    async fn confirmed<'a>(
        &self,
        room: &matrix_sdk::Room,
        members: impl Iterator<Item = &'a Member>,
    ) -> Option<bool> {
        let ids: HashSet<&str> = members
            .filter(|m| m.user_id != room.own_user_id().as_str())
            .map(|m| m.event_id.as_str())
            .collect();
        if ids.is_empty() {
            return Some(false);
        }
        // A state or sticky membership still active in the room store is sufficient.
        // Old timeline events can also be replayed to the call as if they were new.
        if call_members_as_read(room)
            .await
            .unwrap_or_default()
            .iter()
            .any(|active| ids.contains(active.event_id.as_str()))
        {
            return Some(true);
        }
        let start = self.start.as_ref()?;
        matrix_sdk::timeout::timeout(
            async {
                let mut cursor = Some(start.clone());
                for _ in 0..3 {
                    let mut options = MessagesOptions::forward();
                    options.from.clone_from(&cursor);
                    options.limit = 50u32.into();
                    options.filter.not_senders = vec![room.own_user_id().to_owned()];
                    options.filter.types = Some(
                        [
                            vermiculatum::room_state::EVENT_TYPE,
                            vermiculatum::sticky::EVENT_TYPE,
                            vermiculatum::sticky::STABLE_EVENT_TYPE,
                            "m.room.encrypted",
                        ]
                        .map(str::to_owned)
                        .to_vec(),
                    );
                    let page = room.messages(options).await.ok()?;
                    if page
                        .chunk
                        .iter()
                        .filter_map(|event| {
                            event.raw().get_field::<String>("event_id").ok().flatten()
                        })
                        .any(|id| ids.contains(id.as_str()))
                    {
                        return Some(true);
                    }
                    if page.end.is_none() || page.end == cursor {
                        return Some(false);
                    }
                    cursor = page.end;
                }
                None
            },
            Self::LOOKUP_TIMEOUT,
        )
        .await
        .ok()
        .flatten()
    }
}

/// Whom joining the call of `room` tells, and whether it is a call of two, which ends when
/// the other leaves.
///
/// Whoever starts a call says so to the room: a conversation of two is rung, as a phone is,
/// and a larger room is told, as of a message. (Whoever is rung hears of it in `rings.rs`.)
/// Nobody is told of a call that was already going. vermiculatum sees to that by who it
/// finds in the call, which leaves out a membership it cannot read (yet): an iPhone that
/// answered a ring from Element X rang it back when it hung up (build 1172, 2 December
/// 2026). So also not where the room shows someone else in its call, as the ring that is
/// being answered does (`rings.rs`); and never where the call answers a ring (`answering`),
/// whatever the room shows yet: an iPhone that answered from the ring's notification
/// joined before its sync had Element X in the call, rang it, and Element X rang as soon as
/// it had hung up, the ring still good (build 1238, 3 December 2026).
///
/// A conversation of two is called as a phone is, and hung up as one: when the other
/// leaves, the call is over here too, as in Element X; where the call answered their ring,
/// also when nothing of them could be read in it. So is a call that rang, or answered a
/// ring, in a room of two that is no conversation of two here: a ring is a phone call
/// whatever the room is called (vermiculatum rings in any room of two). An iPhone in such a
/// room (made as a room, and joined without the app's marking it) stayed in the call alone,
/// "Calling …", half a minute after the one who called had hung up (a test on the phone, 3
/// December 2026). Only a call joined there without a ring, beside someone already in it,
/// leaves whoever stays in the call, as in a larger room.
async fn beginning(
    room: &matrix_sdk::Room,
    answering: Option<&Rung>,
) -> (Option<Kind>, Option<Company>) {
    let two = room.active_members_count() <= 2;
    let going = someone_else_in_call(room).await;
    let notify = (!going && answering.is_none()).then_some(if two {
        Kind::Ring
    } else {
        Kind::Notification
    });
    let direct = room.is_direct().await.unwrap_or(false);
    let phoned = answering.is_some() || notify == Some(Kind::Ring);
    let waiting = if notify == Some(Kind::Ring) {
        Some(Outgoing::starting(room).await)
    } else {
        None
    };
    let company = (two && (direct || phoned)).then(|| Company {
        waiting,
        had: going,
        gone_for: 0,
        next_look: Instant::now() + LOOK_FOR_COMPANY_EVERY,
        presumed: answering.filter(|_| !going).and_then(|rung| {
            let clock = crate::clock::of(&room.client());
            Some((
                rung.caller.clone()?,
                rung.sent.unwrap_or_else(|| clock.now()),
            ))
        }),
        cut_off: false,
        patient_until: None,
    });
    (notify, company)
}

/// The ring `rung` with who rang and when, as the ring's event says where they are not
/// known here yet (one answered from its notification before this device heard it).
async fn who_rang(room: &matrix_sdk::Room, mut rung: Rung) -> Rung {
    let clock = crate::clock::of(&room.client());
    let fetched =
        matrix_sdk::timeout::timeout(room.event(&rung.event_id, None), Duration::from_secs(3))
            .await;
    if let Ok(Ok(event)) = fetched
        && let Some(heard) = heard_of(
            event.raw(),
            room.own_user_id(),
            in_two(room),
            clock.by(event.raw()),
        )
        && heard.event_id == rung.event_id
        && rung
            .caller
            .as_ref()
            .is_none_or(|caller| caller == &heard.caller)
    {
        if clock.here() < heard.until {
            rung.membership = heard.membership;
        }
        rung.caller.get_or_insert(heard.caller);
        rung.sent.get_or_insert(heard.sent);
        rung.video = rung.video.or(heard.video);
    }
    rung
}

/// Whether the room shows someone else than the user in its call.
async fn someone_else_in_call(room: &matrix_sdk::Room) -> bool {
    let own = room.own_user_id().as_str();
    in_call(room)
        .await
        .iter()
        .any(|person| person.user_id != own)
}

/// A list of who is in the call that waits for [`MEMBERS_SETTLE`] before it goes to the
/// apps, with who left it last and who hears nothing, and when it goes.
struct Held {
    members: Vec<CallMember>,
    away: Vec<CallAway>,
    left: Option<CallLeaver>,
    unheard: Vec<Person>,
    until: Instant,
}

/// Tells the apps the list of who is in the call that waits, if one does.
fn pass_on(held: &mut Option<Held>, on_update: &Callback<CallUpdate>) {
    if let Some(held) = held.take() {
        on_update(CallUpdate::Members {
            members: held.members,
            away: held.away,
            left: held.left,
            unheard: held.unheard,
        });
    }
}

/// Who is in the call, as its own list last had them (the SFU of a member is looked up in
/// the newest), and who of the others left it last, of those who were in it with this
/// device.
#[derive(Default)]
struct Seen {
    members: Vec<Member>,
    /// Who else is in it for the apps, though not in that list: their membership is away, and
    /// the SFU has them still.
    waiting: Waiting,
    left: Option<CallLeaver>,
    /// The devices our media key is kept from.
    without: BTreeSet<InCall>,
}

impl Seen {
    /// Everybody in the call, whoever is waited for among them.
    fn present(&self) -> Vec<Member> {
        self.waiting.with(&self.members)
    }

    /// The call's list is `now`: who left it is noted, unless they are waited for, and the
    /// apps are to be told ([`Self::changed`]).
    async fn change(
        &mut self,
        mut now: Vec<Member>,
        room: &matrix_sdk::Room,
        own: &(Option<String>, Option<String>),
        mut company: Option<&mut Company>,
        held: &mut Option<Held>,
    ) {
        let own_user = own.0.as_deref().unwrap_or_default();
        if let Some(company) = company.as_deref_mut()
            && let Some(waiting) = &mut company.waiting
        {
            match waiting.confirmed(room, now.iter()).await {
                Some(true) => company.waiting = None,
                Some(false) => now.retain(|member| member.user_id == own_user),
                None => {} // Media remains usable while the room history is unavailable.
            }
        }
        let before = self.present();
        self.waiting
            .change(&self.members, &now, own_user, room)
            .await;
        self.members = now;
        self.changed(&before, room, own, company, held).await;
    }

    /// Looks whether whoever is waited for is to be waited for still.
    async fn look(
        &mut self,
        room: &matrix_sdk::Room,
        own: &(Option<String>, Option<String>),
        company: Option<&mut Company>,
        held: &mut Option<Held>,
    ) {
        let before = self.present();
        if self.waiting.look(room).await {
            self.changed(&before, room, own, company, held).await;
        }
    }

    /// Who is in the call is no longer `before`: who left it is noted, the other one of a call
    /// of two gone from it is looked for again at once ([`Company::lost`]), and the list waits
    /// to go to the apps ([`hold`]).
    async fn changed(
        &mut self,
        before: &[Member],
        room: &matrix_sdk::Room,
        own: &(Option<String>, Option<String>),
        company: Option<&mut Company>,
        held: &mut Option<Held>,
    ) {
        let own_user = own.0.as_deref().unwrap_or_default();
        let now = self.present();
        let confirmed = company
            .as_ref()
            .is_none_or(|company| company.waiting.is_none());
        if let Some(gone) = gone_from(before, &now, own_user).filter(|_| confirmed) {
            let name = room
                .get_member_no_sync(&gone)
                .await
                .ok()
                .flatten()
                .and_then(|member| member.display_name().map(str::to_owned));
            self.left = Some(CallLeaver {
                user_id: gone.to_string(),
                name,
            });
        }
        if let Some(company) = company
            && confirmed
            && before.iter().any(|m| m.user_id != own_user)
            && !now.iter().any(|m| m.user_id != own_user)
        {
            company.lost();
        }
        self.tell(room, own, held).await;
    }

    /// The list, as it is now, waits to go to the apps ([`hold`]).
    async fn tell(
        &self,
        room: &matrix_sdk::Room,
        own: &(Option<String>, Option<String>),
        held: &mut Option<Held>,
    ) {
        let now = self.present();
        let unheard = call_unheard::people(room, &now, &self.without).await;
        let left = self.left.clone();
        hold(&now, self.waiting.said(), own, left, unheard, held);
    }
}

/// Someone (not the user) who is in the call's list `before` and not in it `now`: of
/// several, the one who came last.
fn gone_from(before: &[Member], now: &[Member], own_user: &str) -> Option<OwnedUserId> {
    before
        .iter()
        .rev()
        .filter(|m| m.user_id != own_user && !now.iter().any(|n| n.user_id == m.user_id))
        .find_map(|m| OwnedUserId::try_from(m.user_id.as_str()).ok())
}

/// The list of who is in the call `now`, as the apps are to be told once it has settled.
fn hold(
    now: &[Member],
    away: Vec<CallAway>,
    own: &(Option<String>, Option<String>),
    left: Option<CallLeaver>,
    unheard: Vec<Person>,
    held: &mut Option<Held>,
) {
    let told = now
        .iter()
        .map(|m| CallMember {
            user_id: m.user_id.clone(),
            device_id: m.device_id.clone(),
            member_id: m.member_id.clone(),
            own: Some(&m.user_id) == own.0.as_ref() && Some(&m.device_id) == own.1.as_ref(),
            identities: vermiculatum::livekit::identities(
                &m.transports,
                &m.user_id,
                &m.device_id,
                &m.member_id,
            ),
        })
        .collect();
    // It waits for a newer one to take its place, which does not wait longer: lists that
    // keep coming go out every `MEMBERS_SETTLE` all the same.
    let until = held
        .take()
        .map_or_else(|| Instant::now() + MEMBERS_SETTLE, |held| held.until);
    *held = Some(Held {
        members: told,
        away,
        left,
        unheard,
        until,
    });
}

/// Passes on what vermiculatum reports, in our own words: all but who is in the call
/// (`hold`).
fn report(event: Event, held: &mut Option<Held>, on_update: &Callback<CallUpdate>) {
    match event {
        Event::Status(status) => {
            // (In the order vermiculatum told the two.)
            pass_on(held, on_update);
            on_update(CallUpdate::Status {
                status: match status {
                    Status::Joining => CallStatus::Joining,
                    Status::Joined => CallStatus::Joined,
                    Status::Disconnected => CallStatus::Disconnected,
                    Status::Leaving => CallStatus::Leaving,
                    Status::Left => CallStatus::Left,
                    Status::Failed(_) => CallStatus::Failed,
                },
            });
        }
        // A key does not wait for the list, nor does it take the list along: the apps keep
        // keys by the identities they are for, whoever they know to be in the call, and a
        // new key of our own, for whoever joined, can come between the two lists of one
        // answer.
        Event::Key(key) => on_update(CallUpdate::Key {
            key: CallKey {
                user_id: key.user_id,
                device_id: key.device_id,
                identities: key.livekit_identities,
                index: key.index,
                key: key.key,
                own: key.own,
            },
        }),
        // A slot that closed ends the call by itself, which is told when it has; and
        // what vermiculatum comes to report later is not ours to pass on unseen.
        _ => {}
    }
}

#[cfg(test)]
#[path = "calls_replay_tests.rs"]
mod replay_tests;
