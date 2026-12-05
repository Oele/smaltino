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
// Added for smaltino on 2026-11-22. See vendor/README.md and vendor/matrix-sdk.patch in the
// smaltino repository.

//! Sliding sync as [MSC4186] was accepted, `POST /_matrix/client/v4/sync`, for a server that
//! speaks it.
//!
//! The rest of this module's parent speaks the form of sliding sync that Synapse implemented
//! before the proposal was accepted (`/unstable/org.matrix.simplified_msc3575/sync`, here
//! the "unstable" form). Everything stays in that form: a request is made in it, and an
//! answer is taken in in it. Only on the way to the server is a request turned into the
//! accepted form, and an answer in that form turned back, here.
//!
//! Which form a server gets: the accepted one if its `/versions` advertises
//! `org.matrix.simplified_msc3575.stable` (the flag for a stable endpoint before a spec
//! release has it, by the convention [MSC4508] spells out for sliding sync, and the one ruma
//! gives this endpoint, `FeatureFlag::Msc4186Stable`); the unstable one if it advertises
//! `org.matrix.simplified_msc3575` only; the accepted one if it advertises neither. A server that answers the form it got
//! with 404 or 405 and `M_UNRECOGNIZED` gets the other one at once, and whichever form a
//! server answered is used for as long as the client lives.
//!
//! At sign-in, the SDK looks in `/versions` for sliding sync (`VersionBuilder::Discover`);
//! a server that advertises neither flag is asked whether it has `/v4/sync`
//! ([`has_endpoint`]), since the accepted proposal names no flag of its own, and is taken as
//! `Version::Stable` if it does. The SDK sends every request to the unstable endpoint
//! whichever `Version` it has: the form is chosen here.
//!
//! An answer in the accepted form that cannot be read as the MSCs have it is mended, where
//! what the server meant leaves no doubt, and read again ([`Lenient`]).
//!
//! [MSC4186]: https://github.com/matrix-org/matrix-spec-proposals/pull/4186
//! [MSC4508]: https://github.com/matrix-org/matrix-spec-proposals/pull/4508

use std::{
    borrow::Cow,
    collections::BTreeSet,
    sync::{Mutex as StdMutex, RwLock as StdRwLock},
};

use matrix_sdk_base::RoomState;
use ruma::{
    OneTimeKeyAlgorithm, OwnedRoomId, UInt, UserId,
    api::{
        FeatureFlag, IncomingResponse, Metadata, OutgoingRequest, SupportedVersions,
        client::sync::sync_events::{
            msc4186::{self as http, request::ExtensionRoomConfig},
            v4,
        },
        error::{DeserializationError, ErrorKind, IntoHttpError},
        path_builder::SinglePath,
    },
    events::{StateEventType, room::member::MembershipState},
    serde::Raw,
};
use serde::{Deserialize, Serialize};
use serde_json::{
    Map, Value,
    value::{RawValue as RawJsonValue, to_raw_value},
};
use tracing::{info, warn};

use crate::{Client, HttpError, HttpResult, config::RequestConfig};

/// What a client keeps for the accepted form.
#[derive(Debug, Default)]
pub(crate) struct State {
    /// The form of sliding sync the server answered, once it answered one.
    form: StdRwLock<Option<Form>>,

    /// What was mended in the server's answers ([`Lenient`]), each said in the log once.
    mended: StdMutex<Vec<Mended>>,
}

impl State {
    /// Whether the server answered the accepted form: `None` until it answered one.
    pub(crate) fn is_v4(&self) -> Option<bool> {
        let form = *self.form.read().unwrap();
        form.map(|form| form == Form::V4)
    }
}

/// A form of sliding sync.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Form {
    /// `POST /_matrix/client/unstable/org.matrix.simplified_msc3575/sync`.
    Unstable,
    /// `POST /_matrix/client/v4/sync`, as MSC4186 was accepted.
    V4,
}

impl Form {
    fn other(self) -> Self {
        match self {
            Self::Unstable => Self::V4,
            Self::V4 => Self::Unstable,
        }
    }
}

/// An answer from the server, in the form it was asked in.
pub(super) enum Answer {
    Unstable(http::Response),
    V4(v4::Response),
}

