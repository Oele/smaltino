// Copyright 2020 The Matrix.org Foundation C.I.C.
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// Changed for smaltino on 2026-12-01: what is due for the other side while our
// MAC is on its way can wait for it (`Sas::hold_until_mac_sent`); a start in a request that
// has ended here is ignored also once the request is gone (`ended_requests`). And on
// 2026-12-26: a request from a device that we do not know yet waits for its keys, and one
// that is over for this device, or was asked again since, is ignored when it comes by again
// (`early_requests`); a request that is done does not have the next one cancelled. See
// vendor/README.md and vendor/matrix-sdk-crypto.patch in the smaltino repository.

use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
};

use matrix_sdk_common::locks::RwLock as StdRwLock;
use ruma::{
    DeviceId, EventId, MilliSecondsSinceUnixEpoch, OwnedDeviceId, OwnedUserId, RoomId,
    SecondsSinceUnixEpoch, TransactionId, UInt, UserId,
    events::{
        AnyToDeviceEvent, AnyToDeviceEventContent, ToDeviceEvent,
        key::verification::VerificationMethod,
    },
    serde::Raw,
    uint,
};
use tokio::sync::Mutex;
use tracing::{Span, debug, info, instrument, trace, warn};

use super::{
    FlowId, Verification, VerificationResult, VerificationStore,
    cache::{RequestInfo, VerificationCache},
    early_requests::{EarlyRequest, EarlyRequests, EndedRequest},
    event_enums::{AnyEvent, AnyVerificationContent, OutgoingContent},
    requests::VerificationRequest,
    sas::Sas,
};
use crate::{
    DeviceData, OtherUserIdentityData,
    olm::{PrivateCrossSigningIdentity, StaticAccountData},
    store::{CryptoStoreError, CryptoStoreWrapper},
    types::requests::{
        OutgoingRequest, OutgoingVerificationRequest, RoomMessageRequest, ToDeviceRequest,
    },
};

#[derive(Clone, Debug)]
pub struct VerificationMachine {
    pub(crate) store: VerificationStore,
    verifications: VerificationCache,
    requests: Arc<StdRwLock<HashMap<OwnedUserId, HashMap<String, VerificationRequest>>>>,
    /// The other user and the flow ID of the latest requests that were done or cancelled
    /// and then removed by [`VerificationMachine::garbage_collect`], newest last; of each
    /// user a few.
    ///
    /// A start of the other device's can arrive after its request has ended here, as when
    /// we cancel a request and send a new one while the other device is accepting the
    /// first. While the request is kept, `VerificationRequest::receive_start` ignores such
    /// a start; once the request was removed, the start was taken for one without a
    /// request (the kind MSC3122 deprecated) and a SAS was made of it. That SAS counted as
    /// a verification going on with the user, and when the start in the new request came
    /// in the same sync response, `VerificationCache::insert` cancelled both.
    ended_requests: Arc<StdRwLock<VecDeque<EndedRequest>>>,
    /// (smaltino) The requests from devices that we do not know yet.
    early_requests: Arc<StdRwLock<EarlyRequests>>,
}

impl VerificationMachine {
    pub(crate) fn new(
        account: StaticAccountData,
        identity: Arc<Mutex<PrivateCrossSigningIdentity>>,
        store: Arc<CryptoStoreWrapper>,
    ) -> Self {
        let early_requests = EarlyRequests::new(&account.user_id);
        Self {
            store: VerificationStore { account, private_identity: identity, inner: store },
            verifications: VerificationCache::new(),
            requests: Default::default(),
            ended_requests: Default::default(),
            early_requests: Arc::new(StdRwLock::new(early_requests)),
        }
    }

    /// Whether `flow_id` is that of a request with `user_id` that has ended and was
    /// removed (see [`VerificationMachine::ended_requests`]).
    fn request_has_ended(&self, user_id: &UserId, flow_id: &str) -> bool {
        let ended_requests = self.ended_requests.read();
        ended_requests.iter().any(|r| r.with == user_id && r.flow_id.as_str() == flow_id)
    }

    /// (smaltino) Takes over from `previous`, in whose place this machine comes, the requests
    /// that wait for keys, and what it remembers of those that are over: that is in memory
    /// alone. (Those that it has taken up stay behind. They work with its store.)
    pub fn take_over_requests(&self, previous: &Self) {
        std::mem::swap(
            &mut *self.early_requests.write(),
            &mut *previous.early_requests.write(),
        );
        std::mem::swap(
            &mut *self.ended_requests.write(),
            &mut *previous.ended_requests.write(),
        );
    }

    /// (smaltino) Whether the request `flow_id` of `user_id` waits here for the keys of the
    /// device it is from. Where they have come in, it is taken up by the time this returns,
    /// and waits no more.
    pub async fn is_request_waiting(
        &self,
        user_id: &UserId,
        flow_id: &str,
    ) -> Result<bool, CryptoStoreError> {
        let holds =
            || self.early_requests.read().holds(user_id, flow_id, Self::is_timestamp_valid);
        if !holds() {
            return Ok(false);
        }
        self.take_up_early_requests(Some(user_id)).await?;

        Ok(holds())
    }

