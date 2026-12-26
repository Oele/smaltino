//! Verifying by a QR code that one device shows and the other scans, or by comparing emoji on
//! both screens: a device of the same account, or another person from one of their devices.
//!
//! Emoji only protect somebody who really compares them; a scanned code cannot be waved
//! through. So where one side can scan what the other shows, both get that choice, with the
//! emoji a step away; where neither can (two browsers, or an app that has emoji only), the
//! emoji begin by themselves.
//!
//! One flow at a time. The stages are reported as snapshots; the SDK does the cryptography
//! and, once a flow has succeeded, hands a new device the account's secrets, or signs the
//! other person's identity. A request to another person travels in the direct chat with
//! them; one between devices of the account goes to the devices directly.

use std::{
    collections::{BTreeMap, VecDeque},
    pin::pin,
    sync::{
        Arc, Mutex, PoisonError, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use futures_util::{
    StreamExt,
    future::{Either, select},
    pin_mut, stream,
};
use matrix_sdk::{
    Client, Room,
    encryption::verification::{
        CancelInfo, QrVerification, QrVerificationData, QrVerificationState, SasState,
        SasVerification, ScanError, Verification as Begun, VerificationRequest,
        VerificationRequestState,
    },
    event_cache::RedecryptorReport,
    ruma::{
        DeviceId, EventId, MilliSecondsSinceUnixEpoch, OwnedDeviceId, OwnedUserId, RoomId,
        TransactionId, UserId,
        api::client::to_device::send_event_to_device,
        events::{
            AnySyncMessageLikeEvent, AnySyncTimelineEvent, AnyToDeviceEventContent,
            SyncMessageLikeEvent, ToDeviceEvent,
            key::verification::{
                VerificationMethod,
                cancel::{CancelCode, KeyVerificationCancelEventContent},
                request::ToDeviceKeyVerificationRequestEvent,
                start::{StartMethod, ToDeviceKeyVerificationStartEvent},
            },
            macros::EventContent,
            relation::Reference,
            room::message::{
                KeyVerificationRequestEventContent, MessageType, OriginalSyncRoomMessageEvent,
            },
        },
        serde::Raw,
        time::Instant,
        to_device::DeviceIdOrAllDevices,
    },
    sleep::sleep,
};
use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, watch};

use crate::{
    App, Callback, Error, Result, Subscription,
    full_rooms::{FullRooms, HeldRoom},
    pause::Pausing,
    session_end::SessionEnd,
};

/// One of the seven pictures both devices show.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VerificationEmoji {
    pub symbol: String,
    /// Its English name, such as "Dog".
    pub description: String,
}

/// The code of a verification under way, for the other device to scan: the bytes a QR code
/// holds (byte mode). There is a secret in it, which proves to this device that the other
/// one has scanned it; so it is shown on the screen and written nowhere, and prints as
/// nothing.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct VerificationCode(pub Vec<u8>);

#[cfg(feature = "uniffi")]
uniffi::custom_newtype!(VerificationCode, Vec<u8>);

impl std::fmt::Debug for VerificationCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("VerificationCode(..)")
    }
}

/// Where a verification stands. `is_self` tells a flow between two devices of this
/// account from one with another person, named by `user_id`.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub enum Verification {
    /// Nothing is going on.
    #[default]
    Idle,
    /// Someone asks this device to verify: another device of this account, or another
    /// person from one of their devices.
    Requested {
        user_id: String,
        /// The person's name, when the request is from someone else.
        user_name: Option<String>,
        is_self: bool,
        device_id: String,
        device_name: Option<String>,
    },
    /// This device asked; the other side has yet to accept.
    Waiting {
        user_id: String,
        user_name: Option<String>,
        is_self: bool,
    },
    /// Both devices agreed, and one of them can scan a code that the other shows. Nothing
    /// begins until one of the two does, or the user of either chooses the emoji
    /// ([`App::compare_emoji_instead`]).
    Choosing {
        /// The code to show here; `None` when the other device cannot scan one.
        code: Option<VerificationCode>,
        /// Whether this device can scan the code the other one shows
        /// ([`App::scan_verification_code`]).
        can_scan: bool,
    },
    /// This device scanned the other's code, and it is right: "it worked". The user of the
    /// other device is asked whether this one says so.
    WeScanned,
    /// The other device says it has scanned the code shown here. Does it say that it
    /// worked? Only the user can tell: [`App::confirm_code_scanned`] or
    /// [`App::deny_code_scanned`].
    TheyScanned,
    /// The user said here that the other device says it worked; that device has yet to
    /// hear it and end the verification.
    Finishing,
    /// Both devices agreed and are working out what to show.
    Starting,
    /// Both devices show the same pictures if nobody is in between. Without emoji support
    /// on the other side, `numbers` holds three numbers to compare instead.
    Comparing {
        emoji: Vec<VerificationEmoji>,
        numbers: Vec<u16>,
    },
    /// The user said here that they match; the other device has yet to hear the same.
    Confirmed,
    Done,
    Cancelled {
        /// Why, in the user's words and without a full stop; empty where someone simply
        /// called it off, which there is no more to say about.
        reason: String,
        by_us: bool,
    },
}

impl Verification {
    /// Waiting for another device of this account.
    pub(crate) fn self_waiting(client: &Client) -> Self {
        Self::Waiting {
            user_id: client.user_id().map_or_default(ToString::to_string),
            user_name: None,
            is_self: true,
        }
    }

    fn cancelled(info: &CancelInfo) -> Self {
        Self::Cancelled {
            reason: why(info.cancel_code()),
            by_us: info.cancelled_by_us(),
        }
    }

    /// The end of a verification that both devices took another way at once.
    fn collided() -> Self {
        Self::Cancelled {
            // (What the user is told when both devices began the comparison in the same
            // instant and the SDK gave up both beginnings; or when one began it as the
            // other scanned a code.)
            reason: crate::words::t("Both devices began comparing at the same moment. Ask again"),
            by_us: false,
        }
    }
}

/// Whether a code or a comparison of `request` that ended so was ended by the SDK, because the
/// other device began something in the same instant: by this device, with the request left as
/// it is. The other device's end of it, and what is refused here, end the request too, which
/// says why; what follows a request can hear of that end before it hears of the beginning.
fn given_up_by_the_sdk(request: &VerificationRequest, info: &CancelInfo) -> bool {
    !request.is_cancelled() && info.cancelled_by_us() && *info.cancel_code() == CancelCode::User
}

/// What a QR code is for, by how it begins: both kinds that these apps show and scan are
/// told apart here, for each to say what the other is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CodeFor {
    /// Verifying a device or a person: this module.
    Verifying,
    /// Signing in on a new device: `qrlogin.rs`.
    SigningIn,
    /// Neither: any other QR code.
    SomethingElse,
}

impl CodeFor {
    pub(crate) fn of(code: &[u8]) -> Self {
        // (Matrix's codes of version 2: the mode says what for. Verifying has 0 to 2, and
        // MSC4108, the older kind of signing in, 3 and 4. MSC4388's have a beginning of
        // their own.)
        match code {
            [b'M', b'A', b'T', b'R', b'I', b'X', 2, 0..=2, ..] => Self::Verifying,
            [b'M', b'A', b'T', b'R', b'I', b'X', 2, 3..=4, ..] => Self::SigningIn,
            code if code.starts_with(b"IO_ELEMENT_MSC4388") => Self::SigningIn,
            _ => Self::SomethingElse,
        }
    }
}

/// Why a verification ended, by the code that the one that ended it gave.
fn why(code: &CancelCode) -> String {
    match code {
        CancelCode::User => String::new(),
        // (The emoji differ, or what was promised of them; the keys in a code do, or its secret.)
        CancelCode::MismatchedSas | CancelCode::MismatchedCommitment | CancelCode::KeyMismatch => {
            mismatch()
        }
        CancelCode::UserMismatch => other_account(),
        CancelCode::Timeout => crate::words::t("It took too long. Ask again"),
        CancelCode::Accepted => crate::words::t("Another device has answered"),
        CancelCode::UnknownMethod => {
            crate::words::t("The two devices know no way to verify in common")
        }
        _ => crate::words::t("Something went wrong between the two devices. Ask again"),
    }
}

/// What the two devices have differs: the emoji, or the keys in a code.
fn mismatch() -> String {
    crate::words::t("The two do not match: someone may be in between")
}

/// A code was scanned that the device of another account showed.
fn other_account() -> String {
    crate::words::t("That code belongs to another account")
}

/// The type of the to-device event this device sends itself in `nudge`.
const NUDGE_EVENT_TYPE: &str = "net.oele.smaltino.nudge";

/// That event as it comes back: it says nothing.
#[derive(Clone, Debug, Deserialize, Serialize, EventContent)]
#[ruma_event(type = "net.oele.smaltino.nudge", kind = ToDevice)]
struct NudgeEventContent {}

/// How long [`Verifier::nudge_through`] waits for a nudge to come back.
const NUDGE_BACK: Duration = Duration::from_secs(2);

/// The code of a cancellation that says: a message of this verification could not be read
/// when it arrived, so the verification cannot go on. Whoever asked should ask again, and a
/// smaltino that asked does so by itself (see [`Verifier::read_late`]).
const UNREAD: &str = "net.oele.smaltino.unread";

/// The same in words, for the cancellation (the user is told it in their own language).
const UNREAD_REASON: &str = "A message of the verification could not be read when it arrived";

/// How long after the first time the server is asked again for the keys of someone whose
/// request waits for them, when it did not have them; each time after that twice as long, up to
/// [`ASK_FOR_KEYS_AT_LAST`].
const ASK_FOR_KEYS_AGAIN: Duration = Duration::from_secs(1);
const ASK_FOR_KEYS_AT_LAST: Duration = Duration::from_mins(1);

/// How long after the last time at least, where they send another request meanwhile: that is a
/// reason not to wait for a minute, but not one to ask as often as somebody likes.
const ASK_FOR_KEYS_FOR_ANOTHER: Duration = Duration::from_secs(5);

/// Of how many people requests wait at most: as many as the SDK keeps (vendor/README.md).
const WHO_ASK_AT_MOST: usize = 32;

/// How often a verification with a person is asked for again without the user doing it.
const ASK_AGAIN: u32 = 2;

/// How long the device that asked waits for the other device to begin the comparison
/// before it begins it itself: such a beginning comes right behind the acceptance, if it
/// comes at all.
const THEIR_START_FIRST: Duration = Duration::from_secs(1);

/// How long the user's "accept" also holds for the request that takes the place of one
/// that could not go on.
const ANSWER_HOLDS: Duration = Duration::from_secs(30);

/// How many flows that have ended here are remembered (see [`Verifier::over`]), and how many of
/// those with one person: somebody who has many end is not to have the others forgotten.
const REMEMBERED: usize = 32;
const REMEMBERED_OF_ONE: usize = 8;

/// How long the screen is left empty between a verification and the request that waited for it:
/// what showed the one has gone by then, and does not turn into the other under the finger that
/// closed it.
const BEFORE_THE_NEXT: Duration = Duration::from_millis(500);

/// How long a request to verify stands, counted from when it was sent: the ten minutes
/// of the Matrix specification. An older one that becomes readable is history.
const REQUEST_STANDS: Duration = Duration::from_secs(600);

fn now() -> u64 {
    MilliSecondsSinceUnixEpoch::now().0.into()
}

