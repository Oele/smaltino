// (smaltino) Not in matrix-sdk-crypto 0.21.0: requests to verify from devices that we
// do not know yet, and what is remembered of those that are over. See vendor/README.md
// and vendor/matrix-sdk-crypto.patch in the smaltino repository.

use std::collections::{HashMap, VecDeque};

use ruma::{
    DeviceId, MilliSecondsSinceUnixEpoch, OwnedDeviceId, OwnedUserId, UserId,
    events::{
        key::verification::request::ToDeviceKeyVerificationRequestEventContent,
        room::message::KeyVerificationRequestEventContent,
    },
};

use super::{FlowId, event_enums::RequestContent};

/// How many requests of one person wait at most, and of everybody but our user together. What
/// is said of requests that are not here ([`EarlyRequests::over`]) is kept as sparingly.
const WAITING: AtMost = AtMost { of_one: 4, of_others: 32 };

/// How many requests that were here and have ended are remembered.
const ENDED: AtMost = AtMost { of_one: 8, of_others: 64 };

/// How much is kept of one person, and of everybody but our user together.
#[derive(Clone, Copy)]
struct AtMost {
    of_one: usize,
    of_others: usize,
}

/// The requests to verify that came before the keys of the device they are from, which wait for
/// them; and what a request that comes by again, or late, is told from a new one by.
#[derive(Debug)]
pub(super) struct EarlyRequests {
    own_user_id: OwnedUserId,
    /// In the order in which they came.
    waiting: VecDeque<EarlyRequest>,
    /// When the latest request in a room was sent of each device that is known, as its server
    /// says.
    asked: HashMap<(OwnedUserId, OwnedDeviceId), MilliSecondsSinceUnixEpoch>,
    /// Requests that are over though they were never taken up here: called off, or answered on
    /// another device of our user's. In the order in which that was heard.
    over: VecDeque<Over>,
}

/// A request to verify from a device that we do not know yet.
#[derive(Clone, Debug)]
pub(super) struct EarlyRequest {
    pub sender: OwnedUserId,
    pub flow_id: FlowId,
    pub sent: MilliSecondsSinceUnixEpoch,
    content: Content,
}

#[derive(Clone, Debug)]
enum Content {
    ToDevice(ToDeviceKeyVerificationRequestEventContent),
    Room(KeyVerificationRequestEventContent),
}

/// Whose word it is that the request `flow_id` is over, and since when we have it.
#[derive(Debug)]
struct Over {
    said_by: OwnedUserId,
    flow_id: FlowId,
    heard: MilliSecondsSinceUnixEpoch,
}

impl EarlyRequest {
    pub fn new(
        sender: &UserId,
        flow_id: FlowId,
        content: &RequestContent<'_>,
        sent: MilliSecondsSinceUnixEpoch,
    ) -> Self {
        let content = match *content {
            RequestContent::ToDevice(content) => Content::ToDevice(content.clone()),
            RequestContent::Room(content) => Content::Room(content.clone()),
        };
        Self { sender: sender.to_owned(), flow_id, sent, content }
    }

    pub fn content(&self) -> RequestContent<'_> {
        match &self.content {
            Content::ToDevice(content) => content.into(),
            Content::Room(content) => content.into(),
        }
    }

    pub fn device_id(&self) -> &DeviceId {
        match &self.content {
            Content::ToDevice(content) => &content.from_device,
            Content::Room(content) => &content.from_device,
        }
    }

    fn is(&self, sender: &UserId, flow_id: &str) -> bool {
        self.sender == sender && self.flow_id.as_str() == flow_id
    }
}

/// What is kept here of what others send, whoever they are.
trait Sent {
    fn by(&self) -> &UserId;
    /// Whether it was sent in a room, which takes being in one with our user. Anybody can
    /// send to a device.
    fn in_room(&self) -> bool;
}

impl Sent for EarlyRequest {
    fn by(&self) -> &UserId {
        &self.sender
    }

    fn in_room(&self) -> bool {
        self.flow_id.room_id().is_some()
    }
}

impl Sent for Over {
    fn by(&self) -> &UserId {
        &self.said_by
    }

    fn in_room(&self) -> bool {
        self.flow_id.room_id().is_some()
    }
}

impl Sent for EndedRequest {
    fn by(&self) -> &UserId {
        &self.with
    }

    fn in_room(&self) -> bool {
        self.flow_id.room_id().is_some()
    }
}

/// A request that has ended and was removed, and who it was with.
#[derive(Clone, Debug)]
pub(super) struct EndedRequest {
    pub with: OwnedUserId,
    pub flow_id: FlowId,
}

impl EndedRequest {
    /// Adds this to those that are remembered. However many requests somebody makes, those of
    /// others stay known.
    pub fn remember_in(self, ended: &mut VecDeque<Self>, own_user_id: &UserId) {
        put(ended, self, ENDED, own_user_id);
    }
}

