// smaltino: not in matrix-sdk. See vendor/README.md and vendor/matrix-sdk.patch in the
// smaltino repository.

//! (smaltino) The redaction of a correction (`m.replace`) that goes along with the redaction of
//! the message it corrected, and says so.
//!
//! What is left of a redacted event says nothing of what it was related to, so a correction
//! looks like a message of its own that was deleted. The redaction says in a field of its own
//! ([`CORRECTION_OF`]) which message it was of, where the server keeps it: the specification
//! names no such field, and lets events have more than it names.

use std::borrow::Cow;

use ruma::{
    OwnedEventId,
    api::{
        Metadata, OutgoingBodyJson, OutgoingRequest, SupportedVersions,
        client::redact::redact_event::v3, error::IntoHttpError,
    },
};
use serde::Serialize;

/// The field of a redaction's content with the ID of the message whose correction it redacts.
pub const CORRECTION_OF: &str = "net.oele.smaltino.correction_of";

/// `PUT /_matrix/client/*/rooms/{roomId}/redact/{eventId}/{txnId}`, with [`CORRECTION_OF`].
#[derive(Clone, Debug)]
pub(super) struct RedactCorrection {
    pub(super) redact: v3::Request,
    pub(super) corrects: OwnedEventId,
}

/// Its body.
#[doc(hidden)]
#[derive(Clone, Debug, Serialize, OutgoingBodyJson)]
pub struct Body {
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    /// [`CORRECTION_OF`].
    #[serde(rename = "net.oele.smaltino.correction_of")]
    corrects: OwnedEventId,
}

impl Metadata for RedactCorrection {
    const METHOD: ::http::Method = v3::Request::METHOD;
    const RATE_LIMITED: bool = v3::Request::RATE_LIMITED;
    const PATH_BUILDER: Self::PathBuilder = v3::Request::PATH_BUILDER;

    type Authentication = <v3::Request as Metadata>::Authentication;
    type PathBuilder = <v3::Request as Metadata>::PathBuilder;
}

impl OutgoingRequest for RedactCorrection {
    type Body = Body;
    type EndpointError = <v3::Request as OutgoingRequest>::EndpointError;
    type IncomingResponse = v3::Response;

    fn try_into_http_request_inner(
        self,
        base_url: &str,
        considering: Cow<'_, SupportedVersions>,
    ) -> Result<::http::Request<Body>, IntoHttpError> {
        let Self { redact, corrects } = self;
        let body = Body { reason: redact.reason, corrects };
        let path: [&dyn std::fmt::Display; 3] =
            [&redact.room_id, &redact.event_id, &redact.txn_id];
        Ok(::http::Request::builder()
            .method(Self::METHOD)
            .uri(Self::make_endpoint_url(considering, base_url, &path, "")?)
            .body(body)?)
    }
}