/// Sends `request` in the form this server speaks; see the module's documentation.
pub(super) async fn send(
    client: &Client,
    request: http::Request,
    config: RequestConfig,
) -> HttpResult<Answer> {
    let state = &client.inner.sliding_sync_v4;
    let known = *state.form.read().unwrap();

    if let Some(form) = known {
        let answer = send_in(client, form, request, config).await;

        if answer.as_ref().err().is_some_and(is_unrecognized) {
            // The server is not what it was: the next request finds out anew.
            *state.form.write().unwrap() = None;
        }

        return answer;
    }

    let first = preferred(client).await;

    let (form, answer) = match send_in(client, first, request.clone(), config).await {
        Err(error) if is_unrecognized(&error) => {
            let other = first.other();
            info!(?first, ?other, "The server does not know this form of sliding sync");

            (other, send_in(client, other, request, config).await?)
        }
        answer => (first, answer?),
    };

    *state.form.write().unwrap() = Some(form);

    Ok(answer)
}

/// The form to try first with a server whose form is not known yet.
async fn preferred(client: &Client) -> Form {
    match client.supported_versions().await {
        Ok(supported) if supported.features.contains(&FeatureFlag::Msc4186Stable) => Form::V4,
        Ok(supported) if supported.features.contains(&FeatureFlag::Msc4186) => Form::Unstable,
        Ok(_) => Form::V4,
        Err(error) => {
            warn!(?error, "No /versions to choose the form of sliding sync by");
            Form::Unstable
        }
    }
}

async fn send_in(
    client: &Client,
    form: Form,
    request: http::Request,
    config: RequestConfig,
) -> HttpResult<Answer> {
    match form {
        Form::Unstable => {
            client.send(request).with_request_config(config).await.map(Answer::Unstable)
        }
        Form::V4 => {
            let request = V4Request(self::request(&request, client.user_id()));
            let answer = client.send(request).with_request_config(config).await?;

            let mut said = client.inner.sliding_sync_v4.mended.lock().unwrap();
            for mended in answer.mended {
                if !said.contains(&mended) {
                    warn!(
                        ?mended,
                        "The server's answer did not follow MSC4186 or its extensions, and was \
                         mended (said once)"
                    );
                    said.push(mended);
                }
            }

            Ok(Answer::V4(answer.response))
        }
    }
}

/// A request in the accepted form, whose answer is read leniently: see [`Lenient`].
///
/// It goes to `/v4/sync` whatever the server advertises: ruma gives that path only to a
/// server that advertises `org.matrix.simplified_msc3575.stable`, and whether a server speaks
/// the accepted form is found out here (see the module's documentation).
#[derive(Clone, Debug)]
struct V4Request(v4::Request);

impl Metadata for V4Request {
    const METHOD: ::http::Method = v4::Request::METHOD;
    const RATE_LIMITED: bool = v4::Request::RATE_LIMITED;
    const PATH_BUILDER: Self::PathBuilder = SinglePath::new("/_matrix/client/v4/sync");

    type Authentication = <v4::Request as Metadata>::Authentication;
    type PathBuilder = SinglePath;
}

impl OutgoingRequest for V4Request {
    type Body = <v4::Request as OutgoingRequest>::Body;
    type EndpointError = <v4::Request as OutgoingRequest>::EndpointError;
    type IncomingResponse = Lenient;

    fn try_into_http_request_inner(
        self,
        base_url: &str,
        (): (),
    ) -> Result<::http::Request<Self::Body>, IntoHttpError> {
        // ruma picks the path by the flag; it is given, so that the path is the one above.
        let supported = SupportedVersions {
            versions: BTreeSet::new(),
            features: BTreeSet::from([FeatureFlag::Msc4186Stable]),
        };
        self.0.try_into_http_request_inner(base_url, Cow::Owned(supported))
    }
}

/// Something a server got wrong in an answer in the accepted form, which [`Lenient`] mends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mended {
    /// `null` where the MSCs have a list or a map, as a server in Go writes a slice or a map
    /// that was never made (`"device_unused_fallback_key_types": null`, say): read as an
    /// empty one, or as none where the MSC lets the field be left out.
    NullForAList,
    /// To-device messages under `events`, as the unstable form has them, where MSC4538 has
    /// `messages`.
    ToDeviceEvents,
    /// Typing as a whole `m.typing` event, as the unstable form has it, where MSC4508 has
    /// the bare `{"user_ids": [...]}`.
    TypingEvents,
    /// Receipts as a whole `m.receipt` event, as the unstable form has them, where MSC4551
    /// has the bare content.
    ReceiptEvents,
}