    /// (smaltino) Takes up the requests that wait for the keys of the device they are from,
    /// where that device is known by now: to be called when keys have come in. Those of
    /// everybody, or of one person.
    ///
    /// Of one person's the latest is taken up, and none while another verification with them
    /// is going on: that one is not to end for a request that comes in its midst out of the
    /// past. Whoever asked is told, as they are where a request comes in the midst of another.
    pub(crate) async fn take_up_early_requests(
        &self,
        of: Option<&UserId>,
    ) -> Result<(), CryptoStoreError> {
        let mut waiting = {
            let mut early_requests = self.early_requests.write();
            early_requests.let_go_of_old(Self::is_timestamp_valid);
            early_requests.latest_first()
        };
        waiting.retain(|early| of.is_none_or(|of| early.sender == of));

        for early in waiting {
            let device_id = early.device_id();
            let Some(device_data) = self.store.get_device(&early.sender, device_id).await? else {
                continue;
            };

            // Held until the request is there, so that a cancellation that comes in now finds
            // one or the other.
            let mut early_requests = self.early_requests.write();
            if !early_requests.let_go(&early.sender, early.flow_id.as_str()) {
                // Called off in the meantime, or taken up.
                continue;
            }

            // The device can have become known in another way than by an answer about keys, and
            // have asked again since.
            let flow_id = early.flow_id.as_str();
            if self.request_has_ended(&early.sender, flow_id)
                || early_requests.is_of_the_past(
                    &early.sender,
                    device_id,
                    &early.flow_id,
                    early.sent,
                )
            {
                debug!(sender = ?early.sender, flow_id, "A request that waited is of the past");
                continue;
            }

            let request = VerificationRequest::from_request(
                self.verifications.clone(),
                self.store.clone(),
                &early.sender,
                early.flow_id.clone(),
                &early.content(),
                device_data,
            );
            if self.get_requests(&early.sender).iter().any(|r| !r.is_cancelled() && !r.is_done()) {
                info!(sender = ?early.sender, flow_id, "Calling off a request that waited");
                early_requests.note_over(&early.sender, &early.flow_id);
                if let Some(r) = request.cancel() {
                    self.verifications.add_request(r.into());
                }
                continue;
            }

            info!(sender = ?early.sender, flow_id, "Taking up a request whose device is known now");
            early_requests.note_asked(&early.sender, device_id, &early.flow_id, early.sent);
            self.insert_request(request);
        }

        Ok(())
    }

    /// (smaltino) Hears of a message that follows a request, whatever it says, for the
    /// requests that this device has not taken up: see [`EarlyRequests::note_over`]. And if it
    /// is our user's, for one that this device has, and has not answered.
    fn hear_what_follows(&self, event: &AnyEvent<'_>, flow_id: &FlowId) {
        // (What was sent longer ago than a request stands is about none that could come.)
        if event.timestamp().is_some_and(|sent| !Self::is_timestamp_valid(sent)) {
            return;
        }

        // Held while we look whether it is one of those we have, as where one is taken up.
        let mut early_requests = self.early_requests.write();
        // (By the whole of the flow ID. Anybody can make a request under the ID that somebody
        // else's has in a room.)
        let sender = event.sender();
        let is_ours = sender == self.own_user_id() && event.is_room_event();
        let request = if is_ours {
            // (Kept by who the request is with, which our own messages do not say.)
            let requests = self.requests.read();
            let of_the_id = requests.values().filter_map(|r| r.get(flow_id.as_str()));
            of_the_id.into_iter().find(|r| r.flow_id() == flow_id).cloned()
        } else {
            self.get_request(sender, flow_id.as_str()).filter(|r| r.flow_id() == flow_id)
        };
        if let Some(request) = request {
            if is_ours {
                request.answered_elsewhere();
            }
            return;
        }

        let has_ended = {
            let ended_requests = self.ended_requests.read();
            ended_requests.iter().any(|r| r.flow_id == *flow_id && (is_ours || r.with == sender))
        };
        if !has_ended {
            early_requests.note_over(sender, flow_id);
        }
    }

    pub(crate) fn own_user_id(&self) -> &UserId {
        &self.store.account.user_id
    }

    pub(crate) fn own_device_id(&self) -> &DeviceId {
        &self.store.account.device_id
    }