/// Puts `new` last in `kept`, in the place of the oldest where there are enough: of the same
/// person's, where they have their share; else of others', and of those first one that was not
/// sent in a room, which cannot take the place of one that was. Our user's own make room for
/// nobody else's.
fn put<T: Sent>(kept: &mut VecDeque<T>, new: T, at_most: AtMost, own_user_id: &UserId) {
    let of_others = |kept: &T| kept.by() != own_user_id;
    let theirs = |kept: &T| kept.by() == new.by();

    if kept.iter().filter(|kept| theirs(kept)).count() >= at_most.of_one {
        let oldest = kept.iter().position(theirs);
        kept.remove(oldest.unwrap_or_default());
    } else if of_others(&new)
        && kept.iter().filter(|kept| of_others(kept)).count() >= at_most.of_others
    {
        let stranger = kept.iter().position(|kept| of_others(kept) && !kept.in_room());
        let oldest = || new.in_room().then(|| kept.iter().position(of_others)).flatten();
        let Some(goes) = stranger.or_else(oldest) else { return };
        kept.remove(goes);
    }

    kept.push_back(new);
}

impl EarlyRequests {
    pub fn new(own_user_id: &UserId) -> Self {
        Self {
            own_user_id: own_user_id.to_owned(),
            waiting: Default::default(),
            asked: Default::default(),
            over: Default::default(),
        }
    }

    /// Keeps `request`, in the place of an earlier one of the same device: a device that asks
    /// again has given up on that. (Not one that is of the past itself: see
    /// [`EarlyRequests::is_of_the_past`], to be asked first and under the same lock.)
    pub fn keep(&mut self, request: EarlyRequest) {
        self.waiting.retain(|kept| {
            kept.sender != request.sender || kept.device_id() != request.device_id()
        });
        put(&mut self.waiting, request, WAITING, &self.own_user_id);
    }

    /// Lets go of a request that is taken up. Whether it was kept.
    pub fn let_go(&mut self, sender: &UserId, flow_id: &str) -> bool {
        let kept = self.waiting.len();
        self.waiting.retain(|kept| !kept.is(sender, flow_id));
        self.waiting.len() < kept
    }

    /// Whether the request waits, and still `stands` by when it was sent.
    pub fn holds(
        &self,
        sender: &UserId,
        flow_id: &str,
        stands: impl Fn(MilliSecondsSinceUnixEpoch) -> bool,
    ) -> bool {
        self.waiting.iter().any(|kept| kept.is(sender, flow_id) && stands(kept.sent))
    }

    /// Those that wait, the latest first.
    pub fn latest_first(&self) -> Vec<EarlyRequest> {
        self.waiting.iter().rev().cloned().collect()
    }

    /// Notes that a device that is known asked at `sent`.
    pub fn note_asked(
        &mut self,
        sender: &UserId,
        device_id: &DeviceId,
        flow_id: &FlowId,
        sent: MilliSecondsSinceUnixEpoch,
    ) {
        if flow_id.room_id().is_some() {
            let last = self.asked.entry((sender.to_owned(), device_id.to_owned())).or_insert(sent);
            *last = sent.max(*last);
        }
    }

    /// `said_by` sent a message that follows the request `flow_id`, which is not among those
    /// that this device has taken up. So it is over for this device: it was called off, or our
    /// user has answered it on another one. That is so if the one who asked says it, or our
    /// user. A request that waits is let go of; and one that is yet to come (its key can be
    /// late, and a room's messages can come by a second time) is known by it.
    pub fn note_over(&mut self, said_by: &UserId, flow_id: &FlowId) {
        let waiting = self.waiting.len();
        let ours = said_by == self.own_user_id;
        self.waiting.retain(|kept| kept.flow_id != *flow_id || !(ours || kept.sender == said_by));
        let waited = self.waiting.len() < waiting;

        // What is sent to a device comes once, and in order.
        let can_come = waited || flow_id.room_id().is_some();
        let known = self.over.iter().any(|over| over.said_by == said_by && over.flow_id == *flow_id);
        if can_come && !known {
            let over = Over {
                said_by: said_by.to_owned(),
                flow_id: flow_id.to_owned(),
                heard: MilliSecondsSinceUnixEpoch::now(),
            };
            put(&mut self.over, over, WAITING, &self.own_user_id);
        }
    }

    /// Whether a request that comes in is one of the past: over as far as we have heard
    /// ([`EarlyRequests::note_over`]), or of a device that has asked again in a room since
    /// `sent`. A room's messages can come a second time, and late; what is sent to a device
    /// comes once, in order, with a time that is only as good as the sender's clock.
    pub fn is_of_the_past(
        &self,
        sender: &UserId,
        device_id: &DeviceId,
        flow_id: &FlowId,
        sent: MilliSecondsSinceUnixEpoch,
    ) -> bool {
        let over = self.over.iter().any(|over| {
            over.flow_id == *flow_id
                && (over.said_by == sender || over.said_by == self.own_user_id)
        });
        let of_known = self.asked.get(&(sender.to_owned(), device_id.to_owned())).copied();
        let waiting = self
            .waiting
            .iter()
            .filter(|kept| kept.sender == sender && kept.device_id() == device_id)
            .map(|kept| kept.sent);
        let asked_since = flow_id.room_id().is_some()
            && of_known.into_iter().chain(waiting).any(|last| last > sent);

        over || asked_since
    }

    /// Lets go of what is too old by now to matter, as `stands` says of when it was sent.
    pub fn let_go_of_old(&mut self, stands: impl Fn(MilliSecondsSinceUnixEpoch) -> bool) {
        self.waiting.retain(|kept| stands(kept.sent));
        self.asked.retain(|_, sent| stands(*sent));
        self.over.retain(|over| stands(over.heard));
    }
}