/// An answer in the accepted form, read leniently.
///
/// It is read as the MSCs have it first. Only if that fails is it mended, where what the
/// server meant leaves no doubt ([`Mended`]), and read again; if it still cannot be read,
/// the first error is the one returned. Receipts as whole events can be read as they are
/// (wrongly, as content), so those are looked for in every answer.
///
/// Why: an answer that cannot be read ends the sync, which starts again with the same
/// request and gets the same answer, so a server with one such fault cannot be used at all.
/// Each of these is cheap to mend, costs nothing with a server that follows the MSCs, and
/// cannot be mistaken for something else. They stay faults of the server, and each is said
/// in the log once.
pub(super) struct Lenient {
    response: v4::Response,
    mended: Vec<Mended>,
}

impl IncomingResponse for Lenient {
    type EndpointError = <v4::Response as IncomingResponse>::EndpointError;

    fn try_from_http_response_inner(
        response: ::http::Response<&[u8]>,
    ) -> Result<Self, DeserializationError> {
        let body = *response.body();
        let read =
            |body: &[u8]| v4::Response::try_from_http_response_inner(::http::Response::new(body));

        let (mut response, mut mended) = match read(body) {
            Ok(response) => (response, Vec::new()),
            Err(error) => {
                let Ok(mut answer) = serde_json::from_slice::<Value>(body) else {
                    return Err(error);
                };
                let mended = mend(&mut answer);
                if mended.is_empty() {
                    return Err(error);
                }
                let Ok(body) = serde_json::to_vec(&answer) else { return Err(error) };
                match read(&body) {
                    Ok(response) => (response, mended),
                    Err(_) => return Err(error),
                }
            }
        };

        if unwrap_receipts(&mut response.extensions.receipts) {
            mended.push(Mended::ReceiptEvents);
        }

        Ok(Self { response, mended })
    }
}

/// Mends `answer`; says what it mended. See [`Mended`].
fn mend(answer: &mut Value) -> Vec<Mended> {
    let mut mended = Vec::new();
    let Some(answer) = answer.as_object_mut() else { return mended };

    let mut nulls = let_out_nulls(answer, &["lists", "rooms", "extensions"]);

    if let Some(rooms) = answer.get_mut("rooms").and_then(Value::as_object_mut) {
        for room in rooms.values_mut().filter_map(Value::as_object_mut) {
            nulls |= let_out_nulls(room, &["lists", "heroes", "required_state", "timeline"]);

            // Stripped state is what makes a room an invitation or a knock: `null` there is
            // an empty one for those, and none for a room the user is in.
            if room.get("stripped_state").is_some_and(Value::is_null) {
                nulls = true;
                if matches!(
                    room.get("membership").and_then(Value::as_str),
                    Some("invite" | "knock")
                ) {
                    room.insert("stripped_state".to_owned(), Value::Array(Vec::new()));
                } else {
                    room.remove("stripped_state");
                }
            }
        }
    }

    let Some(extensions) = answer.get_mut("extensions").and_then(Value::as_object_mut) else {
        if nulls {
            mended.push(Mended::NullForAList);
        }
        return mended;
    };

    nulls |=
        let_out_nulls(extensions, &["to_device", "e2ee", "account_data", "receipts", "typing"]);

    if let Some(to_device) = extensions.get_mut("to_device").and_then(Value::as_object_mut) {
        if !to_device.contains_key("messages")
            && let Some(events) = to_device.remove("events")
        {
            to_device.insert("messages".to_owned(), events);
            mended.push(Mended::ToDeviceEvents);
        }
        nulls |= null_is(to_device, "messages", Value::Array(Vec::new()));
    }

    if let Some(e2ee) = extensions.get_mut("e2ee").and_then(Value::as_object_mut) {
        nulls |= let_out_nulls(e2ee, &["device_lists"]);
        if let Some(device_lists) = e2ee.get_mut("device_lists").and_then(Value::as_object_mut) {
            nulls |= let_out_nulls(device_lists, &["changed", "left"]);
        }
        nulls |= null_is(e2ee, "device_one_time_keys_count", Value::Object(Map::new()));
        nulls |= null_is(e2ee, "device_unused_fallback_key_types", Value::Array(Vec::new()));
    }

    for key in ["account_data", "receipts", "typing"] {
        let Some(extension) = extensions.get_mut(key).and_then(Value::as_object_mut) else {
            continue;
        };
        nulls |= let_out_nulls(extension, &["global", "rooms"]);
        let Some(rooms) = extension.get_mut("rooms").and_then(Value::as_object_mut) else {
            continue;
        };
        nulls |= let_out_null_entries(rooms);

        if key == "typing" {
            let mut whole_events = false;
            for room in rooms.values_mut() {
                if let Some(content) = content_of(room, "m.typing") {
                    *room = content;
                    whole_events = true;
                }
            }
            if whole_events {
                mended.push(Mended::TypingEvents);
            }
        }
    }

    if nulls {
        mended.push(Mended::NullForAList);
    }

    mended
}