    #[instrument(skip(self), fields(flow_id))]
    pub(crate) fn request_to_device_verification(
        &self,
        user_id: &UserId,
        recipient_devices: Vec<OwnedDeviceId>,
        methods: Option<Vec<VerificationMethod>>,
    ) -> (VerificationRequest, OutgoingVerificationRequest) {
        let flow_id = FlowId::from(TransactionId::new());
        Span::current().record("flow_id", flow_id.as_str());

        info!("Creating new to-device VerificationRequest to track sent to-device message");

        let verification = VerificationRequest::new(
            self.verifications.clone(),
            self.store.clone(),
            flow_id,
            user_id,
            recipient_devices,
            methods,
        );

        self.insert_request(verification.clone());

        let request = verification.request_to_device();

        (verification, request.into())
    }

    #[instrument(skip_all, fields(other_user_id=?identity.user_id(), flow_id, methods))]
    pub fn request_verification(
        &self,
        identity: &OtherUserIdentityData,
        room_id: &RoomId,
        request_event_id: &EventId,
        methods: Option<Vec<VerificationMethod>>,
    ) -> VerificationRequest {
        let flow_id = FlowId::InRoom(room_id.to_owned(), request_event_id.to_owned());
        Span::current().record("flow_id", flow_id.as_str());

        info!("Creating new in-room VerificationRequest to track sent event {request_event_id}");

        let request = VerificationRequest::new(
            self.verifications.clone(),
            self.store.clone(),
            flow_id,
            identity.user_id(),
            vec![],
            methods,
        );

        self.insert_request(request.clone());

        request
    }

    pub async fn start_sas(
        &self,
        device: DeviceData,
    ) -> Result<(Sas, OutgoingVerificationRequest), CryptoStoreError> {
        let identities = self.store.get_identities(device.clone()).await?;
        let (sas, content) = Sas::start(identities, TransactionId::new(), true, None, None);

        let request = match content {
            OutgoingContent::Room(r, c) => {
                RoomMessageRequest { room_id: r, txn_id: TransactionId::new(), content: c }.into()
            }
            OutgoingContent::ToDevice(c) => {
                let request = ToDeviceRequest::with_id(
                    device.user_id(),
                    device.device_id().to_owned(),
                    &c,
                    TransactionId::new(),
                );

                self.verifications.insert_sas(sas.clone());

                request.into()
            }
        };

        Ok((sas, request))
    }

    pub fn get_request(
        &self,
        user_id: &UserId,
        flow_id: impl AsRef<str>,
    ) -> Option<VerificationRequest> {
        self.requests.read().get(user_id)?.get(flow_id.as_ref()).cloned()
    }

    pub fn get_requests(&self, user_id: &UserId) -> Vec<VerificationRequest> {
        self.requests.read().get(user_id).map(|v| v.values().cloned().collect()).unwrap_or_default()
    }

    /// Add a new `VerificationRequest` object to the cache. If there are any
    /// existing requests with this user (and different flow_id), both the
    /// existing and new request will be cancelled.
    fn insert_request(&self, request: VerificationRequest) {
        if let Some(r) = self.get_request(request.other_user(), request.flow_id().as_str()) {
            debug!(flow_id = r.flow_id().as_str(), "Ignoring known verification request",);
            return;
        }

        let mut requests = self.requests.write();
        let user_requests = requests.entry(request.other_user().to_owned()).or_default();

        // Cancel all the old verifications requests as well as the new one we
        // have for this user if someone tries to have two verifications going
        // on at once.
        for old_verification in user_requests.values_mut() {
            // (smaltino) Nor one that is done and was not removed yet.
            if !old_verification.is_cancelled() && !old_verification.is_done() {
                warn!(
                    user_id = ?request.other_user(),
                    old_flow_id = old_verification.flow_id().as_str(),
                    new_flow_id = request.flow_id().as_str(),
                    "Received a new verification request whilst another request \
                    with the same user is ongoing. Cancelling both requests."
                );

                if let Some(r) = old_verification.cancel() {
                    self.verifications.add_request(r.into())
                }

                if let Some(r) = request.cancel() {
                    self.verifications.add_request(r.into())
                }
            }
        }

        // We still want to add the new verification request, in case users want
        // to inspect the verification object a matching
        // `m.key.verification.request` produced.
        user_requests.insert(request.flow_id().as_str().to_owned(), request);
    }

    pub fn get_verification(&self, user_id: &UserId, flow_id: &str) -> Option<Verification> {
        self.verifications.get(user_id, flow_id)
    }

    pub fn get_sas(&self, user_id: &UserId, flow_id: &str) -> Option<Box<Sas>> {
        self.verifications.get_sas(user_id, flow_id)
    }

    fn is_timestamp_valid(timestamp: MilliSecondsSinceUnixEpoch) -> bool {
        // The event should be ignored if the event is older than 10 minutes
        let old_timestamp_threshold: UInt = uint!(600);
        // The event should be ignored if the event is 5 minutes or more into
        // the future.
        let timestamp_threshold: UInt = uint!(300);

        let timestamp = timestamp.as_secs();
        let now = SecondsSinceUnixEpoch::now().get();

        !(now.saturating_sub(timestamp) > old_timestamp_threshold
            || timestamp.saturating_sub(now) > timestamp_threshold)
    }