/// Makes the SDK send what its crypto machine has queued. A verification message that
/// answers one received in a room (the key after an accept, the done after a mac) is
/// queued for the next request of the encryption sync, and the SDK sends that request
/// only once the current long poll has returned: up to 30 seconds later, at every step.
/// A to-device event to this very device returns that poll at once. (matrix-sdk 0.20 sends
/// what an answer of the encryption sync makes due right after it, #6753, but a room's
/// messages come with the room list's sync, whose answers send nothing: without this, a
/// verification with another person stayed at its start in the lab, 2026-12-01.)
async fn nudge(client: &Client) {
    let (Some(user), Some(device)) = (client.user_id(), client.device_id()) else {
        return;
    };
    let content = Raw::<AnyToDeviceEventContent>::from_json(
        serde_json::value::to_raw_value(&serde_json::json!({})).expect("an empty object"),
    );
    let mut messages = send_event_to_device::v3::Messages::new();
    messages.insert(
        user.to_owned(),
        BTreeMap::from([(DeviceIdOrAllDevices::DeviceId(device.to_owned()), content)]),
    );
    let request = send_event_to_device::v3::Request::new_raw(
        NUDGE_EVENT_TYPE.into(),
        TransactionId::new(),
        messages,
    );
    if let Err(e) = client.send(request).await {
        tracing::warn!("could not nudge the encryption sync: {e}");
    }
}

/// Asks the server for the keys of a person who was just verified, until they say so here too: the
/// signature that this device puts under them is known to it only once the server gives it back.
/// The SDK asks by itself for those it shares an encrypted room with; someone else was still to be
/// verified in all that is shown of them, for good (seen on 26 December 2026, in a conversation
/// without encryption). Who is verified is also who the user knows from then on: said of them later
/// that they are no longer verified, it can be told whether their identity changed since, or the
/// user's own ([`crate::IdentityChange::own_is_new`]).
async fn seen_verified(client: &Client, user: &UserId) {
    let encryption = client.encryption();
    // (The signature itself goes out a moment after the verification is done.)
    for wait in [500, 1_000, 2_000, 5_000, 10_000] {
        sleep(Duration::from_millis(wait)).await;
        match encryption.get_user_identity(user).await {
            Ok(Some(identity)) if identity.is_verified() => {
                if let Err(e) = identity.pin().await {
                    tracing::warn!("could not take note of the identity of {user}: {e}");
                }
                return;
            }
            _ => {}
        }
        if let Err(e) = encryption.request_user_identity(user).await {
            tracing::debug!("could not ask for the keys of {user}, just verified: {e}");
        }
    }
}

/// Tells the other side, in the room, that the flow `flow_id` cannot go on here because a
/// message of it could not be read when it arrived.
async fn say_unread(room: &Room, flow_id: &EventId) {
    let content = KeyVerificationCancelEventContent::new(
        UNREAD_REASON.to_owned(),
        CancelCode::from(UNREAD),
        Reference::new(flow_id.to_owned()),
    );
    if let Err(e) = room.send(content).await {
        tracing::warn!("could not say that a verification message was unreadable: {e}");
    }
}

/// Fetches the room's members if that is still to be done. The SDK starts a new room key
/// whenever it has loaded the full list, and the message after that is the kind that can
/// arrive before its key (see [`Verifier::read_late`]): better now than in the middle of
/// comparing.
async fn settle_members(room: &Room) {
    if !room.are_members_synced()
        && let Err(e) = room.sync_members().await
    {
        tracing::warn!("could not fetch the members of {}: {e}", room.room_id());
    }
}

#[derive(Default)]
struct Flow {
    request: Option<VerificationRequest>,
    /// The device that asked, when the request came in from another device.
    asked_by: Option<OwnedDeviceId>,
    sas: Option<SasVerification>,
    /// The code shown here, or the other device's once it has been scanned here.
    qr: Option<QrVerification>,
    /// The tasks following the request and the comparison; dropping them stops them.
    watchers: Vec<Subscription>,
    /// Whether the user accepted the request here.
    accepted: bool,
    /// Whether this device called the flow off over a message it could read only late.
    called_off: bool,
    /// Whether what follows a flow that could not go on has been set in motion: asking
    /// again, or waiting to be asked again. Once for each flow (see `after_unread`).
    restarting: bool,
    /// How the other side ended this flow, when their saying so could be read only late:
    /// the SDK is then told to end it too, and this is what to show for it.
    told: Option<Verification>,
}

/// Whether a code can take the place of the emoji in a flow (see [`Verifier::offer_code`]).
enum Offer {
    /// It can, and the choice is on screen.
    Made,
    /// The two sides cannot scan each other's codes.
    Impossible,
    /// The other device could scan a code of ours, and there is none to show it.
    NoCode,
    /// The flow is past that: over, or already comparing.
    Late,
}

/// What carries over from a flow that could not go on to the one that takes its place.
#[derive(Default)]
struct Again {
    /// How often this device asked again by itself since the user asked.
    asked: u32,
    /// The person whose request the user accepted, and until when (in milliseconds since
    /// the Unix epoch) that answer also holds for a request of theirs that replaces it.
    accepted: Option<(OwnedUserId, u64)>,
}

/// A request that waits: from a device that is not known here yet ([`Verifier::learn_who_asks`]),
/// or for the end of another verification ([`Verifier::keep_for_later`]).
struct Early {
    from: OwnedDeviceId,
    flow_id: String,
    user_name: Option<String>,
    /// The room it was made in, delivered in full while it waits (see [`FullRooms`]): what is
    /// said of it meanwhile is not to be missed.
    room: Option<HeldRoom>,
}

/// Somebody whose requests wait, one of each of their devices at most, the latest last.
struct WhoAsks {
    requests: Vec<Early>,
    /// Has the task that asks for their keys look at the requests now.
    look: Arc<Notify>,
}

/// When somebody's keys were last asked for, and how long after that they may be again.
struct KeysAsked {
    last: Instant,
    wait: Duration,
}

pub(crate) struct Verifier {
    client: Client,
    /// Keeps the room of a verification with a person delivered in full.
    full_rooms: Arc<FullRooms>,
    pausing: Arc<Pausing>,
    /// How the server ended this device's session, once it has.
    ended: watch::Receiver<Option<SessionEnd>>,
    stage: watch::Sender<Verification>,
    flow: Mutex<Flow>,
    again: Mutex<Again>,
    /// Held while a message of ours is being sent, so that no nudge flushes a queued
    /// answer meanwhile (see `Verifier::nudge`).
    sending: tokio::sync::Mutex<()>,
    /// Who asks to verify from a device that is not known here yet; the keys of each are
    /// being asked for (see [`Self::learn_who_asks`]).
    early: Mutex<BTreeMap<OwnedUserId, WhoAsks>>,
    /// Who asked to verify while another verification was on screen, whoever came first in front.
    /// One request of each at most: the SDK allows one with someone at a time.
    later: Mutex<VecDeque<(OwnedUserId, Early)>>,
    /// Whose keys were asked for within the last minute. Kept beyond the requests: another
    /// one is not to begin it all anew.
    keys_asked: Mutex<BTreeMap<OwnedUserId, KeysAsked>>,
    /// The tasks that watch for verification messages that could be read only late, and for
    /// the devices of who is among `early`.
    watching: Mutex<Vec<Subscription>>,
    /// How many nudges have come back (see [`Self::nudge_through`]).
    nudges: watch::Sender<u64>,
    /// The flows that have ended here, the latest ones, by the ID of their request. A sync
    /// can bring the messages of a room a second time, when the room is opened for one,
    /// and the SDK makes a new request of a request it sees again, whatever became of the
    /// first: declined or done, it would be on screen once more. (Our copy of the SDK knows
    /// by itself which of its requests ended; this also knows those it has let go of long
    /// ago, and which end is dealt with.)
    over: Mutex<VecDeque<(OwnedUserId, String)>>,
    /// Whether this device can scan a code: it has a camera, as far as the app knows.
    scans: AtomicBool,
}

/// Whether what `sender` says in `room` can be about `request`: it is with them, and there.
/// Others in the room can name it as well, and so can anybody in another room.
fn is_theirs(request: &VerificationRequest, room: &RoomId, sender: &UserId) -> bool {
    request.other_user_id() == sender && request.room_id() == Some(room)
}

/// Whether `message` is a request to verify.
fn asks(message: &AnySyncMessageLikeEvent) -> bool {
    matches!(
        message,
        AnySyncMessageLikeEvent::RoomMessage(SyncMessageLikeEvent::Original(said))
            if matches!(said.content.msgtype, MessageType::VerificationRequest(_))
    )
}

impl Verifier {
    // In the browser nothing here is `Send`, and nothing needs to be: there is one thread.
    // `Arc` is kept there too, so that both targets run the same code.
    #[allow(clippy::arc_with_non_send_sync)]
    pub(crate) fn new(
        client: &Client,
        full_rooms: Arc<FullRooms>,
        pausing: &Arc<Pausing>,
        ended: watch::Receiver<Option<SessionEnd>>,
    ) -> Arc<Self> {
        let verifier = Arc::new(Self {
            client: client.clone(),
            full_rooms,
            pausing: pausing.clone(),
            ended,
            stage: watch::Sender::new(Verification::Idle),
            flow: Mutex::default(),
            again: Mutex::default(),
            sending: tokio::sync::Mutex::new(()),
            early: Mutex::default(),
            later: Mutex::default(),
            keys_asked: Mutex::default(),
            watching: Mutex::default(),
            nudges: watch::Sender::new(0),
            over: Mutex::default(),
            scans: AtomicBool::new(false),
        });
        let weak = Arc::downgrade(&verifier);
        client.add_event_handler(move |_: ToDeviceEvent<NudgeEventContent>| {
            let weak = weak.clone();
            async move {
                if let Some(verifier) = weak.upgrade() {
                    verifier.nudges.send_modify(|seen| *seen += 1);
                }
            }
        });
        *verifier
            .watching
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = vec![
            Subscription::spawn(Self::watch_late(Arc::downgrade(&verifier), client.clone())),
            Subscription::spawn(Self::watch_devices(
                Arc::downgrade(&verifier),
                client.clone(),
            )),
        ];
        // The client keeps its event handlers, so the handler must not keep the client.
        let weak = Arc::downgrade(&verifier);
        client.add_event_handler(move |event: ToDeviceKeyVerificationRequestEvent| {
            let weak = weak.clone();
            async move {
                if let Some(verifier) = weak.upgrade() {
                    let flow_id = event.content.transaction_id.as_str();
                    let from = &event.content.from_device;
                    verifier
                        .incoming(&event.sender, from, flow_id, None, None)
                        .await;
                }
            }
        });
        // A beginning of a comparison with no request behind it, or one that the SDK leaves
        // unanswered.
        let weak = Arc::downgrade(&verifier);
        client.add_event_handler(move |event: ToDeviceKeyVerificationStartEvent| {
            let weak = weak.clone();
            async move {
                if let Some(verifier) = weak.upgrade() {
                    verifier.hear_start(&event).await;
                }
            }
        });
        // Another person asks in the direct chat; the request is a message there.
        let weak = Arc::downgrade(&verifier);
        client.add_event_handler(move |event: OriginalSyncRoomMessageEvent, room: Room| {
            let weak = weak.clone();
            async move {
                let MessageType::VerificationRequest(content) = &event.content.msgtype else {
                    return;
                };
                let Some(verifier) = weak.upgrade() else {
                    return;
                };
                verifier
                    .incoming_in_room(&room, &event.sender, &event.event_id, content)
                    .await;
            }
        });
        // Every verification message that arrives in the room of the flow may have an
        // answer queued, which only goes out with the encryption sync's next request
        // (see `nudge`); the SDK has processed the message by the time this runs.
        let weak = Arc::downgrade(&verifier);
        client.add_event_handler(move |event: AnySyncMessageLikeEvent, room: Room| {
            let weak = weak.clone();
            async move {
                if !event.event_type().to_string().starts_with("m.key.verification.")
                    || event.sender() == room.own_user_id()
                {
                    return;
                }
                let Some(verifier) = weak.upgrade() else { return };
                verifier.hear_reason(&room, &event);
                verifier.hear_start_in_room(&event).await;
                let in_this_room = verifier
                    .flow()
                    .request
                    .as_ref()
                    .is_some_and(|request| request.room_id() == Some(room.room_id()));
                // Also when the flow is over by now: the message that ended it here can have
                // come in one sync answer with the one before it, and what this side
                // answers to that one (its own `done`, after the other's MAC) is still
                // queued. The other side waits for it.
                if in_this_room {
                    tracing::debug!(event_type = %event.event_type(), "nudging after a verification message");
                    verifier.nudge().await;
                }
            }
        });
        verifier
    }