/// Lets out of `object` each of `keys` whose value is `null`; says whether there was one.
fn let_out_nulls(object: &mut Map<String, Value>, keys: &[&str]) -> bool {
    let mut found = false;

    for key in keys {
        if object.get(*key).is_some_and(Value::is_null) {
            object.remove(*key);
            found = true;
        }
    }

    found
}

/// Lets out of `object` every entry whose value is `null`; says whether there was one.
fn let_out_null_entries(object: &mut Map<String, Value>) -> bool {
    let before = object.len();
    object.retain(|_, value| !value.is_null());
    object.len() != before
}

/// Makes `key` of `object` `value` where it is `null`; says whether it was.
fn null_is(object: &mut Map<String, Value>, key: &str, value: Value) -> bool {
    match object.get_mut(key) {
        Some(field) if field.is_null() => {
            *field = value;
            true
        }
        _ => false,
    }
}

/// The content of `value` if it is a whole event of type `event_type`: a `type` and an
/// object as `content`, which neither a bare typing update nor a bare receipt content has.
fn content_of(value: &Value, event_type: &str) -> Option<Value> {
    let object = value.as_object()?;

    if object.get("type").and_then(Value::as_str) != Some(event_type) {
        return None;
    }

    object.get("content").filter(|content| content.is_object()).cloned()
}

/// Takes the content out of receipts that came as whole `m.receipt` events; says whether
/// there were any.
fn unwrap_receipts(receipts: &mut v4::response::Receipts) -> bool {
    #[derive(Deserialize)]
    struct WholeEvent<'a> {
        #[serde(rename = "type")]
        event_type: &'a str,
        #[serde(borrow)]
        content: &'a RawJsonValue,
    }

    let mut found = false;

    for content in receipts.rooms.values_mut() {
        let inner = serde_json::from_str::<WholeEvent<'_>>(content.json().get())
            .ok()
            .filter(|event| event.event_type == "m.receipt" && event.content.get().starts_with('{'))
            .map(|event| event.content.to_owned());

        if let Some(inner) = inner {
            *content = Raw::from_json(inner);
            found = true;
        }
    }

    found
}

/// Whether the server at `homeserver` has `/v4/sync`: asked without an access token, an
/// endpoint that is there says that one is missing (401), and one that is not says that it
/// does not know it (404).
pub(crate) async fn has_endpoint(http: &reqwest::Client, homeserver: &url::Url) -> bool {
    let url = format!("{}/_matrix/client/v4/sync", homeserver.as_str().trim_end_matches('/'));

    match http
        .post(url)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body("{}")
        .send()
        .await
    {
        Ok(response) => {
            let found = response.status() == reqwest::StatusCode::UNAUTHORIZED;
            info!(status = %response.status(), found, "Asked the server for /v4/sync");
            found
        }
        Err(error) => {
            warn!(?error, "Could not ask the server for /v4/sync");
            false
        }
    }
}

/// Whether the server said it does not know the endpoint.
fn is_unrecognized(error: &HttpError) -> bool {
    error.as_client_api_error().is_some_and(|error| {
        matches!(error.status_code.as_u16(), 404 | 405)
            && error.error_kind() == Some(&ErrorKind::Unrecognized)
    })
}