    fn queue_up_content(
        &self,
        recipient: &UserId,
        recipient_device: &DeviceId,
        content: OutgoingContent,
        request_id: Option<RequestInfo>,
    ) {
        self.verifications.queue_up_content(recipient, recipient_device, content, request_id)
    }

    pub fn mark_request_as_sent(&self, request_id: &TransactionId) {
        self.verifications.mark_request_as_sent(request_id);
    }

    pub fn outgoing_messages(&self) -> Vec<OutgoingRequest> {
        self.verifications.outgoing_requests()
    }

    pub fn garbage_collect(&self) -> Vec<Raw<AnyToDeviceEvent>> {
        let mut events = vec![];

        self.early_requests.write().let_go_of_old(Self::is_timestamp_valid);

        let mut requests: Vec<OutgoingVerificationRequest> = {
            let mut requests = self.requests.write();

            let mut ended_requests = self.ended_requests.write();
            for user_verification in requests.values_mut() {
                user_verification.retain(|_, v| {
                    let ended = v.is_done() || v.is_cancelled();
                    if ended {
                        let with = v.other_user().to_owned();
                        let request = EndedRequest { with, flow_id: v.flow_id().to_owned() };
                        request.remember_in(&mut ended_requests, self.own_user_id());
                    }
                    !ended
                });
            }
            drop(ended_requests);
            requests.retain(|_, v| !v.is_empty());

            requests.values().flatten().filter_map(|(_, v)| v.cancel_if_timed_out()).collect()
        };

        requests.extend(self.verifications.garbage_collect());

        for request in requests {
            if let Ok(OutgoingContent::ToDevice(to_device)) = request.clone().try_into()
                && let AnyToDeviceEventContent::KeyVerificationCancel(content) = *to_device
            {
                let event = ToDeviceEvent::new(self.own_user_id().to_owned(), content);

                events.push(
                    Raw::new(&event)
                        .expect("Failed to serialize m.key_verification.cancel event")
                        .cast(),
                );
            }

            self.verifications.add_verification_request(request)
        }

        events
    }

    async fn mark_sas_as_done(
        &self,
        sas: &Sas,
        out_content: Option<OutgoingContent>,
    ) -> Result<(), CryptoStoreError> {
        match sas.mark_as_done().await? {
            VerificationResult::Ok => {
                if let Some(c) = out_content.and_then(|c| sas.unless_behind_mac(c)) {
                    self.queue_up_content(sas.other_user_id(), sas.other_device_id(), c, None);
                }
            }
            VerificationResult::Cancel(c) => {
                if let Some(r) = sas.cancel_with_code(c) {
                    self.verifications.add_request(r.into());
                }
            }
            VerificationResult::SignatureUpload(r) => {
                self.verifications.add_request(r.into());

                if let Some(c) = out_content.and_then(|c| sas.unless_behind_mac(c)) {
                    self.queue_up_content(sas.other_user_id(), sas.other_device_id(), c, None);
                }
            }
        }

        Ok(())
    }

    #[instrument(skip_all, fields(flow_id))]
    pub async fn receive_any_event(
        &self,
        event: impl Into<AnyEvent<'_>>,
    ) -> Result<(), CryptoStoreError> {
        let event = event.into();

        let Ok(flow_id) = FlowId::try_from(&event) else {
            // This isn't a verification event, return early.
            return Ok(());
        };
        Span::current().record("flow_id", flow_id.as_str());

        let flow_id_mismatch = || {
            warn!(
                flow_id = flow_id.as_str(),
                "Received a verification event with a mismatched flow id, \
                 the verification object was created for a in-room \
                 verification but an event was received over to-device \
                 messaging or vice versa"
            );
        };

        let event_sent_from_us = |event: &AnyEvent<'_>, from_device: &DeviceId| {
            if event.sender() == self.store.account.user_id {
                from_device == self.store.account.device_id || event.is_room_event()
            } else {
                false
            }
        };