    /// Takes a cancellation that says "could not be read" for the reason it is, also when
    /// the flow it is about has ended as a plain "no" a moment before: the two can come
    /// in either order (from a Smaltino of before 26 December 2026 that turned a request
    /// away), and the SDK looks at the first alone.
    fn hear_reason(self: &Arc<Self>, room: &Room, event: &AnySyncMessageLikeEvent) {
        let AnySyncMessageLikeEvent::KeyVerificationCancel(SyncMessageLikeEvent::Original(said)) =
            event
        else {
            return;
        };
        if said.content.code.as_str() != UNREAD {
            return;
        }
        let about = said.content.relates_to.event_id.as_str();
        let request = self.flow().request.clone();
        if let Some(request) = request.filter(|request| {
            request.flow_id() == about
                && request.is_cancelled()
                && is_theirs(request, room.room_id(), &said.sender)
        }) {
            tracing::debug!(
                flow_id = about,
                "why the verification was called off came after its end"
            );
            self.after_unread(&request);
        }
    }

    /// `nudge`, once nothing of ours is in flight. A queued answer must not overtake
    /// the message being sent: the other's MAC can arrive while our own MAC is still on
    /// its way, and the `done` it queues would then reach the room before our MAC, where
    /// their SAS waits for a `done` that it has already seen (1 in 40 runs before this).
    /// That alone did not stop the SDK's own sync loop from sending the done, in a room
    /// or to a device; since 2026-12-01 the SDK keeps it until our MAC is sent
    /// (vendor/README.md), and this stays as a second guard. Also what has the devices of
    /// people newly followed asked for at once (`key_queries.rs`).
    pub(crate) async fn nudge(&self) {
        let _sending = self.sending.lock().await;
        nudge(&self.client).await;
    }