/// A request in the unstable form, in the accepted one.
fn request(request: &http::Request, own_user_id: Option<&UserId>) -> v4::Request {
    let mut v4_request = v4::Request::new();

    v4_request.conn_id = request.conn_id.clone();
    v4_request.pos = request.pos.clone();
    v4_request.timeout = request.timeout;
    v4_request.set_presence = request.set_presence.clone();
    v4_request.lists = request
        .lists
        .iter()
        .filter_map(|(name, list)| Some((name.clone(), self::list(list, own_user_id)?)))
        .collect();
    v4_request.room_subscriptions = request
        .room_subscriptions
        .iter()
        .map(|(room_id, subscription)| {
            let required_state = required_state(&subscription.required_state, own_user_id);
            let subscription =
                v4::request::RoomSubscription::new(required_state, subscription.timeline_limit);

            (room_id.clone(), subscription)
        })
        .collect();
    v4_request.extensions = extensions(&request.extensions);

    v4_request
}

/// A list in the accepted form, which has one range where the unstable form has several:
/// the smallest one that holds them all. A list with no range at all is left out, because
/// no range means every room in the accepted form.
fn list(list: &http::request::List, own_user_id: Option<&UserId>) -> Option<v4::request::List> {
    let start = list.ranges.iter().map(|(start, _)| *start).min()?;
    let end = list.ranges.iter().map(|(_, end)| *end).max()?;

    let mut v4_list = v4::request::List::new(
        required_state(&list.room_details.required_state, own_user_id),
        list.room_details.timeline_limit,
    );
    v4_list.range = Some((start, end));

    if let Some(filters) = &list.filters {
        let mut v4_filters = v4::request::ListFilters::new();
        v4_filters.is_dm = filters.is_dm.into();
        v4_filters.is_encrypted = filters.is_encrypted.into();
        v4_filters.is_invited = filters.is_invite.into();
        v4_filters.room_types = filters.room_types.clone();
        v4_filters.not_room_types = filters.not_room_types.clone();
        v4_list.filters = v4_filters;
    }

    Some(v4_list)
}

/// The state to send of a room, from the unstable form's pairs of event type and state
/// key, where `*` matches all, `$LAZY` asks for the members lazily and `$ME` is the user.
fn required_state(
    pairs: &[(StateEventType, String)],
    own_user_id: Option<&UserId>,
) -> v4::request::RequiredState {
    let mut required_state = v4::request::RequiredState::new();

    for (event_type, state_key) in pairs {
        if state_key == "$LAZY" {
            required_state.lazy_members = true;
            continue;
        }

        let mut element = v4::request::RequiredStateElement::new();

        if event_type.to_string() != "*" {
            element = element.with_event_type(event_type.clone());
        }

        match (state_key.as_str(), own_user_id) {
            ("*", _) => {}
            ("$ME", Some(user_id)) => element = element.with_state_key(user_id.to_string()),
            (state_key, _) => element = element.with_state_key(state_key.to_owned()),
        }

        required_state.include.push(element);
    }

    required_state
}

