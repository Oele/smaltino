// (smaltino) Not in matrix-sdk-crypto 0.21.0: requests to verify from devices that we
// do not know yet. See vendor/README.md and vendor/matrix-sdk-crypto.patch in the
// smaltino repository.

use std::collections::{HashMap, VecDeque};

use ruma::{
    DeviceId, MilliSecondsSinceUnixEpoch, OwnedDeviceId, OwnedUserId, UserId,
    events::{
        key::verification::request::ToDeviceKeyVerificationRequestEventContent,
        room::message::KeyVerificationRequestEventContent,
    },
};

use super::{FlowId, event_enums::RequestContent};

/// How many requests of one person wait at most, and of everybody together.
const FROM_ONE_AT_MOST: usize = 4;
const KEPT_AT_MOST: usize = 32;

/// The requests to verify that came before the keys of the device they are from, which wait for
/// them; and when each device last asked, by which a request that comes by again is told from a
/// new one.
#[derive(Debug, Default)]
pub(super) struct EarlyRequests {
    /// In the order in which they came.
    waiting: VecDeque<EarlyRequest>,
    /// When the latest request in a room was sent of each device that is known, as its server
    /// says.
    asked: HashMap<(OwnedUserId, OwnedDeviceId), MilliSecondsSinceUnixEpoch>,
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

impl EarlyRequests {
    /// Keeps `request`, in the place of an earlier one of the same device: a device that asks
    /// again has given up on that.
    pub fn keep(&mut self, request: EarlyRequest) {
        self.waiting.retain(|kept| {
            kept.sender != request.sender || kept.device_id() != request.device_id()
        });
        let theirs = self.waiting.iter().filter(|kept| kept.sender == request.sender);
        if theirs.count() >= FROM_ONE_AT_MOST {
            let oldest = self.waiting.iter().position(|kept| kept.sender == request.sender);
            self.waiting.remove(oldest.unwrap_or_default());
        } else if self.waiting.len() >= KEPT_AT_MOST {
            self.waiting.pop_front();
        }
        self.waiting.push_back(request);
    }

    /// Lets go of a request, for having been called off or taken up. Whether it was kept.
    pub fn let_go(&mut self, sender: &UserId, flow_id: &str) -> bool {
        let kept = self.waiting.len();
        self.waiting.retain(|kept| !kept.is(sender, flow_id));
        self.waiting.len() < kept
    }

    pub fn holds(&self, sender: &UserId, flow_id: &str) -> bool {
        self.waiting.iter().any(|kept| kept.is(sender, flow_id))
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

    /// Whether the device has asked again in a room since `sent`. A room's messages can come a
    /// second time, and late; what is sent to a device comes once, in order, with a time that
    /// is only as good as the sender's clock.
    pub fn asked_since(
        &self,
        sender: &UserId,
        device_id: &DeviceId,
        flow_id: &FlowId,
        sent: MilliSecondsSinceUnixEpoch,
    ) -> bool {
        let of_known = self.asked.get(&(sender.to_owned(), device_id.to_owned())).copied();
        let waiting = self
            .waiting
            .iter()
            .filter(|kept| kept.sender == sender && kept.device_id() == device_id)
            .map(|kept| kept.sent);

        flow_id.room_id().is_some() && of_known.into_iter().chain(waiting).any(|last| last > sent)
    }

    /// Lets go of what is too old by now to matter, as `stands` says of when it was sent.
    pub fn let_go_of_old(&mut self, stands: impl Fn(MilliSecondsSinceUnixEpoch) -> bool) {
        self.waiting.retain(|kept| stands(kept.sent));
        self.asked.retain(|_, sent| stands(*sent));
    }
}