    fn flow(&self) -> std::sync::MutexGuard<'_, Flow> {
        self.flow.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, stage: Verification) {
        self.stage.send_replace(stage);
    }

    fn busy(&self) -> bool {
        self.flow()
            .request
            .as_ref()
            .is_some_and(|r| !r.is_done() && !r.is_cancelled())
    }

    /// Another person asks to verify, with the message `event_id` in `room`.
    async fn incoming_in_room(
        self: &Arc<Self>,
        room: &Room,
        sender: &UserId,
        event_id: &EventId,
        content: &KeyVerificationRequestEventContent,
    ) {
        // Devices of this account ask each other directly, not in a room; a request
        // addressed to someone else is none of this device's business.
        let own = room.own_user_id();
        if sender == own || content.to != own {
            return;
        }
        settle_members(room).await;
        let name = room
            .get_member_no_sync(sender)
            .await
            .ok()
            .flatten()
            .and_then(|member| member.display_name().map(str::to_owned));
        let (from, flow_id) = (&content.from_device, event_id.as_str());
        self.incoming(sender, from, flow_id, name, Some(room.room_id()))
            .await;
    }

    /// Another device of this account, or another person, asks to verify: in `room`, or this
    /// device directly.
    async fn incoming(
        self: &Arc<Self>,
        sender: &UserId,
        from: &DeviceId,
        flow_id: &str,
        user_name: Option<String>,
        room: Option<&RoomId>,
    ) {
        // A device that asks again has given up on its earlier request, whatever this side
        // was doing with it; the new request takes its place. (Two people can have devices
        // of one name.)
        let asks_again = {
            let flow = self.flow();
            let with = flow
                .request
                .as_ref()
                .map(VerificationRequest::other_user_id);
            flow.asked_by.as_deref() == Some(from) && with == Some(sender)
        };
        if self.busy() && !asks_again {
            self.keep_for_later(sender, from, flow_id, user_name, room)
                .await;
            return;
        }
        let is_self = self.client.user_id() == Some(sender);
        let encryption = self.client.encryption();
        // Vouching for a device takes the account's self-signing key, vouching for a
        // person its user-signing key. A device that is verified but was never given the
        // key could only let the request fail.
        let status = encryption.cross_signing_status().await;
        let can_sign = status.is_some_and(|status| {
            if is_self {
                status.has_self_signing
            } else {
                status.has_user_signing
            }
        });
        if !is_self && !can_sign {
            tracing::warn!(%sender, "ignoring a verification request: this device cannot vouch for anyone");
            return;
        }
        if !can_sign {
            let own_device = encryption.get_own_device().await.ok().flatten();
            if own_device.is_some_and(|device| device.is_cross_signed_by_owner()) {
                tracing::warn!("ignoring a verification request: no self-signing key here");
                return;
            }
        }
        // (In this order: one that the SDK takes up in between is there by the second. With the
        // stores closed it cannot be told whether it waits; then it is looked at again.)
        let waits = encryption.is_verification_request_waiting(sender, flow_id);
        let waits = waits.await.unwrap_or(true);
        let Some(request) = encryption.get_verification_request(sender, flow_id).await else {
            // One that does not wait was left out: it is over, or was asked again since.
            if waits {
                self.keep_waiting(sender, from, flow_id, user_name, room)
                    .await;
            }
            return;
        };
        // Looked at and begun in one go, holding the flow: ending a flow holds it too
        // (`end_verification`), so that a request is not put back on screen in the very
        // instant it is declined. Seen once in three runs on a busy machine, when the sync
        // had brought the request a second time.
        let begun = {
            let mut flow = self.flow();
            if self.is_over(sender, flow_id) {
                None
            } else if let VerificationRequestState::Requested {
                other_device_data, ..
            } = request.state()
            {
                let stage = Verification::Requested {
                    user_id: sender.to_string(),
                    user_name,
                    is_self,
                    device_id: other_device_data.device_id().to_string(),
                    device_name: other_device_data.display_name().map(str::to_owned),
                };
                self.begin_in(&mut flow, request.clone(), Some(from.to_owned()), stage);
                Some(true)
            } else {
                Some(false)
            }
        };
        match begun {
            Some(true) => {}
            Some(false) => {
                tracing::debug!(flow_id, state = ?request.state(), "verification request not open");
                return;
            }
            None => {
                tracing::debug!(
                    flow_id,
                    "a verification request that has ended here came by again"
                );
                self.end_quietly(sender, flow_id).await;
                return;
            }
        }
        // From here on every message of the room counts (see `FullRooms`).
        if let Some(room) = request.room_id() {
            self.full_rooms.verifying(Some(room)).await;
        }

        // The user accepted a request of this person moments ago, and it could not go on
        // (see `read_late`): this one takes its place, and so does the answer.
        let answered = matches!(
            self.again().accepted.take(),
            Some((user, until)) if user == sender && now() < until
        );
        if answered {
            tracing::debug!(%sender, flow_id, "accepting the request that replaces an accepted one");
            if let Err(e) = self.accept(&request).await {
                tracing::warn!("could not accept the replacing request: {e}");
            }
        }
    }

    /// [`Self::incoming`], for a request from a device that the SDK has not heard of yet: a new
    /// sign-in that asks within moments of existing, or someone whose keys were never fetched,
    /// as when this device is the new one. The SDK keeps the request until it knows the device
    /// (our change to matrix-sdk-crypto, vendor/README.md).
    async fn keep_waiting(
        self: &Arc<Self>,
        sender: &UserId,
        from: &DeviceId,
        flow_id: &str,
        user_name: Option<String>,
        room: Option<&RoomId>,
    ) {
        tracing::debug!(%sender, flow_id, "a verification request from an unknown device");
        let room = match room {
            Some(room) => Some(self.full_rooms.hold(room).await),
            None => None,
        };
        let early = Early {
            from: from.to_owned(),
            flow_id: flow_id.to_owned(),
            user_name,
            room,
        };
        self.learn_who_asks(sender, early);
    }

    /// [`Self::incoming`], for a request that came while another verification is under way: it is
    /// looked at once that one is off the screen. (Until December 2026 it was left out for good:
    /// whoever asked waited for an answer to what nobody was shown.)
    async fn keep_for_later(
        self: &Arc<Self>,
        sender: &UserId,
        from: &DeviceId,
        flow_id: &str,
        user_name: Option<String>,
        room: Option<&RoomId>,
    ) {
        // (The sync can bring the request on screen a second time.)
        let on_screen = {
            let flow = self.flow();
            flow.request
                .as_ref()
                .is_some_and(|r| r.other_user_id() == sender && r.flow_id() == flow_id)
        };
        if on_screen {
            return;
        }
        tracing::debug!(%sender, flow_id, "a verification request waits for the end of another");
        let room = match room {
            Some(room) => Some(self.full_rooms.hold(room).await),
            None => None,
        };
        let request = Early {
            from: from.to_owned(),
            flow_id: flow_id.to_owned(),
            user_name,
            room,
        };
        {
            let mut later = self.later();
            // Another of theirs takes the place of the one before it, not a place further back.
            if let Some((_, theirs)) = later.iter_mut().find(|(user, _)| user == sender) {
                *theirs = request;
            } else if later.len() < WHO_ASK_AT_MOST {
                later.push_back((sender.to_owned(), request));
            }
        }
        // (The other one may have gone in the meantime.)
        if *self.stage.borrow() == Verification::Idle {
            self.next_in_line();
        }
    }

    fn later(&self) -> std::sync::MutexGuard<'_, VecDeque<(OwnedUserId, Early)>> {
        self.later.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Puts the next request that waited on screen, now that nothing is there; one that was
    /// called off meanwhile, answered on another device or too old is passed over
    /// ([`Self::incoming`] sees to that).
    fn next_in_line(self: &Arc<Self>) {
        if self.later().is_empty() {
            return;
        }
        let weak = Arc::downgrade(self);
        matrix_sdk::executor::spawn(async move {
            sleep(BEFORE_THE_NEXT).await;
            while let Some(this) = weak.upgrade() {
                if *this.stage.borrow() != Verification::Idle {
                    return;
                }
                let Some((sender, next)) = this.later().pop_front() else {
                    return;
                };
                if this.client.is_user_ignored(&sender).await {
                    continue;
                }
                let room = next.room.as_ref().map(HeldRoom::id);
                let name = next.user_name.clone();
                Box::pin(this.incoming(&sender, &next.from, &next.flow_id, name, room)).await;
            }
        });
    }

    fn early(&self) -> std::sync::MutexGuard<'_, BTreeMap<OwnedUserId, WhoAsks>> {
        self.early.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn keys_asked(&self) -> std::sync::MutexGuard<'_, BTreeMap<OwnedUserId, KeysAsked>> {
        self.keys_asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Asks for the keys of `sender`, whose request `early` waits for them in the SDK, until it
    /// can be taken up or no longer stands. Mostly the first answer has them; but there may be
    /// no network, or the server may have to ask another one, or not have heard itself of a
    /// device made a moment ago.
    ///
    /// Anybody can send a request from a device that there is not, also somebody who shares
    /// no room with the user, and their server says what it likes about their devices. So it is
    /// asked at times of our own: no answer has it asked sooner, and another request of theirs
    /// not much (`ASK_FOR_KEYS_FOR_ANOTHER`). There is one task for a person, however many
    /// requests they send, and it ends with the last of them that the SDK keeps.
    fn learn_who_asks(self: &Arc<Self>, sender: &UserId, early: Early) {
        let look = Arc::new(Notify::new());
        {
            let mut all = self.early();
            if let Some(who) = all.get_mut(sender) {
                // (The sync can bring the same one twice.)
                let requests = &mut who.requests;
                let is_new = !requests.iter().any(|known| known.flow_id == early.flow_id);
                requests.retain(|known| known.from != early.from);
                requests.push(early);
                if is_new && let Some(asked) = self.keys_asked().get_mut(sender) {
                    asked.wait = asked.wait.min(ASK_FOR_KEYS_FOR_ANOTHER);
                }
                who.look.notify_one();
                return;
            }
            if all.len() >= WHO_ASK_AT_MOST {
                // Some of them the SDK has let go of by now, in favour of others.
                for who in all.values() {
                    who.look.notify_one();
                }
            }
            self.keys_asked().retain(|user, asked| {
                all.contains_key(user) || asked.last.elapsed() < ASK_FOR_KEYS_AT_LAST
            });
            if let Some(asked) = self.keys_asked().get_mut(sender) {
                asked.wait = asked.wait.min(ASK_FOR_KEYS_FOR_ANOTHER);
            }
            let who = WhoAsks {
                requests: vec![early],
                look: look.clone(),
            };
            all.insert(sender.to_owned(), who);
        }
        // On its own: the sync that brought the request goes on meanwhile.
        let task = Self::keys_of_who_asks(Arc::downgrade(self), sender.to_owned(), look);
        matrix_sdk::executor::spawn(task);
    }

    /// The task of [`Self::learn_who_asks`].
    async fn keys_of_who_asks(weak: Weak<Self>, sender: OwnedUserId, look: Arc<Notify>) {
        let Some((pausing, ended)) = weak
            .upgrade()
            .map(|this| (this.pausing.clone(), this.ended.clone()))
        else {
            return;
        };
        loop {
            let due = {
                let Some(this) = weak.upgrade() else { return };
                if Box::pin(this.look_who_asks(&sender)).await {
                    return;
                }
                // Nothing more comes of it.
                if pausing.is_put_away() || ended.borrow().is_some() {
                    this.early().remove(&sender);
                    return;
                }
                this.keys_due_in(&sender)
            };
            let told = pin!(look.notified());
            if !pausing.is_awake() {
                // With the stores closed no answer could be kept. (Now and then it looks all
                // the same whether the request still stands, and the app.)
                let over = pin!(pausing.over());
                select(told, select(over, pin!(sleep(ASK_FOR_KEYS_AT_LAST)))).await;
                if pausing.is_awake()
                    && let Some(this) = weak.upgrade()
                    && let Some(asked) = this.keys_asked().get_mut(&sender)
                {
                    // Whoever opens the app again is to find the request there soon.
                    asked.wait = ASK_FOR_KEYS_AGAIN;
                }
            } else if !due.is_zero() {
                let pause = pin!(pausing.begins());
                select(told, select(pause, pin!(sleep(due)))).await;
            } else if let Some(this) = weak.upgrade() {
                Box::pin(this.ask_for_keys_of(&sender)).await;
            }
        }
    }

    /// How long it is until the keys of `sender` may be asked for.
    fn keys_due_in(&self, sender: &UserId) -> Duration {
        let asked = self.keys_asked();
        asked.get(sender).map_or(Duration::ZERO, |asked| {
            (asked.last + asked.wait).saturating_duration_since(Instant::now())
        })
    }

    async fn ask_for_keys_of(&self, sender: &UserId) {
        {
            let mut asked = self.keys_asked();
            let now = Instant::now();
            asked
                .entry(sender.to_owned())
                .and_modify(|asked| {
                    asked.last = now;
                    asked.wait = (asked.wait * 2).min(ASK_FOR_KEYS_AT_LAST);
                })
                .or_insert(KeysAsked {
                    last: now,
                    wait: ASK_FOR_KEYS_AGAIN,
                });
        }
        if let Err(e) = self.client.encryption().request_user_identity(sender).await {
            tracing::warn!("could not fetch the devices of {sender}: {e}");
        }
        // (From the answer on, however long that took.)
        if let Some(asked) = self.keys_asked().get_mut(sender) {
            asked.last = Instant::now();
        }
    }

    /// Has a request looked at whose device the SDK has just learned of by itself: it need not
    /// wait for the next time that the keys are asked for ([`Self::learn_who_asks`]).
    async fn watch_devices(weak: Weak<Self>, client: Client) {
        // (The news goes on where the SDK makes its machine anew, as after another process had
        // the store. Should it end, there is another machine to hear it from.)
        while let Ok(updates) = client.encryption().devices_stream().await {
            pin_mut!(updates);
            while let Some(updates) = updates.next().await {
                let Some(this) = weak.upgrade() else { return };
                let early = this.early();
                for (user, devices) in &updates.new {
                    if let Some(who) = early.get(user)
                        && who.requests.iter().any(|r| devices.contains_key(&r.from))
                    {
                        who.look.notify_one();
                    }
                }
            }
        }
    }

    /// Looks at the requests of `sender` that waited, without asking the server anything: puts
    /// on screen what the SDK has taken up, and lets go of what waits no more. Whether nothing
    /// of theirs waits.
    async fn look_who_asks(self: &Arc<Self>, sender: &UserId) -> bool {
        let encryption = self.client.encryption();
        // (What someone ignored sends is not passed on by the server. This was before that.)
        let ignored = self.client.is_user_ignored(sender).await;
        let waiting: Vec<String> = {
            let early = self.early();
            let requests = early.get(sender).map(|who| who.requests.iter().rev());
            let requests = requests.into_iter().flatten();
            requests.map(|request| request.flow_id.clone()).collect()
        };
        for flow_id in waiting {
            // (With the stores closed it cannot be told.)
            let waits = encryption.is_verification_request_waiting(sender, &flow_id);
            if waits.await.unwrap_or(true) && !ignored {
                continue;
            }
            let early = {
                let mut all = self.early();
                let requests = all.get_mut(sender).map(|who| &mut who.requests);
                requests.and_then(|requests| {
                    let at = requests.iter().position(|r| r.flow_id == flow_id)?;
                    Some(requests.remove(at))
                })
            };
            let Some(early) = early else { continue };
            let taken_up = encryption.get_verification_request(sender, &flow_id).await;
            if taken_up.is_some() && !ignored {
                let room = early.room.as_ref().map(HeldRoom::id);
                self.incoming(sender, &early.from, &flow_id, early.user_name.clone(), room)
                    .await;
            }
            // (The room is held until here: from now on the flow on screen does that.)
            drop(early);
        }
        let mut all = self.early();
        let waits = all.get(sender).is_some_and(|who| !who.requests.is_empty());
        if !waits {
            all.remove(sender);
        }
        !waits
    }

    pub(crate) fn begin(
        self: &Arc<Self>,
        request: VerificationRequest,
        asked_by: Option<OwnedDeviceId>,
        stage: Verification,
    ) {
        let mut flow = self.flow();
        self.begin_in(&mut flow, request, asked_by, stage);
    }

    /// [`Self::begin`], for a caller that holds the flow.
    fn begin_in(
        self: &Arc<Self>,
        flow: &mut Flow,
        request: VerificationRequest,
        asked_by: Option<OwnedDeviceId>,
        stage: Verification,
    ) {
        let watcher =
            Subscription::spawn(Self::follow_request(Arc::downgrade(self), request.clone()));
        *flow = Flow {
            request: Some(request),
            asked_by,
            sas: None,
            qr: None,
            watchers: vec![watcher],
            accepted: false,
            called_off: false,
            restarting: false,
            told: None,
        };
        self.set(stage);
    }

    /// Ends a comparison the SDK made of a beginning that has no request here.
    ///
    /// The SDK still takes such a beginning for one of the old kind, made without asking
    /// first, and keeps a comparison for it that nothing here follows: this client only
    /// verifies through a request. Mostly it was the other device's beginning in a flow this
    /// device gave up on, arriving after the request was gone, as when this device asked
    /// again while the other was taking up the earlier request. Left standing, it counted as
    /// a verification under way with that person: the beginning in the next request had
    /// the SDK end both, and the user saw "Both devices began comparing at the same moment"
    /// (36 of a test at once, 2026-11-16: 22 of 36 runs). Ended at once, it is nobody's way,
    /// and the other device hears that this one is over. This comes only after the SDK is
    /// through the whole sync answer, though, too late for a next beginning in the same
    /// answer (the nightly soak, 2026-11-25); so the SDK now leaves a beginning in a request
    /// that ended here alone (our change to matrix-sdk-crypto, vendor/README.md), and what
    /// is left for this is a beginning in a flow this device never knew.
    async fn drop_stray_start(&self, sender: &UserId, flow_id: &str) {
        let encryption = self.client.encryption();
        if encryption
            .get_verification_request(sender, flow_id)
            .await
            .is_some()
        {
            return;
        }
        let Some(stray) = encryption.get_verification(sender, flow_id).await else {
            return;
        };
        let Some(sas) = stray.sas() else { return };
        if sas.is_cancelled() || sas.is_done() {
            return;
        }
        tracing::warn!(
            flow_id,
            "a comparison was begun with no request behind it; ending it"
        );
        self.mark_over(sender, flow_id);
        if let Err(e) = sas.cancel().await {
            tracing::warn!("could not end a comparison begun without a request: {e}");
        }
    }

    fn over(&self) -> std::sync::MutexGuard<'_, VecDeque<(OwnedUserId, String)>> {
        self.over.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Notes that the flow `flow_id` with `user` has ended here, for [`Self::is_over`].
    fn mark_over(&self, user: &UserId, flow_id: &str) {
        if self.is_over(user, flow_id) {
            return;
        }
        let mut over = self.over();
        let with_them = over.iter().filter(|(with, _)| with == user).count();
        let goes = if with_them >= REMEMBERED_OF_ONE {
            over.iter().position(|(with, _)| with == user)
        } else {
            (over.len() >= REMEMBERED).then_some(0)
        };
        if let Some(goes) = goes {
            over.remove(goes);
        }
        over.push_back((user.to_owned(), flow_id.to_owned()));
    }

    fn mark_request_over(&self, request: &VerificationRequest) {
        self.mark_over(request.other_user_id(), request.flow_id());
    }

    /// Whether what follows the end of the flow on screen has been seen to here already:
    /// asking again, waiting to be asked again, or the other side's late "no".
    fn ending_dealt_with(&self) -> bool {
        let flow = self.flow();
        flow.told.is_some() || flow.called_off || flow.restarting
    }

    /// Whether the flow on screen is known to have ended.
    fn flow_is_over(&self) -> bool {
        let flow = self.flow();
        flow.request
            .as_ref()
            .is_some_and(|request| self.request_is_over(request))
    }

    /// Whether the flow `flow_id` with `user` has ended here. (With them: the ID of a request in
    /// a room is known to all who are there, who can begin something of their own under it.)
    fn is_over(&self, user: &UserId, flow_id: &str) -> bool {
        let over = self.over();
        over.iter().any(|(with, id)| with == user && id == flow_id)
    }

    fn request_is_over(&self, request: &VerificationRequest) -> bool {
        self.is_over(request.other_user_id(), request.flow_id())
    }

    fn again(&self) -> std::sync::MutexGuard<'_, Again> {
        self.again.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Asks `user` to verify, in the direct chat with them, and waits for their answer.
    async fn ask_person(self: &Arc<Self>, user: &UserId) -> Result<()> {
        // Every answer counts, also while the user looks at another room (see `FullRooms`).
        if let Some(room) = self.client.get_dm_room(user) {
            self.full_rooms.verifying(Some(room.room_id())).await;
        }
        // Their keys are fetched now, so that the request is encrypted for every device
        // they have; the server does not always say when someone's devices change.
        let identity = self
            .client
            .encryption()
            .request_user_identity(user)
            .await?
            .ok_or_else(|| Error::NoIdentityOf(user.to_string()))?;
        // They may have asked as well, and that request waited for these very keys.
        self.end_requests_of(user).await;
        let request = identity
            .request_verification_with_methods(self.methods())
            .await?;
        let user_name = match self.client.get_dm_room(user) {
            Some(room) => room
                .get_member_no_sync(user)
                .await
                .ok()
                .flatten()
                .and_then(|member| member.display_name().map(str::to_owned)),
            None => None,
        };
        let stage = Verification::Waiting {
            user_id: user.to_string(),
            user_name,
            is_self: false,
        };
        self.begin(request, None, stage);
        Ok(())
    }

    /// Ends the requests of `user` that are open here, for one of ours to take their place: the
    /// SDK allows one with someone at a time, here and at the other side, and would end both.
    async fn end_requests_of(&self, user: &UserId) {
        let encryption = self.client.encryption();
        for request in encryption.get_verification_requests(user).await {
            if request.is_done() || request.is_cancelled() {
                continue;
            }
            tracing::debug!(flow_id = request.flow_id(), "ending their request for ours");
            self.mark_request_over(&request);
            if let Err(e) = request.cancel().await {
                tracing::warn!("could not end a request that ours takes the place of: {e}");
            }
        }
    }

    /// Follows the SDK's reports of room events that it could decrypt only after they had
    /// arrived, for verification messages among them.
    async fn watch_late(weak: Weak<Self>, client: Client) {
        let Some(cache) = client.event_cache() else {
            return;
        };
        let reports = cache.subscribe_to_decryption_reports();
        pin_mut!(reports);
        while let Some(report) = reports.next().await {
            let Ok(RedecryptorReport::ResolvedUtds { room_id, events }) = report else {
                continue;
            };
            let Some(this) = weak.upgrade() else { return };
            let Some(room) = client.get_room(&room_id) else {
                continue;
            };
            let Ok((cache, _handles)) = crate::rooms::event_cache(&room).await else {
                continue;
            };
            let mut late = Vec::new();
            for event_id in &events {
                let Ok(Some(event)) = cache.find_event(event_id).await else {
                    continue;
                };
                if let Ok(AnySyncTimelineEvent::MessageLike(message)) = event.raw().deserialize() {
                    late.push((message, event));
                }
            }
            // The requests after the rest, so that one that is over by now is known to be: it
            // was called off, or answered on another device. And each in the order in which
            // they were sent, the last request last.
            late.sort_by_key(|(message, _)| (asks(message), message.origin_server_ts()));
            for (message, event) in late {
                this.read_late(&room, message, event.raw()).await;
            }
        }
    }

    /// Looks at a message of a room that could be read only after it had arrived: `raw` is
    /// what it says as it came.
    ///
    /// In an encrypted room a message and the key to it travel on two connections. When
    /// the message is first, the SDK cannot read it; it reads it once the key is there,
    /// and shows it. But a verification message read late is not handed to the SDK's
    /// verification, which goes on waiting for it. It happens most to the first message
    /// someone sends in a room, which comes with a new key: the request, or the answer to
    /// it. Seen under load in one run of ten.
    ///
    /// A request is handed over here, and goes on as if it had been read in time (a way in
    /// that is ours: vendor/README.md). Until 26 December 2026 it was turned away, to be asked
    /// again; the sync could then bring the first one a second time, and the SDK called both
    /// off. A flow that is under way is called off with the code [`UNREAD`]. The one who asked
    /// then asks again, by itself if it is a smaltino, and by then the keys are there.
    async fn read_late(
        self: &Arc<Self>,
        room: &Room,
        message: AnySyncMessageLikeEvent,
        raw: &Raw<AnySyncTimelineEvent>,
    ) {
        let own = room.own_user_id();
        let event_id = message.event_id().to_owned();
        if let AnySyncMessageLikeEvent::RoomMessage(SyncMessageLikeEvent::Original(said)) = &message
        {
            let MessageType::VerificationRequest(request) = &said.content.msgtype else {
                return;
            };
            if said.sender == own {
                return;
            }
            // (By now the sync can have brought it a second time.)
            let known = self
                .client
                .encryption()
                .get_verification_request(&said.sender, event_id.as_str())
                .await
                .is_some();
            // Keys also come late for old messages, from the backup for one: a request
            // among those is not waiting for an answer any more.
            let age = now().saturating_sub(said.origin_server_ts.0.into());
            let stands = u128::from(age) < REQUEST_STANDS.as_millis();
            if request.to == own && !known && stands {
                tracing::debug!(%event_id, "a verification request could be read only late");
                self.hand_over(room, message.clone()).await;
                self.incoming_in_room(room, &said.sender, &event_id, request)
                    .await;
            }
            return;
        }
        let kind = message.event_type().to_string();
        if !kind.starts_with("m.key.verification.") {
            return;
        }
        let content = raw
            .get_field::<serde_json::Value>("content")
            .ok()
            .flatten()
            .unwrap_or_default();
        let about = content["m.relates_to"]["event_id"].as_str();
        let on_screen = self.flow().request.as_ref().is_some_and(|request| {
            about == Some(request.flow_id()) && is_theirs(request, room.room_id(), message.sender())
        });
        if on_screen {
            self.read_late_step(room, &event_id, &kind, &content).await;
        } else {
            // Of a request that waits, or that is yet to be read: it is over for this device,
            // whether this calls it off or goes on with it on another one.
            self.hand_over(room, message).await;
        }
    }

    /// Hands the SDK a verification message that could be read only late.
    async fn hand_over(&self, room: &Room, message: AnySyncMessageLikeEvent) {
        let encryption = self.client.encryption();
        let handed = encryption.receive_late_verification_event(room.room_id(), message);
        if let Err(e) = handed.await {
            tracing::warn!("could not hand over a verification message read late: {e}");
        }
    }

    /// [`Self::read_late`] for a message that follows the request on screen, from who that is
    /// with ([`is_theirs`]): `kind` is its type and `content` what it says.
    async fn read_late_step(
        self: &Arc<Self>,
        room: &Room,
        event_id: &EventId,
        kind: &str,
        content: &serde_json::Value,
    ) {
        // Which flow it belongs to: the request it refers to.
        let flow_id = content["m.relates_to"]["event_id"].as_str();
        let request = self.flow().request.clone();
        let Some(request) = request.filter(|request| Some(request.flow_id()) == flow_id) else {
            return;
        };
        let is_cancellation = kind == "m.key.verification.cancel";
        let says_unread = is_cancellation && content["code"].as_str() == Some(UNREAD);
        if request.is_done() || request.is_cancelled() {
            // The reason for an ending, after the ending itself: the other side called
            // the flow off over a message it could not read, said so, and then ended it
            // for its SDK too, and only that last message could be read when it arrived.
            // What stands on screen as a plain "no" is none.
            if says_unread && request.is_cancelled() {
                tracing::debug!(%event_id, "why the verification was called off could be read only late");
                self.after_unread(&request);
            }
            return;
        }
        // An answer that the SDK has taken up after all: it came by a second time, readable.
        let waiting_for_answer = matches!(
            request.state(),
            VerificationRequestState::Created { .. } | VerificationRequestState::Requested { .. }
        );
        if kind == "m.key.verification.ready" && !waiting_for_answer {
            return;
        }
        if is_cancellation && !says_unread {
            // Their "no", or whatever else ended it there, is the end of it here too, and
            // nothing to ask again about.
            tracing::debug!(%event_id, "the end of the verification under way could be read only late");
            let reason = content["reason"]
                .as_str()
                .filter(|reason| !reason.is_empty())
                .map_or_else(
                    || crate::words::t("The other side ended the verification"),
                    ToOwned::to_owned,
                );
            self.flow().told = Some(Verification::Cancelled {
                reason,
                by_us: false,
            });
            if let Err(e) = request.cancel().await {
                tracing::warn!("could not end a verification that the other side ended: {e}");
            }
            self.nudge().await;
            return;
        }
        tracing::warn!(
            %event_id,
            event_type = %kind,
            "a message of the verification under way could be read only late; calling it off"
        );
        // Dealt with here: what the followers of this flow hear of it from now on changes
        // nothing.
        self.mark_request_over(&request);
        self.flow().called_off = true;
        // First the reason, for the other side. Someone who gave it has no use for it.
        if !says_unread && let Ok(flow) = <&EventId>::try_from(request.flow_id()) {
            self.say_unread(room, flow).await;
        }
        // Then the end, for the SDK: it allows one request with someone at a time, and
        // ends a new one that comes while it holds another. This goes to the other side
        // as a plain "no" after the reason; if the reason is read late there, it is still
        // taken as the reason (above).
        if let Err(e) = request.cancel().await {
            tracing::warn!("could not call off a verification that cannot go on: {e}");
        }
        self.nudge().await;
        self.after_unread(&request);
    }

    /// Ends the request `flow_id` of `sender` for the SDK, if it holds one that is still
    /// going: a request that this device will not take up must not stand in the way of
    /// the one that takes its place (the SDK allows one with someone at a time).
    async fn end_quietly(&self, sender: &UserId, flow_id: &str) {
        let held = self
            .client
            .encryption()
            .get_verification_request(sender, flow_id)
            .await;
        if let Some(request) = held.filter(|request| !request.is_done() && !request.is_cancelled())
        {
            tracing::debug!(
                flow_id,
                "ending a verification request that is not taken up"
            );
            if let Err(e) = request.cancel().await {
                tracing::warn!("could not end a verification request: {e}");
            }
        }
    }

    /// `nudge`, and then waits until the nudge has come back: by then the encryption sync
    /// has sent everything that was queued when the nudge left, the queries for keys
    /// among it.
    async fn nudge_through(&self) {
        let mut back = self.nudges.subscribe();
        back.borrow_and_update();
        self.nudge().await;
        let back = pin!(back.changed());
        let late = pin!(sleep(NUDGE_BACK));
        if let Either::Right(_) = select(back, late).await {
            tracing::debug!("a nudge did not come back in time");
        }
    }

    /// [`say_unread`], without the wait that the first message this device sends in a room
    /// can meet. The sync answer that brings a late key often says as well that the keys
    /// of the room's members are to be fetched anew, this account's among them. The SDK
    /// sends that query with the next request of the encryption sync; a message sent
    /// before then waits for the query while holding the very lock the query needs
    /// (`key_claim_lock`, matrix-sdk 0.19), gives up after five seconds, and goes out
    /// only then. So the sync is nudged through first.
    async fn say_unread(&self, room: &Room, flow_id: &EventId) {
        self.nudge_through().await;
        say_unread(room, flow_id).await;
    }

    /// What follows a flow that ended because a message of it could not be read in time,
    /// here or on the other side. `request` is that flow's.
    ///
    /// Once for each flow, whoever calls first: the follower of the request, the one who
    /// reads late, and the one who hears the reason after the end can all come to it. If
    /// the user has ended the flow meanwhile, or another has taken its place, nothing
    /// follows.
    fn after_unread(self: &Arc<Self>, request: &VerificationRequest) {
        {
            let mut flow = self.flow();
            let on_screen = flow
                .request
                .as_ref()
                .is_some_and(|now| now.flow_id() == request.flow_id());
            if !on_screen || flow.restarting {
                return;
            }
            flow.restarting = true;
        }
        let user = request.other_user_id().to_owned();
        let gave_up = || Verification::Cancelled {
            reason: crate::words::t(
                "A message of the verification could not be read when it arrived. Ask again",
            ),
            by_us: false,
        };
        if request.room_id().is_none() {
            self.set(gave_up());
            return;
        }
        if request.we_started() {
            let again = {
                let mut again = self.again();
                again.asked += 1;
                again.asked <= ASK_AGAIN
            };
            if again {
                // On its own: the task this runs in belongs to the flow that is replaced.
                let this = self.clone();
                matrix_sdk::executor::spawn(async move {
                    tracing::debug!(%user, "asking again to verify");
                    if let Err(e) = this.ask_person(&user).await {
                        tracing::warn!("could not ask {user} again to verify: {e}");
                        this.set(gave_up());
                    }
                });
                return;
            }
        } else if self.flow().accepted {
            // Their next request is answered as this one was; until it comes, nothing
            // changes on screen. If none comes, say so.
            let until = now() + u64::try_from(ANSWER_HOLDS.as_millis()).unwrap_or(u64::MAX);
            self.again().accepted = Some((user, until));
            let this = self.clone();
            matrix_sdk::executor::spawn(async move {
                sleep(ANSWER_HOLDS).await;
                let waited_in_vain =
                    matches!(this.again().accepted, Some((_, deadline)) if deadline == until);
                if waited_in_vain {
                    this.again().accepted = None;
                    this.set(gave_up());
                }
            });
            return;
        }
        self.set(gave_up());
    }

    /// The ways to verify that this device has, for a request and for an answer to one:
    /// every device compares emoji and shows a code.
    pub(crate) fn methods(&self) -> Vec<VerificationMethod> {
        let mut methods = vec![
            VerificationMethod::SasV1,
            VerificationMethod::QrCodeShowV1,
            VerificationMethod::ReciprocateV1,
        ];
        if self.scans.load(Ordering::Relaxed) {
            methods.push(VerificationMethod::QrCodeScanV1);
        }
        methods
    }

    /// Accepts `request`, and goes on from there: to the choice between a code and the
    /// emoji, where there is one.
    async fn accept(self: &Arc<Self>, request: &VerificationRequest) -> Result<()> {
        request.accept_with_methods(self.methods()).await?;
        self.flow().accepted = true;
        match self.offer_code(request).await {
            Offer::Made => {}
            Offer::NoCode => self.begin_emoji(request).await?,
            // The other device begins the emoji, if it has not by now.
            Offer::Impossible | Offer::Late => {
                self.stage.send_if_modified(|stage| {
                    let asked = matches!(stage, Verification::Requested { .. });
                    if asked {
                        *stage = Verification::Starting;
                    }
                    asked
                });
            }
        }
        Ok(())
    }

    /// Once both sides of `request` are ready: puts the choice between a code and the emoji
    /// on screen, if one side can scan what the other shows. Both sides see that from the
    /// same two lists of methods, so that neither begins the emoji while the other shows a
    /// code.
    async fn offer_code(self: &Arc<Self>, request: &VerificationRequest) -> Offer {
        let VerificationRequestState::Ready {
            their_methods: theirs,
            our_methods: ours,
            ..
        } = request.state()
        else {
            return Offer::Late;
        };
        let scanned = |shown_by: &[VerificationMethod], by: &[VerificationMethod]| {
            shown_by.contains(&VerificationMethod::QrCodeShowV1)
                && by.contains(&VerificationMethod::QrCodeScanV1)
                && shown_by.contains(&VerificationMethod::ReciprocateV1)
                && by.contains(&VerificationMethod::ReciprocateV1)
        };
        let (they_can, we_can) = (scanned(&ours, &theirs), scanned(&theirs, &ours));
        if !they_can && !we_can {
            return Offer::Impossible;
        }
        let mut shown = None;
        if they_can {
            match request.generate_qr_code().await {
                Ok(Some(qr)) => match qr.to_bytes() {
                    Ok(code) => shown = Some((qr, VerificationCode(code))),
                    Err(e) => tracing::warn!("could not write a verification code: {e}"),
                },
                // (The SDK has said why.)
                Ok(None) => {}
                Err(e) => tracing::warn!("could not make a verification code: {e}"),
            }
        }
        // Looked at and put on screen in one go: a comparison that the other device began
        // meanwhile, or the end of the flow, is not covered by a code.
        let mut flow = self.flow();
        let on_screen = flow
            .request
            .as_ref()
            .is_some_and(|now| now.flow_id() == request.flow_id());
        let stands = match request.state() {
            VerificationRequestState::Ready { .. } => true,
            VerificationRequestState::Transitioned {
                verification: Begun::QrV1(qr),
            } => !qr.is_cancelled(),
            _ => false,
        };
        if !on_screen || !stands || flow.sas.is_some() || self.request_is_over(request) {
            return Offer::Late;
        }
        if shown.is_none() && !we_can {
            return Offer::NoCode;
        }
        let (qr, code) = shown.unzip();
        self.set(Verification::Choosing {
            code,
            can_scan: we_can,
        });
        if let Some(qr) = qr {
            self.follow_in(&mut flow, request, qr);
        }
        Offer::Made
    }

    /// Follows the code `qr` of `request`, for a caller that holds the flow.
    fn follow_in(
        self: &Arc<Self>,
        flow: &mut Flow,
        request: &VerificationRequest,
        qr: QrVerification,
    ) {
        flow.watchers.push(Subscription::spawn(Self::follow_code(
            Arc::downgrade(self),
            request.clone(),
            qr.clone(),
        )));
        flow.qr = Some(qr);
    }

    /// Begins the comparison of emoji from this side.
    async fn begin_emoji(self: &Arc<Self>, request: &VerificationRequest) -> Result<()> {
        // Not when the other device has begun it, or has scanned the code, in the meantime:
        // what follows that is on screen in a moment.
        let can_begin = match request.state() {
            VerificationRequestState::Ready { .. } => true,
            VerificationRequestState::Transitioned {
                verification: Begun::QrV1(qr),
            } => matches!(qr.state(), QrVerificationState::Started),
            _ => false,
        };
        if !can_begin {
            return Ok(());
        }
        self.leave_the_code();
        if let Some(sas) = request.start_sas().await? {
            self.compare(sas);
        }
        Ok(())
    }

    /// The emoji are chosen, here or on the other device: a code leaves the screen at once.
    fn leave_the_code(&self) {
        // (With the flow held: `offer_code` puts a code on screen holding it.)
        let _flow = self.flow();
        self.set(Verification::Starting);
    }

    /// Ends the flow over a code scanned here that is not the right one, or that somebody
    /// else scanned: `reason` for the user here, `code` for the other device.
    async fn refuse(&self, request: &VerificationRequest, reason: String, code: CancelCode) {
        tracing::warn!(flow_id = request.flow_id(), %code, "refusing a verification code");
        self.flow().told = Some(Verification::Cancelled {
            reason,
            by_us: true,
        });
        if let Err(e) = request.cancel_with_code(code).await {
            tracing::warn!("could not tell the other device that a code was refused: {e}");
        }
    }

    /// Ends the flow when the other device could not be told that its code was scanned, or
    /// that the user said yes: the SDK does not say either again, and both would wait.
    async fn unsent(&self, request: &VerificationRequest, e: &matrix_sdk::Error) {
        tracing::warn!("could not send a message about a verification code: {e}");
        let reason = crate::words::t("A message of the verification could not be sent. Ask again");
        self.refuse(request, reason, CancelCode::User).await;
    }

    /// Whether a code that names another flow was shown by another account than the one
    /// `request` is with, by the identity in it.
    async fn of_another_account(
        &self,
        request: &VerificationRequest,
        code: &QrVerificationData,
    ) -> bool {
        let shown_by = match code {
            // (A new device's own code: its own key first, then the account's as it knows it.)
            QrVerificationData::SelfVerificationNoMasterKey(_) => code.second_key(),
            _ => code.first_key(),
        };
        let encryption = self.client.encryption();
        let with = encryption.get_user_identity(request.other_user_id()).await;
        with.ok()
            .flatten()
            .and_then(|with| with.master_key().get_first_key())
            .is_some_and(|with| with != shown_by)
    }

    /// A device begins a comparison, or says that it scanned a code.
    async fn hear_start(&self, event: &ToDeviceKeyVerificationStartEvent) {
        let flow_id = event.content.transaction_id.as_str();
        self.drop_stray_start(&event.sender, flow_id).await;
        self.crossed(&event.sender, flow_id, &event.content.method)
            .await;
    }

    /// The same of another person's device, whose messages come in the room.
    async fn hear_start_in_room(&self, event: &AnySyncMessageLikeEvent) {
        if let AnySyncMessageLikeEvent::KeyVerificationStart(SyncMessageLikeEvent::Original(
            event,
        )) = event
        {
            let flow_id = event.content.relates_to.event_id.as_str();
            self.crossed(&event.sender, flow_id, &event.content.method)
                .await;
        }
    }

    /// Ends the flow when the other device says that it scanned our code while this one
    /// went another way at the same moment: scanned that device's code, or began the
    /// emoji. The SDK leaves such a word alone, and both devices would wait for good. (The
    /// other way round, a comparison begun after a code was scanned, the SDK ends itself:
    /// `follow_request`.)
    async fn crossed(&self, sender: &UserId, flow_id: &str, method: &StartMethod) {
        if !matches!(method, StartMethod::ReciprocateV1(_)) {
            return;
        }
        let request = self.flow().request.clone();
        let Some(request) = request
            .filter(|request| request.flow_id() == flow_id && request.other_user_id() == sender)
        else {
            return;
        };
        let VerificationRequestState::Transitioned { verification } = request.state() else {
            return;
        };
        let crossed = match verification {
            Begun::SasV1(sas) => !sas.is_done() && !sas.is_cancelled(),
            Begun::QrV1(qr) => matches!(qr.state(), QrVerificationState::Reciprocated),
            _ => false,
        };
        if crossed {
            self.end_collided(&request).await;
        }
    }

    /// Ends a flow in which both devices began the comparison and the SDK gave up both
    /// beginnings on this one (see `follow_request`): the user is told why and can ask
    /// again, and the other device hears that it is over.
    async fn end_collided(&self, request: &VerificationRequest) {
        tracing::warn!(
            flow_id = request.flow_id(),
            "both devices began the comparison at once"
        );
        // (What was said already stays: a code refused here right as it is ending looks the same.)
        self.flow().told.get_or_insert_with(Verification::collided);
        if let Err(e) = request.cancel().await {
            tracing::warn!("could not end a verification in which both devices began: {e}");
        }
    }

    /// Goes on with a verification asked for here, now that the other device has accepted it:
    /// with a code possible the users choose; else either side may begin the comparison, and the
    /// one that asked does it here.
    async fn go_on_once_accepted(self: &Arc<Self>, request: &VerificationRequest) {
        let offer = self.offer_code(request).await;
        if matches!(offer, Offer::Impossible) {
            self.set(Verification::Starting);
            // Some apps begin it too, right after accepting (Element X, by what
            // was seen of it). Two beginnings that cross on the way are no harm:
            // the one of the device that comes first in order stands, and the
            // SDK sees to that for a beginning it receives. Not for one it sends:
            // made while the other device's is coming in, ours and theirs are
            // taken for two verifications at once, and the SDK ends both here
            // while the other device waits (see `end_collided`). So theirs gets
            // a moment to come: then it is answered and ours is never made, and
            // if none comes, the other device is not one that begins.
            sleep(THEIR_START_FIRST).await;
        }
        if matches!(offer, Offer::Impossible | Offer::NoCode)
            && let Err(e) = self.begin_emoji(request).await
        {
            tracing::warn!("could not start comparing emoji: {e}");
        }
    }

    async fn follow_request(weak: Weak<Self>, request: VerificationRequest) {
        let in_room = request.room_id().is_some();
        // What has happened to it by now comes first: the changes tell only what follows. A
        // request can be answered, or ended, in the moment it is made.
        let changes = request.changes();
        let changes = stream::iter([request.state()]).chain(changes);
        pin_mut!(changes);
        // (Not before the flow is on screen: `begin_in` holds it until then.)
        if let Some(this) = weak.upgrade() {
            drop(this.flow());
        }
        let mut ready = false;
        while let Some(state) = changes.next().await {
            let nothing_yet = matches!(
                state,
                VerificationRequestState::Created { .. }
                    | VerificationRequestState::Requested { .. }
            );
            // (What happened between the two lines above is told twice.)
            let again = matches!(state, VerificationRequestState::Ready { .. })
                && std::mem::replace(&mut ready, true);
            if nothing_yet || again {
                continue;
            }
            let Some(this) = weak.upgrade() else { return };
            tracing::debug!(?state, flow_id = request.flow_id(), own = %request.own_user_id(), "verification request");
            let over = matches!(
                state,
                VerificationRequestState::Cancelled(_) | VerificationRequestState::Done
            );
            if over {
                // Ended here already, by the user or by `read_late`, which have said what
                // follows: what else is heard about it changes nothing.
                if this.request_is_over(&request) {
                    return;
                }
                this.mark_request_over(&request);
            }
            match state {
                // The other device accepted what we asked for. (What this one accepted goes on
                // in `accept`.)
                VerificationRequestState::Ready { .. } if request.we_started() => {
                    this.go_on_once_accepted(&request).await;
                }
                VerificationRequestState::Transitioned { verification } => {
                    let sas = match verification {
                        Begun::SasV1(sas) => sas,
                        // A code of ours, or one scanned here: `follow_code` has it. But the
                        // SDK ends one that it made in the instant the other device began
                        // the comparison, with that comparison.
                        Begun::QrV1(qr) => {
                            if let QrVerificationState::Cancelled(info) = qr.state()
                                && given_up_by_the_sdk(&request, &info)
                            {
                                this.end_collided(&request).await;
                            }
                            continue;
                        }
                        _ => {
                            tracing::warn!("the other device chose a method this client lacks");
                            continue;
                        }
                    };
                    match sas.state() {
                        // A beginning of the other device's waits for our answer, also in
                        // a verification that we asked for (`we_started` on it says who
                        // asked, not who began: taken for the latter, such a beginning
                        // was never answered, and both devices waited).
                        SasState::Started { .. } => {
                            this.leave_the_code();
                            if let Err(e) = sas.accept().await {
                                tracing::warn!("could not accept the emoji comparison: {e}");
                            }
                            this.compare(sas);
                        }
                        // Ours was being made in the instant theirs came in, after
                        // all: the SDK has ended both here, the request stays as it is
                        // and the other device waits. Nothing would follow; the flow is
                        // ended, with the reason, for both.
                        SasState::Cancelled(info) if given_up_by_the_sdk(&request, &info) => {
                            this.end_collided(&request).await;
                        }
                        // Our own arrives here too, with nothing to answer; `compare`
                        // already has it.
                        _ => {}
                    }
                }
                VerificationRequestState::Cancelled(info) => {
                    let told = this.flow().told.clone();
                    if let Some(told) = told {
                        this.set(told);
                    } else if info.cancel_code().as_str() == UNREAD {
                        this.after_unread(&request);
                    } else if info.cancelled_by_us() && *info.cancel_code() == CancelCode::User {
                        // Nobody here ended it (that is marked as over before it is done):
                        // the SDK did, over two beginnings at once.
                        this.set(Verification::collided());
                    } else {
                        this.set(Verification::cancelled(&info));
                    }
                }
                VerificationRequestState::Done if !request.is_self_verification() => {
                    let (client, user) = (this.client.clone(), request.other_user_id().to_owned());
                    matrix_sdk::executor::spawn(async move { seen_verified(&client, &user).await });
                }
                _ => {}
            }
            if in_room {
                this.nudge().await;
            }
            if over {
                return;
            }
        }
    }

    /// Follows a code of `request`: ours, until the other device has scanned it and is done;
    /// or the other device's, once it has been scanned here.
    async fn follow_code(weak: Weak<Self>, request: VerificationRequest, qr: QrVerification) {
        let in_room = request.room_id().is_some();
        // What has happened to it by now comes first: the changes tell only what follows.
        let changes = qr.changes();
        let changes = stream::iter([qr.state()]).chain(changes);
        pin_mut!(changes);
        while let Some(state) = changes.next().await {
            let Some(this) = weak.upgrade() else { return };
            tracing::debug!(?state, flow_id = request.flow_id(), "verification code");
            let over = matches!(
                state,
                QrVerificationState::Done { .. } | QrVerificationState::Cancelled(_)
            );
            // As in `follow_sas`.
            if !over && this.flow_is_over() {
                continue;
            }
            match state {
                // On screen since `offer_code`; scanned here since `scan_verification_code`.
                QrVerificationState::Started | QrVerificationState::Reciprocated => continue,
                QrVerificationState::Scanned => {
                    this.set(Verification::TheyScanned);
                }
                QrVerificationState::Confirmed => this.set(Verification::Finishing),
                QrVerificationState::Done { .. } => this.set(Verification::Done),
                QrVerificationState::Cancelled(info) => this.code_cancelled(&request, &info).await,
            }
            if in_room {
                this.nudge().await;
            }
            if over {
                return;
            }
        }
    }

    /// What follows the end of a code. Most often the request ended with it, and its
    /// follower says so; the SDK also ends a code by itself.
    async fn code_cancelled(&self, request: &VerificationRequest, info: &CancelInfo) {
        if request.is_cancelled() {
            return;
        }
        if given_up_by_the_sdk(request, info) {
            // With a comparison that the other device began (see `follow_request`).
            self.end_collided(request).await;
            return;
        }
        // The other device's word that it scanned the code came without the code's secret,
        // or in the end there was nothing that it verified: this device ends it, whoever the
        // SDK says did.
        let mut said = Verification::cancelled(info);
        if let Verification::Cancelled { by_us, .. } = &mut said {
            *by_us = true;
        }
        if request.is_done() {
            self.set(said);
            return;
        }
        self.flow().told.get_or_insert(said);
        if let Err(e) = request.cancel_with_code(info.cancel_code().clone()).await {
            tracing::warn!("could not end a verification whose code was refused: {e}");
        }
    }

    fn compare(self: &Arc<Self>, sas: SasVerification) {
        let watcher = Subscription::spawn(Self::follow_sas(Arc::downgrade(self), sas.clone()));
        let mut flow = self.flow();
        flow.sas = Some(sas);
        flow.watchers.push(watcher);
    }

    async fn follow_sas(weak: Weak<Self>, sas: SasVerification) {
        let in_room = sas.room_id().is_some();
        let changes = sas.changes();
        pin_mut!(changes);
        while let Some(state) = changes.next().await {
            let Some(this) = weak.upgrade() else { return };
            tracing::debug!(?state, "emoji comparison");
            let over = matches!(state, SasState::Done { .. } | SasState::Cancelled(_));
            // The request's follower can be ahead: it has seen the end, and what this one
            // still has to tell of the steps before it is old news. (The end itself is
            // told here as well: a "no" in the instant the emoji appeared was once shown
            // as emoji, for good.)
            if !over && this.flow_is_over() {
                continue;
            }
            match state {
                SasState::KeysExchanged { emojis, decimals } => {
                    let emoji = emojis.map_or_else(Vec::new, |shown| {
                        shown
                            .emojis
                            .iter()
                            .map(|e| VerificationEmoji {
                                symbol: e.symbol.to_owned(),
                                description: e.description.to_owned(),
                            })
                            .collect()
                    });
                    let numbers = if emoji.is_empty() {
                        vec![decimals.0, decimals.1, decimals.2]
                    } else {
                        Vec::new()
                    };
                    this.set(Verification::Comparing { emoji, numbers });
                }
                SasState::Confirmed => this.set(Verification::Confirmed),
                SasState::Done { .. } => this.set(Verification::Done),
                // `read_late` and the request's follower say what follows an ending that
                // is theirs to deal with.
                SasState::Cancelled(info)
                    if info.cancel_code().as_str() == UNREAD || this.ending_dealt_with() => {}
                // The request's follower can have said so before, and the user have put it
                // away since: then it is not to come up again. (Looked at and told in one
                // go, for `end_verification` to come before or after.)
                SasState::Cancelled(info) => {
                    let flow = this.flow();
                    if flow.sas.is_some() {
                        this.set(Verification::cancelled(&info));
                    }
                }
                _ => {}
            }
            if in_room {
                this.nudge().await;
            }
            if over {
                return;
            }
        }
    }
}