        let Some(content) = event.verification_content() else { return Ok(()) };
        if !matches!(content, AnyVerificationContent::Request(_)) {
            self.hear_what_follows(&event, &flow_id);
        }
        match &content {
            AnyVerificationContent::Request(r) => {
                info!(
                    sender = ?event.sender(),
                    from_device = r.from_device().as_str(),
                    "Received a new verification request",
                );

                let Some(timestamp) = event.timestamp() else {
                    warn!(
                        from_device = r.from_device().as_str(),
                        "The key verification request didn't contain a valid timestamp"
                    );
                    return Ok(());
                };

                if !Self::is_timestamp_valid(timestamp) {
                    info!(
                        from_device = r.from_device().as_str(),
                        ?timestamp,
                        "The received verification request was too old or too far into the future",
                    );
                    return Ok(());
                }

                if event_sent_from_us(&event, r.from_device()) {
                    trace!(
                        from_device = r.from_device().as_str(),
                        "The received verification request was sent by us, ignoring it",
                    );
                    return Ok(());
                }

                // In-room requests are visible to every room member, but only
                // the user named in `to` should act on them.
                if let Some(to) = r.to()
                    && to != self.store.account.user_id
                {
                    trace!(
                        from_device = r.from_device().as_str(),
                        ?to,
                        "The received verification request isn't intended for us, ignoring it",
                    );
                    return Ok(());
                }

                let device_data = self.store.get_device(event.sender(), r.from_device()).await?;

                // (smaltino) From here on nothing else comes in between, as it can while the
                // store is asked: held until the request is with the others, or kept.
                let is_kept = {
                    let mut early_requests = self.early_requests.write();

                    // A room's messages can come by a second time, and late. A new request made
                    // of one of the past would end the one that is going on.
                    if self.request_has_ended(event.sender(), flow_id.as_str())
                        || early_requests.is_of_the_past(
                            event.sender(),
                            r.from_device(),
                            &flow_id,
                            timestamp,
                        )
                    {
                        info!(
                            from_device = r.from_device().as_str(),
                            "The received verification request has ended or was asked again \
                             since, ignoring it",
                        );
                        return Ok(());
                    }

                    if let Some(device_data) = device_data {
                        early_requests.note_asked(
                            event.sender(),
                            r.from_device(),
                            &flow_id,
                            timestamp,
                        );
                        self.insert_request(VerificationRequest::from_request(
                            self.verifications.clone(),
                            self.store.clone(),
                            event.sender(),
                            flow_id,
                            r,
                            device_data,
                        ));
                        false
                    } else {
                        // 0.21.0 ignores the request here.
                        warn!(
                            "Could not retrieve the device data for the incoming verification \
                             request, keeping it until the device is known"
                        );
                        early_requests.keep(EarlyRequest::new(
                            event.sender(),
                            flow_id,
                            r,
                            timestamp,
                        ));
                        true
                    }
                };

                if is_kept {
                    // The keys can have come in since we looked.
                    Box::pin(self.take_up_early_requests(Some(event.sender()))).await?;
                }
            }
            AnyVerificationContent::Cancel(c) => {
                if let Some(verification) = self.get_request(event.sender(), flow_id.as_str()) {
                    verification.receive_cancel(event.sender(), c);
                }

                if let Some(verification) = self.get_verification(event.sender(), flow_id.as_str())
                {
                    match verification {
                        Verification::SasV1(sas) => {
                            // This won't produce an outgoing content
                            let _ = sas.receive_any_event(event.sender(), &content);
                        }
                        #[cfg(feature = "qrcode")]
                        Verification::QrV1(qr) => qr.receive_cancel(event.sender(), c),
                    }
                }
            }
            AnyVerificationContent::Ready(c) => {
                let Some(request) = self.get_request(event.sender(), flow_id.as_str()) else {
                    return Ok(());
                };

                if request.flow_id() == &flow_id {
                    if let Some(device_data) =
                        self.store.get_device(event.sender(), c.from_device()).await?
                    {
                        request.receive_ready(event.sender(), c, device_data);
                    } else {
                        warn!("Could not retrieve the data for the accepting device, ignoring it");
                    }
                } else {
                    flow_id_mismatch();
                }
            }
            AnyVerificationContent::Start(c) => {
                if let Some(request) = self.get_request(event.sender(), flow_id.as_str()) {
                    if request.flow_id() == &flow_id {
                        Box::pin(request.receive_start(event.sender(), c)).await?
                    } else {
                        flow_id_mismatch();
                    }
                } else if self.request_has_ended(event.sender(), flow_id.as_str()) {
                    // As `VerificationRequest::receive_start` does while the request is
                    // still kept.
                    warn!(
                        sender = ?event.sender(),
                        device_id = c.from_device().as_str(),
                        "Received a key verification start event for a request that has ended, \
                         ignoring it"
                    );
                } else if let FlowId::ToDevice(_) = flow_id {
                    // TODO remove this soon, this has been deprecated by
                    // MSC3122
                    // https://github.com/matrix-org/matrix-doc/pull/3122
                    if let Some(device) =
                        self.store.get_device(event.sender(), c.from_device()).await?
                    {
                        let identities = self.store.get_identities(device).await?;

                        match Sas::from_start_event(flow_id, c, identities, None, false) {
                            Ok(sas) => {
                                self.verifications.insert_sas(sas);
                            }
                            Err(cancellation) => self.queue_up_content(
                                event.sender(),
                                c.from_device(),
                                cancellation,
                                None,
                            ),
                        }
                    }
                }
            }
            AnyVerificationContent::Accept(_) | AnyVerificationContent::Key(_) => {
                let Some(sas) = self.get_sas(event.sender(), flow_id.as_str()) else {
                    return Ok(());
                };

                if sas.flow_id() != &flow_id {
                    flow_id_mismatch();
                    return Ok(());
                }

                let Some((content, request_info)) = sas.receive_any_event(event.sender(), &content)
                else {
                    return Ok(());
                };

                self.queue_up_content(
                    sas.other_user_id(),
                    sas.other_device_id(),
                    content,
                    request_info,
                );
            }
            AnyVerificationContent::Mac(_) => {
                let Some(s) = self.get_sas(event.sender(), flow_id.as_str()) else { return Ok(()) };

                if s.flow_id() != &flow_id {
                    flow_id_mismatch();
                    return Ok(());
                }

                let content = s.receive_any_event(event.sender(), &content);

                if s.is_done() {
                    Box::pin(self.mark_sas_as_done(&s, content.map(|(c, _)| c))).await?;
                } else {
                    // Even if we are not done (yet), there might be content to
                    // send out, e.g. in the case where we are done with our
                    // side of the verification process, but the other side has
                    // not yet sent their "done".
                    let Some((content, request_id)) = content else { return Ok(()) };
                    // Our done, which waits if our MAC may still be on its way.
                    let Some(content) = s.unless_behind_mac(content) else { return Ok(()) };

                    self.queue_up_content(
                        s.other_user_id(),
                        s.other_device_id(),
                        content,
                        request_id,
                    );
                }
            }
            AnyVerificationContent::Done(c) => {
                if let Some(verification) = self.get_request(event.sender(), flow_id.as_str()) {
                    verification.receive_done(event.sender(), c);
                }

                #[allow(clippy::single_match)]
                match self.get_verification(event.sender(), flow_id.as_str()) {
                    Some(Verification::SasV1(sas)) => {
                        let content = sas.receive_any_event(event.sender(), &content);

                        if sas.is_done() {
                            Box::pin(self.mark_sas_as_done(&sas, content.map(|(c, _)| c))).await?;
                        }
                    }
                    #[cfg(feature = "qrcode")]
                    Some(Verification::QrV1(qr)) => {
                        let (cancellation, request) = Box::pin(qr.receive_done(c)).await?;

                        if let Some(c) = cancellation {
                            self.verifications.add_request(c.into())
                        }

                        if let Some(s) = request {
                            self.verifications.add_request(s.into())
                        }
                    }
                    None => {}
                }
            }
        }

