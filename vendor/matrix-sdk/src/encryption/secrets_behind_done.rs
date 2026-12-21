// Copyright 2026 The smaltino authors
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
// Added for smaltino on 2026-12-21: our secret requests go out only behind our
// `m.key.verification.done`. See vendor/README.md and vendor/matrix-sdk.patch in the
// smaltino repository.

//! Our secret requests wait for our `m.key.verification.done`.
//!
//! A device that is done verifying another of its account's devices asks the account's
//! devices for the secrets it lacks (the keys of cross-signing and of the backup) at once:
//! the crypto machine stores the requests as it marks the verification done, and they go out
//! with the next batch of outgoing requests. Our done goes out in that same batch, or, when
//! [`SasVerification::confirm`] is still sending our MAC, by that call itself. The requests of
//! a batch go out side by side, so a secret request can reach the other device before the
//! done that makes us verified there, and matrix-sdk-crypto 0.21.0 (Element X among its users)
//! drops a secret request from a device that is not verified yet. Our device was then
//! verified but never got the secrets. So the secret requests now wait:
//!
//! - in a batch that also carries a done, they go out once every done in it is through (the
//!   server has answered it); if one is not, they stay in the crypto store, unsent, and go
//!   out behind the done when the next batch sends it again;
//! - while a [`SasVerification::confirm`] is sending our MAC and done itself, they stay in
//!   the crypto store, and go out when it has finished.
//!
//! [`SasVerification::confirm`]: super::verification::SasVerification::confirm

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use matrix_sdk_base::crypto::types::requests::{AnyOutgoingRequest, OutgoingRequest};
use ruma::events::{AnyMessageLikeEventContent, ToDeviceEventType};
use tracing::{debug, warn};

use crate::Client;

/// What keeps our secret requests behind our done; one per client.
#[derive(Debug)]
pub(crate) struct SecretsBehindDone {
    /// Whether the secret requests wait at all: on unless a test turns it off, to play an
    /// app on the SDK without this change.
    on: AtomicBool,
    /// How many [`Confirming`]s there are.
    confirming: AtomicUsize,
    /// Whether a batch held secret requests back while there was a [`Confirming`].
    held: AtomicBool,
}

impl Default for SecretsBehindDone {
    fn default() -> Self {
        Self {
            on: AtomicBool::new(true),
            confirming: AtomicUsize::new(0),
            held: AtomicBool::new(false),
        }
    }
}

impl SecretsBehindDone {
    pub(crate) fn set_on(&self, on: bool) {
        self.on.store(on, Ordering::SeqCst);
    }

    /// Splits a batch of outgoing requests into what goes out now, and the secret requests
    /// to send once every done in the batch is through. Secret requests that are in
    /// neither stay in the crypto store, unsent, for a later batch.
    pub(crate) fn split(
        &self,
        requests: Vec<OutgoingRequest>,
    ) -> (Vec<OutgoingRequest>, Vec<OutgoingRequest>) {
        if !self.on.load(Ordering::SeqCst) {
            return (requests, Vec::new());
        }
        let confirming = self.confirming.load(Ordering::SeqCst) > 0;
        if !confirming && !requests.iter().any(carries_done) {
            return (requests, Vec::new());
        }
        let (secrets, now): (Vec<_>, Vec<_>) = requests.into_iter().partition(asks_for_secrets);
        if secrets.is_empty() {
            (now, secrets)
        } else if confirming {
            debug!(
                requests = secrets.len(),
                "Keeping secret requests until our verification messages have been sent"
            );
            self.held.store(true, Ordering::SeqCst);
            (now, Vec::new())
        } else {
            debug!(requests = secrets.len(), "Sending secret requests behind our done");
            (now, secrets)
        }
    }
}

/// Whether `request` carries an `m.key.verification.done`.
pub(crate) fn carries_done(request: &OutgoingRequest) -> bool {
    match request.request() {
        AnyOutgoingRequest::ToDeviceRequest(r) => {
            r.event_type == ToDeviceEventType::KeyVerificationDone
        }
        AnyOutgoingRequest::RoomMessage(r) => {
            matches!(*r.content, AnyMessageLikeEventContent::KeyVerificationDone(_))
        }
        _ => false,
    }
}

/// Whether `request` asks for secrets (or calls such a request off).
fn asks_for_secrets(request: &OutgoingRequest) -> bool {
    matches!(
        request.request(),
        AnyOutgoingRequest::ToDeviceRequest(r) if r.event_type == ToDeviceEventType::SecretRequest
    )
}

/// While one lives, a [`SasVerification::confirm`] is sending our MAC, and perhaps our done,
/// and our secret requests wait (see the module).
///
/// [`SasVerification::confirm`]: super::verification::SasVerification::confirm
pub(crate) struct Confirming {
    client: Client,
    ended: bool,
}

impl Confirming {
    pub(crate) fn new(client: &Client) -> Self {
        client.inner.e2ee.secrets_behind_done.confirming.fetch_add(1, Ordering::SeqCst);
        Self { client: client.clone(), ended: false }
    }

    /// Our MAC and done have been sent, or will not go: the secret requests that waited for
    /// them go out now, unless another [`Confirming`] still keeps them.
    pub(crate) async fn end(mut self) {
        self.ended = true;
        let secrets = &self.client.inner.e2ee.secrets_behind_done;
        if secrets.confirming.fetch_sub(1, Ordering::SeqCst) == 1
            && secrets.held.swap(false, Ordering::SeqCst)
            && let Err(error) = self.client.send_outgoing_requests().await
        {
            warn!(?error, "Error while sending the secret requests behind our done");
        }
    }
}

impl Drop for Confirming {
    fn drop(&mut self) {
        if !self.ended {
            self.client.inner.e2ee.secrets_behind_done.confirming.fetch_sub(1, Ordering::SeqCst);
        }
    }
}