impl App {
    /// Reports the stage of the device verification now and on every change.
    pub fn subscribe_verification(&self, on_change: Callback<Verification>) -> Subscription {
        let mut stages = self.verifier.stage.subscribe();
        on_change(stages.borrow_and_update().clone());
        Subscription::spawn(async move {
            while stages.changed().await.is_ok() {
                let stage = stages.borrow_and_update().clone();
                on_change(stage);
            }
        })
    }

    /// Asks the account's verified devices to verify this one; the user accepts on one of
    /// them. The request goes to verified devices only, so it is for a new sign-in to make;
    /// a verified device cannot offer this to a new one.
    pub async fn request_verification(&self) -> Result<()> {
        let own = self.client.user_id().ok_or(Error::NotSignedIn)?;
        let encryption = self.client.encryption();
        let known = encryption
            .get_user_identity(own)
            .await
            .map_err(matrix_sdk::Error::from)?;
        let identity = match known {
            Some(identity) => identity,
            // Right after signing in the account's identity has not been fetched yet.
            None => encryption
                .request_user_identity(own)
                .await?
                .ok_or(Error::NoIdentity)?,
        };
        self.end_verification().await;
        let request = identity
            .request_verification_with_methods(self.verifier.methods())
            .await?;
        self.verifier
            .begin(request, None, Verification::self_waiting(&self.client));
        Ok(())
    }