        Ok(())
    }

    /**
     * Utility function to build the public identity (i.e., an
     * [`OwnUserIdentityData`]) corresponding to the private identity
     * stored in the `VerificationStore`.
     */
    #[cfg(test)]
    pub async fn get_own_user_identity_data(
        &self,
    ) -> Result<crate::OwnUserIdentityData, crate::SignatureError> {
        self.store.private_identity.lock().await.to_public_identity().await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use matrix_sdk_test::{async_test, event_factory::EventFactory};
    use ruma::{
        MilliSecondsSinceUnixEpoch, TransactionId, UserId, event_id,
        events::{
            AnyMessageLikeEvent,
            room::message::{MessageType, RoomMessageEventContent},
        },
        room_id, user_id,
    };
    use tokio::sync::Mutex;

    use super::{Sas, VerificationMachine};
    use crate::{
        Account, VerificationRequest,
        olm::PrivateCrossSigningIdentity,
        store::{CryptoStoreWrapper, MemoryStore},
        verification::{
            FlowId, VerificationStore,
            cache::VerificationCache,
            event_enums::{AcceptContent, KeyContent, MacContent, OutgoingContent},
            tests::{
                alice_device_id, alice_id, bob_device_id, bob_id, setup_stores,
                wrap_any_to_device_content,
            },
        },
    };

    async fn verification_machine() -> (VerificationMachine, VerificationStore) {
        let (_account, store, _bob, bob_store) = setup_stores().await;

        let machine = VerificationMachine {
            store,
            verifications: VerificationCache::new(),
            requests: Default::default(),
            ended_requests: Default::default(),
            early_requests: Arc::new(super::StdRwLock::new(super::EarlyRequests::new(alice_id()))),
        };

        (machine, bob_store)
    }

    async fn setup_verification_machine() -> (VerificationMachine, Sas) {
        let (machine, bob_store) = verification_machine().await;

        let alice_device =
            bob_store.get_device(alice_id(), alice_device_id()).await.unwrap().unwrap();

        let identities = bob_store.get_identities(alice_device).await.unwrap();
        let (bob_sas, start_content) =
            Sas::start(identities, TransactionId::new(), true, None, None);

        machine
            .receive_any_event(&wrap_any_to_device_content(bob_sas.user_id(), start_content))
            .await
            .unwrap();

        (machine, bob_sas)
    }

    #[async_test]
    async fn test_create() {
        let alice = Account::with_device_id(alice_id(), alice_device_id());
        let identity = Arc::new(Mutex::new(PrivateCrossSigningIdentity::empty(alice_id())));
        let _ = VerificationMachine::new(
            alice.static_data,
            identity,
            Arc::new(CryptoStoreWrapper::new(alice_id(), alice_device_id(), MemoryStore::new())),
        );
    }

    #[async_test]
    async fn test_full_flow() {
        let (alice_machine, bob) = setup_verification_machine().await;

        let alice = alice_machine.get_sas(bob.user_id(), bob.flow_id().as_str()).unwrap();

        let request = alice.accept().unwrap();

        let content = OutgoingContent::try_from(request).unwrap();
        let content = AcceptContent::try_from(&content).unwrap().into();

        let (content, request_info) = bob.receive_any_event(alice.user_id(), &content).unwrap();

        let event = wrap_any_to_device_content(bob.user_id(), content);

        assert!(alice_machine.verifications.outgoing_requests().is_empty());
        alice_machine.receive_any_event(&event).await.unwrap();
        assert!(!alice_machine.verifications.outgoing_requests().is_empty());

        let request = alice_machine.verifications.outgoing_requests().first().cloned().unwrap();
        let txn_id = request.request_id().to_owned();
        let content = OutgoingContent::try_from(request).unwrap();
        let content = KeyContent::try_from(&content).unwrap().into();

        alice_machine.mark_request_as_sent(&txn_id);

        assert!(bob.receive_any_event(alice.user_id(), &content).is_none());

        assert!(alice.emoji().is_some());
        // Bob can only show the emoji if it marks the request carrying the
        // m.key.verification.key event as sent.
        assert!(bob.emoji().is_none());
        bob.mark_request_as_sent(&request_info.unwrap().request_id);
        assert!(bob.emoji().is_some());
        assert_eq!(alice.emoji(), bob.emoji());

        let mut requests = alice.confirm().await.unwrap().0;
        assert!(requests.len() == 1);
        let request = requests.pop().unwrap();
        let content = OutgoingContent::try_from(request).unwrap();
        let content = MacContent::try_from(&content).unwrap().into();
        bob.receive_any_event(alice.user_id(), &content);

        let mut requests = bob.confirm().await.unwrap().0;
        assert!(requests.len() == 1);
        let request = requests.pop().unwrap();
        let content = OutgoingContent::try_from(request).unwrap();
        let content = MacContent::try_from(&content).unwrap().into();
        alice.receive_any_event(bob.user_id(), &content);

        assert!(alice.is_done());
        assert!(bob.is_done());
    }

    #[cfg(not(target_os = "macos"))]
    #[expect(clippy::unchecked_time_subtraction)]
    #[async_test]
    async fn test_timing_out() {
        use std::time::Duration;

        use ruma::time::Instant;

        let (alice_machine, bob) = setup_verification_machine().await;
        let alice = alice_machine.get_sas(bob.user_id(), bob.flow_id().as_str()).unwrap();

        assert!(!alice.timed_out());
        assert!(alice_machine.verifications.outgoing_requests().is_empty());

        // This line panics on macOS, so we're disabled for now.
        alice.set_creation_time(Instant::now() - Duration::from_secs(60 * 15));
        assert!(alice.timed_out());
        assert!(alice_machine.verifications.outgoing_requests().is_empty());
        alice_machine.garbage_collect();
        assert!(!alice_machine.verifications.outgoing_requests().is_empty());
        alice_machine.garbage_collect();
        assert!(alice_machine.verifications.is_empty());
    }

    /// Test to ensure that we cancel both verifications if a second one gets
    /// started while another one is going on.
    #[async_test]
    async fn test_double_verification_cancellation() {
        let (machine, bob_store) = verification_machine().await;

        let alice_device =
            bob_store.get_device(alice_id(), alice_device_id()).await.unwrap().unwrap();
        let identities = bob_store.get_identities(alice_device).await.unwrap();

        // Start the first sas verification.
        let (bob_sas, start_content) =
            Sas::start(identities.clone(), TransactionId::new(), true, None, None);

        machine
            .receive_any_event(&wrap_any_to_device_content(bob_sas.user_id(), start_content))
            .await
            .unwrap();

        let alice_sas = machine.get_sas(bob_sas.user_id(), bob_sas.flow_id().as_str()).unwrap();

        // We're not yet cancelled.
        assert!(!alice_sas.is_cancelled());

        let second_transaction_id = TransactionId::new();
        let (bob_sas, start_content) =
            Sas::start(identities, second_transaction_id.clone(), true, None, None);
        machine
            .receive_any_event(&wrap_any_to_device_content(bob_sas.user_id(), start_content))
            .await
            .unwrap();

        let second_sas = machine.get_sas(bob_sas.user_id(), bob_sas.flow_id().as_str()).unwrap();

        // Make sure we fetched the new one.
        assert_eq!(second_sas.flow_id().as_str(), second_transaction_id);

        // Make sure both of them are cancelled.
        assert!(alice_sas.is_cancelled());
        assert!(second_sas.is_cancelled());
    }

    /// Test to ensure that we cancel both verification requests if a second one
    /// gets started while another one is going on.
    #[async_test]
    async fn test_double_verification_request_cancellation() {
        let (machine, bob_store) = verification_machine().await;

        // Start the first verification request.
        let flow_id = FlowId::ToDevice("TEST_FLOW_ID".into());

        let bob_request = VerificationRequest::new(
            VerificationCache::new(),
            bob_store.clone(),
            flow_id.clone(),
            alice_id(),
            vec![],
            None,
        );

        let request = bob_request.request_to_device();
        let content: OutgoingContent = request.try_into().unwrap();

        machine
            .receive_any_event(&wrap_any_to_device_content(bob_request.own_user_id(), content))
            .await
            .unwrap();

        let alice_request =
            machine.get_request(bob_request.own_user_id(), bob_request.flow_id().as_str()).unwrap();

        // We're not yet cancelled.
        assert!(!alice_request.is_cancelled());

        let second_transaction_id = TransactionId::new();
        let bob_request = VerificationRequest::new(
            VerificationCache::new(),
            bob_store,
            second_transaction_id.clone().into(),
            alice_id(),
            vec![],
            None,
        );

        let request = bob_request.request_to_device();
        let content: OutgoingContent = request.try_into().unwrap();

        machine
            .receive_any_event(&wrap_any_to_device_content(bob_request.own_user_id(), content))
            .await
            .unwrap();

        let second_request =
            machine.get_request(bob_request.own_user_id(), bob_request.flow_id().as_str()).unwrap();

        // Make sure we fetched the new one.
        assert_eq!(second_request.flow_id().as_str(), second_transaction_id);

        // Make sure both of them are cancelled.
        assert!(alice_request.is_cancelled());
        assert!(second_request.is_cancelled());
    }

    /// Ensure that if a duplicate request is added (i.e. matching user and
    /// flow_id) the existing request is not cancelled and the new one is
    /// ignored
    #[async_test]
    async fn test_ignore_identical_verification_request() {
        let (machine, bob_store) = verification_machine().await;

        // Start the first verification request.
        let flow_id = FlowId::ToDevice("TEST_FLOW_ID".into());

        let bob_request = VerificationRequest::new(
            VerificationCache::new(),
            bob_store.clone(),
            flow_id.clone(),
            alice_id(),
            vec![],
            None,
        );

        let request = bob_request.request_to_device();
        let content: OutgoingContent = request.try_into().unwrap();

        machine
            .receive_any_event(&wrap_any_to_device_content(bob_request.own_user_id(), content))
            .await
            .unwrap();

        let first_request =
            machine.get_request(bob_request.own_user_id(), bob_request.flow_id().as_str()).unwrap();

        // We're not yet cancelled.
        assert!(!first_request.is_cancelled());

        // Bob is adding a second request with the same flow_id as before
        let bob_request = VerificationRequest::new(
            VerificationCache::new(),
            bob_store,
            flow_id.clone(),
            alice_id(),
            vec![],
            None,
        );

        let request = bob_request.request_to_device();
        let content: OutgoingContent = request.try_into().unwrap();

        machine
            .receive_any_event(&wrap_any_to_device_content(bob_request.own_user_id(), content))
            .await
            .unwrap();

        let second_request =
            machine.get_request(bob_request.own_user_id(), bob_request.flow_id().as_str()).unwrap();

        // None of the requests are cancelled
        assert!(!first_request.is_cancelled());
        assert!(!second_request.is_cancelled());
    }

    /// Build an in-room verification request sent by Bob and addressed to
    /// `to`.
    fn in_room_request_from_bob(to: &UserId) -> AnyMessageLikeEvent {
        let content = RoomMessageEventContent::new(MessageType::VerificationRequest(
            VerificationRequest::request(bob_id(), bob_device_id(), to, None),
        ));

        EventFactory::new()
            .room(room_id!("!test:localhost"))
            .sender(bob_id())
            .event(content)
            .event_id(event_id!("$request"))
            .server_ts(MilliSecondsSinceUnixEpoch::now())
            .into_raw::<AnyMessageLikeEvent>()
            .deserialize()
            .unwrap()
    }

    #[async_test]
    async fn test_in_room_verification_request_for_us() {
        let (machine, _) = verification_machine().await;

        let event = in_room_request_from_bob(alice_id());
        machine.receive_any_event(&event).await.unwrap();

        assert!(machine.get_request(bob_id(), "$request").is_some());
    }

    /// Ensure that an in-room verification request that is addressed to
    /// another user is ignored.
    #[async_test]
    async fn test_ignore_in_room_verification_request_for_other_user() {
        let (machine, _) = verification_machine().await;

        let event = in_room_request_from_bob(user_id!("@carol:example.org"));
        machine.receive_any_event(&event).await.unwrap();

        assert!(machine.get_requests(bob_id()).is_empty());
    }
}