/// The extensions, under the keys the SDK uses ([MSC4508], [MSC4538], [MSC4543],
/// [MSC4548] and [MSC4551] keep them).
///
/// [MSC4508]: https://github.com/matrix-org/matrix-spec-proposals/pull/4508
/// [MSC4538]: https://github.com/matrix-org/matrix-spec-proposals/pull/4538
/// [MSC4543]: https://github.com/matrix-org/matrix-spec-proposals/pull/4543
/// [MSC4548]: https://github.com/matrix-org/matrix-spec-proposals/pull/4548
/// [MSC4551]: https://github.com/matrix-org/matrix-spec-proposals/pull/4551
fn extensions(extensions: &http::request::Extensions) -> v4::request::Extensions {
    let mut v4_extensions = v4::request::Extensions::new();

    // (The unstable form has the accepted one's to-device, end-to-end encryption and thread
    // subscriptions extensions as they are.)
    v4_extensions.to_device = extensions.to_device.clone();
    v4_extensions.e2ee = extensions.e2ee.clone();

    let account_data = &extensions.account_data;
    v4_extensions.account_data.enabled = account_data.enabled == Some(true);
    v4_extensions.account_data.lists = account_data.lists.clone();
    v4_extensions.account_data.rooms = rooms(account_data.rooms.as_deref());

    let receipts = &extensions.receipts;
    v4_extensions.receipts.enabled = receipts.enabled == Some(true);
    v4_extensions.receipts.lists = receipts.lists.clone();
    v4_extensions.receipts.rooms = rooms(receipts.rooms.as_deref());

    let typing = &extensions.typing;
    v4_extensions.typing.enabled = typing.enabled == Some(true);
    v4_extensions.typing.lists = typing.lists.clone();
    v4_extensions.typing.rooms = rooms(typing.rooms.as_deref());

    v4_extensions.thread_subscriptions = extensions.thread_subscriptions.clone();

    let profiles = &extensions.profiles;
    v4_extensions.profiles.enabled = profiles.enabled == Some(true);
    v4_extensions.profiles.fields = profiles.fields.clone();
    v4_extensions.profiles.lists = profiles.lists.clone();
    v4_extensions.profiles.rooms = rooms(profiles.rooms.as_deref());

    // The sticky events extension ([MSC4480], for [MSC4354]) has no key of the accepted form
    // yet: it keeps its unstable one, `org.matrix.msc4354.sticky_events`, in both. Left out,
    // the sticky events of a room came in its timeline only, and of a room asked for with
    // its latest event alone, one with more after it in the same answer never came.
    //
    // [MSC4480]: https://github.com/matrix-org/matrix-spec-proposals/pull/4480
    // [MSC4354]: https://github.com/matrix-org/matrix-spec-proposals/pull/4354
    #[cfg(feature = "unstable-msc4354")]
    {
        let sticky_events = &extensions.sticky_events;
        v4_extensions.sticky_events.enabled = sticky_events.enabled == Some(true);
        v4_extensions.sticky_events.limit = sticky_events.limit;
        v4_extensions.sticky_events.lists = sticky_events.lists.clone();
        v4_extensions.sticky_events.rooms = rooms(sticky_events.rooms.as_deref());
    }

    v4_extensions
}

/// The room subscriptions an extension applies to. The accepted form has no `*`: all of
/// them is what it does when it is told none.
fn rooms(rooms: Option<&[ExtensionRoomConfig]>) -> Option<Vec<OwnedRoomId>> {
    let rooms = rooms?;

    let mut room_ids = Vec::with_capacity(rooms.len());

    for room in rooms {
        match room {
            ExtensionRoomConfig::Room(room_id) => room_ids.push(room_id.clone()),
            _ => return None,
        }
    }

    Some(room_ids)
}

/// An answer in the unstable form, and the rooms whose invitation (or knock) is over without
/// the user having been in them: the unstable form has no way to say that.
pub(super) fn answer(answer: Answer) -> (http::Response, Vec<OwnedRoomId>) {
    let answer = match answer {
        Answer::Unstable(response) => return (response, Vec::new()),
        Answer::V4(answer) => answer,
    };

    let mut response = http::Response::new(answer.pos);
    let mut invitations_over = Vec::new();

    for (name, list) in answer.lists {
        let mut old_list = http::response::List::default();
        old_list.count = list.count;
        response.lists.insert(name, old_list);
    }

    for (room_id, room) in answer.rooms {
        match self::room(room) {
            Some(room) => {
                response.rooms.insert(room_id, room);
            }
            None => invitations_over.push(room_id),
        }
    }

    response.extensions = response_extensions(answer.extensions);

    (response, invitations_over)
}