    /// Says whether this device can scan a code that another one shows: whether it has a
    /// camera. Not until the app says so. It counts from the next request on, or the next
    /// answer to one.
    pub fn set_scans_codes(&self, can: bool) {
        self.verifier.scans.store(can, Ordering::Relaxed);
    }

    /// Asks another person to verify with this account; they accept in
    /// their own app. The request travels in the direct chat with them, which is started
    /// if there is none. This device must be verified itself: only then can it vouch.
    pub async fn request_verification_of_person(&self, user_id: &str) -> Result<()> {
        let user = <&UserId>::try_from(user_id)?;
        if Some(user) == self.client.user_id() {
            return Err(Error::OwnAccount);
        }
        let encryption = self.client.encryption();
        let can_vouch = encryption
            .cross_signing_status()
            .await
            .is_some_and(|status| status.has_user_signing);
        if !can_vouch {
            return Err(Error::CannotVouch);
        }
        let room_id = self.start_direct_chat(user_id).await?;
        let room = self.room(&room_id)?;
        // The SDK puts the request in the direct chat it finds by the account data, which
        // can arrive a sync after the room itself.
        for _ in 0..100 {
            if self.client.get_dm_room(user).is_some() {
                break;
            }
            sleep(Duration::from_millis(50)).await;
        }
        if self.client.get_dm_room(user).is_none() {
            tracing::warn!(%user, "the direct chat is not yet known as one; the request may start another");
        }
        settle_members(&room).await;
        self.end_verification().await;
        self.verifier.ask_person(user).await
    }

    /// Accepts the request of another device to verify.
    pub async fn accept_verification(&self) -> Result<()> {
        let request = self.verifier.flow().request.clone();
        let request = request.ok_or(Error::NoVerification)?;
        self.verifier.accept(&request).await
    }

    /// While the choice is between a code and the emoji ([`Verification::Choosing`]): the
    /// user takes the emoji, on both devices.
    pub async fn compare_emoji_instead(&self) -> Result<()> {
        let request = self.verifier.flow().request.clone();
        let request = request.ok_or(Error::NoVerification)?;
        self.verifier.begin_emoji(&request).await
    }

    /// A QR code was scanned here, as the bytes it holds, to verify with. `false` says that
    /// it is none to do with this (a shop's, say): go on scanning. `true` that it has been
    /// dealt with, and the stage says how: [`Verification::WeScanned`] for the right one.
    /// Another one ends the verification on both devices, and says why.
    pub async fn scan_verification_code(&self, code: &[u8]) -> Result<bool> {
        let request = self.verifier.flow().request.clone();
        let request = request.ok_or(Error::NoVerification)?;
        // While the camera was looking, the other device can have scanned our code, chosen
        // the emoji or given up.
        let wanted = matches!(
            *self.verifier.stage.borrow(),
            Verification::Choosing { can_scan: true, .. }
        );
        if !wanted {
            return Ok(true);
        }
        let code = match CodeFor::of(code) {
            CodeFor::Verifying => match QrVerificationData::from_bytes(code) {
                Ok(code) => code,
                Err(_) => return Ok(false),
            },
            CodeFor::SigningIn => {
                let reason = crate::words::t("That is a code to sign in with, not to verify with");
                self.verifier
                    .refuse(&request, reason, CancelCode::User)
                    .await;
                return Ok(true);
            }
            CodeFor::SomethingElse => return Ok(false),
        };
        let scanned = {
            let _sending = self.verifier.sending.lock().await;
            request.scan_qr_code(code.clone()).await
        };
        let refused = match scanned {
            Ok(Some(qr)) => {
                let mut flow = self.verifier.flow();
                let on_screen = flow
                    .request
                    .as_ref()
                    .is_some_and(|now| now.flow_id() == request.flow_id());
                if on_screen && !self.verifier.request_is_over(&request) {
                    self.verifier.set(Verification::WeScanned);
                    self.verifier.follow_in(&mut flow, &request, qr);
                }
                return Ok(true);
            }
            // The flow ended just now.
            Ok(None) => return Ok(true),
            Err(matrix_sdk::Error::QrCodeScanError(refused)) => refused,
            Err(e) => {
                self.verifier.unsent(&request, &e).await;
                return Ok(true);
            }
        };
        let (reason, code) = match *refused {
            ScanError::FlowIdMismatch { .. } => {
                if self.verifier.of_another_account(&request, &code).await {
                    (other_account(), CancelCode::UserMismatch)
                } else {
                    (
                        crate::words::t("That code belongs to another verification. Ask again"),
                        CancelCode::User,
                    )
                }
            }
            ScanError::KeyMismatch { .. } => (mismatch(), CancelCode::KeyMismatch),
            other => {
                tracing::warn!("could not check a verification code: {other}");
                (
                    crate::words::t("That code cannot be checked on this device"),
                    CancelCode::User,
                )
            }
        };
        self.verifier.refuse(&request, reason, code).await;
        Ok(true)
    }