/// A room in the unstable form, or none for a room the user was only invited to or knocked
/// on and is not any more.
fn room(room: v4::response::Room) -> Option<http::response::Room> {
    let mut old = http::response::Room::new();
    old.bump_stamp = room.bump_stamp;

    match room.data {
        v4::response::RoomData::Full(data) => {
            old.name = data.name.into_option();
            old.avatar = data.avatar;
            old.heroes = data.heroes.map(|heroes| {
                heroes
                    .into_iter()
                    .map(|hero| {
                        let mut old_hero = http::response::Hero::new(hero.user_id);
                        old_hero.name = hero.displayname;
                        old_hero.avatar = hero.avatar_url;
                        old_hero
                    })
                    .collect()
            });
            old.is_dm = data.is_dm;
            old.initial = data.initial.then_some(true);
            // A state entry that was deleted has no place in the unstable form (nor in the
            // SDK): it is passed over, as the unstable form never said it.
            old.required_state = data
                .required_state
                .into_iter()
                .filter_map(|entry| match entry {
                    v4::response::RequiredStateEntry::Event(event) => Some(event),
                    v4::response::RequiredStateEntry::Deleted(_) => None,
                })
                .collect();
            old.timeline = data.timeline;
            old.prev_batch = data.prev_batch;
            old.limited = data.limited;
            old.num_live = data.num_live;
            old.joined_count = data.joined_count;
            old.invited_count = data.invited_count;
        }

        v4::response::RoomData::Stripped(data) => {
            // Stripped state also comes for an invitation declined or taken back, and a
            // knock that was refused. The unstable form gave it for invitations and knocks
            // only, and the SDK takes any stripped state as one of those.
            if room
                .membership
                .is_some_and(|m| !matches!(m, MembershipState::Invite | MembershipState::Knock))
            {
                return None;
            }

            old.invite_state = Some(data.stripped_state);
        }

        _ => return None,
    }

    Some(old)
}

fn response_extensions(extensions: v4::response::Extensions) -> http::response::Extensions {
    let mut old = http::response::Extensions::default();

    old.to_device = extensions.to_device.map(|to_device| {
        let mut old_to_device = http::response::ToDevice::default();
        old_to_device.next_batch = to_device.next_batch;
        old_to_device.events = to_device.messages;
        old_to_device
    });

    // No `e2ee` section means that nothing changed since the last one, which is what the SDK
    // makes of key counts that are not there, in sliding sync. But a section has all the
    // counts: an algorithm it leaves out has no keys left on the server (MSC4543), which the
    // SDK has to be told.
    if let Some(e2ee) = extensions.e2ee {
        let mut counts = e2ee.device_one_time_keys_count;
        counts.entry(OneTimeKeyAlgorithm::SignedCurve25519).or_insert(UInt::MIN);

        old.e2ee.device_lists = e2ee.device_lists;
        old.e2ee.device_one_time_keys_count = counts;
        old.e2ee.device_unused_fallback_key_types = Some(e2ee.device_unused_fallback_key_types);
    }

    // (The unstable form has the accepted one's account data, thread subscriptions and
    // profiles extensions as they are.)
    old.account_data = extensions.account_data;

    // Receipts and typing come as the content of an event, where the unstable form had the
    // event: it is put around them again.
    old.receipts.rooms = extensions
        .receipts
        .rooms
        .into_iter()
        .filter_map(|(room_id, content)| Some((room_id, event("m.receipt", content.json())?)))
        .collect();
    old.typing.rooms = extensions
        .typing
        .rooms
        .into_iter()
        .filter_map(|(room_id, content)| {
            let content = to_raw_value(&content).ok()?;
            Some((room_id, event("m.typing", &content)?))
        })
        .collect();

    old.thread_subscriptions = extensions.thread_subscriptions;
    old.profiles = extensions.profiles;

    // (And the sticky events extension, under the same key: see `extensions`.)
    #[cfg(feature = "unstable-msc4354")]
    {
        old.sticky_events = extensions.sticky_events;
    }

    old
}

/// An ephemeral event of type `event_type` with `content`.
fn event<T>(event_type: &str, content: &RawJsonValue) -> Option<Raw<T>> {
    #[derive(Serialize)]
    struct Event<'a> {
        #[serde(rename = "type")]
        event_type: &'a str,
        content: &'a RawJsonValue,
    }

    to_raw_value(&Event { event_type, content }).ok().map(Raw::from_json)
}

/// Marks as left the rooms whose invitation or knock is over, where the client still has
/// them as invited or knocked.
pub(super) async fn invitations_over(client: &Client, room_ids: &[OwnedRoomId]) {
    for room_id in room_ids {
        let Some(room) = client.get_room(room_id) else { continue };

        if matches!(room.state(), RoomState::Invited | RoomState::Knocked)
            && let Err(error) = client.base_client().room_left(room_id).await
        {
            warn!(?room_id, ?error, "An invitation that is over could not be marked as left");
        }
    }
}