    /// The other device has scanned the code shown here ([`Verification::TheyScanned`]),
    /// and the user says that it says it worked: it is the other one's, then, and no one
    /// else's.
    pub async fn confirm_code_scanned(&self) -> Result<()> {
        let (request, qr) = {
            let flow = self.verifier.flow();
            (flow.request.clone(), flow.qr.clone())
        };
        let request = request.ok_or(Error::NoVerification)?;
        let qr = qr.ok_or(Error::NoVerification)?;
        // (Nothing but a code that has been scanned can be confirmed.)
        let confirmed = {
            let _sending = self.verifier.sending.lock().await;
            qr.confirm().await
        };
        match confirmed {
            Err(e) if !qr.is_done() => self.verifier.unsent(&request, &e).await,
            other => other?,
        }
        Ok(())
    }

    /// The user says that the other device does not say it worked: another device than
    /// theirs may have scanned the code.
    pub async fn deny_code_scanned(&self) -> Result<()> {
        let (request, qr) = {
            let flow = self.verifier.flow();
            (flow.request.clone(), flow.qr.clone())
        };
        let request = request.ok_or(Error::NoVerification)?;
        if qr.is_some_and(|qr| qr.has_been_scanned()) {
            let reason = crate::words::t(
                "The other device does not say that it worked: another one may have scanned the code",
            );
            self.verifier
                .refuse(&request, reason, CancelCode::KeyMismatch)
                .await;
        }
        Ok(())
    }

    /// The user says both devices show the same.
    pub async fn confirm_verification(&self) -> Result<()> {
        let sas = self.verifier.flow().sas.clone();
        let sas = sas.ok_or(Error::NoVerification)?;
        let _sending = self.verifier.sending.lock().await;
        sas.confirm().await?;
        Ok(())
    }

    /// The user says the devices show different things: someone may be in between.
    pub async fn reject_verification(&self) -> Result<()> {
        let sas = self.verifier.flow().sas.clone();
        let sas = sas.ok_or(Error::NoVerification)?;
        let _sending = self.verifier.sending.lock().await;
        sas.mismatch().await?;
        Ok(())
    }

    /// Ends the flow: cancels it if it is still going, and clears its outcome.
    pub async fn end_verification(&self) {
        *self.verifier.again() = Again::default();
        let flow = {
            // Marked as over while the flow is held: see `Verifier::incoming`.
            let mut held = self.verifier.flow();
            if let Some(request) = &held.request {
                self.verifier.mark_request_over(request);
            }
            std::mem::take(&mut *held)
        };
        let in_room = flow
            .request
            .as_ref()
            .is_some_and(|request| request.room_id().is_some());
        if let Some(request) = flow.request
            && !request.is_done()
            && !request.is_cancelled()
            && let Err(e) = request.cancel().await
        {
            tracing::warn!("could not tell the other device that verifying was cancelled: {e}");
        }
        self.verifier.set(Verification::Idle);
        self.verifier.full_rooms.verifying(None).await;
        // Whatever the flow left to send (a cancellation, the signature on the other's
        // identity) goes out now rather than with the encryption sync's next long poll.
        if in_room {
            self.verifier.nudge().await;
        }
        self.verifier.next_in_line();
    }
}

#[cfg(test)]
#[path = "verification_early_tests.rs"]
mod early_tests;

#[cfg(test)]
#[path = "verification_server_tests.rs"]
mod server_tests;

#[cfg(test)]
#[path = "machine_anew_tests.rs"]
mod machine_anew_tests;

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::events::key::verification::cancel::CancelCode;

    use super::{CodeFor, Verification, VerificationCode, why};

    /// The apps put the reason between their own sentence and a full stop. The protocol's own
    /// words were shown there: English in every language, and a sentence that ended twice.
    #[test]
    fn why_a_verification_ended_is_in_the_apps_words() {
        assert_eq!(why(&CancelCode::User), "", "there is no more to say");
        assert_eq!(why(&CancelCode::Timeout), "It took too long. Ask again");
        let tampered = why(&CancelCode::MismatchedSas);
        assert_eq!(why(&CancelCode::MismatchedCommitment), tampered);
        assert_eq!(why(&CancelCode::KeyMismatch), tampered);
        for code in [
            "m.accepted",
            "m.unknown_method",
            "m.unexpected_message",
            "org.example.new",
        ] {
            let said = why(&CancelCode::from(code));
            assert!(!said.is_empty() && !said.ends_with('.'), "{code}: {said:?}");
        }
    }

    #[test]
    fn codes_are_told_apart_by_how_they_begin() {
        let matrix = |mode: u8| [b"MATRIX\x02".as_slice(), &[mode, 0, 3], b"abc"].concat();
        for mode in 0..=2 {
            assert_eq!(CodeFor::of(&matrix(mode)), CodeFor::Verifying);
        }
        for mode in 3..=4 {
            assert_eq!(CodeFor::of(&matrix(mode)), CodeFor::SigningIn);
        }
        let newer = b"IO_ELEMENT_MSC4388\x01\x00rest";
        assert_eq!(CodeFor::of(newer), CodeFor::SigningIn);
        for other in [
            b"".as_slice(),
            b"MATRIX",
            b"MATRIX\x02",
            b"MATRIX\x03\x00",
            &matrix(5),
            b"https://smaltino.org",
        ] {
            assert_eq!(CodeFor::of(other), CodeFor::SomethingElse, "{other:?}");
        }
    }

    #[test]
    fn a_code_prints_without_what_is_in_it() {
        let stage = Verification::Choosing {
            code: Some(VerificationCode(vec![222, 173])),
            can_scan: true,
        };
        let printed = format!("{stage:?}");
        assert!(!printed.contains("222"), "{printed}");
    }
}
