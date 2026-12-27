//! Joining a room, however long the server takes over it.
//!
//! To join a large room on another server the homeserver fetches the room's state and the
//! keys of everyone's servers first: minutes, for a room of thousands (eleven for one in
//! December 2026). All that while the request to join stays open, and what comes back in the
//! end need not be the server's answer: a proxy on the way has a time limit of its own and
//! says 504, the device changes networks, or a server that is asked a second time says that a
//! join is in progress already. None of these says that the join failed, and it goes on at
//! the server. So here they are no failure: the server is asked again after a while, which it
//! answers at once when the join is through, and meanwhile sync is watched, which brings the
//! room as well. Only the server's own refusal ends it, or a server that was not reached at
//! all.
//!
//! The apps say after a few seconds that this can take minutes, and let the user go on
//! meanwhile (web/src/joins.tsx, Android's ui/Joins.kt, iOS's Joins.swift).

use std::{pin::pin, time::Duration};

use futures_util::future::{Either, select};
use matrix_sdk::{
    HttpError, Room, RoomState,
    config::RequestConfig,
    ruma::{
        OwnedRoomId, OwnedServerName, RoomAliasId, RoomId, RoomOrAliasId,
        api::error::{ErrorBody, ErrorKind, RetryAfter},
        time::Instant,
    },
    sleep::sleep,
};

use crate::{App, Error, Result};

/// How long one request to join may stay open, where the app holds the clock (in a browser
/// the browser does). Long, as some servers stop joining when whoever asked hangs up.
const ONE_ASKING: Duration = Duration::from_mins(15);

/// How long a join is asked about in all, before the user is told that the server did not
/// say how it went.
const ASKED_FOR: Duration = Duration::from_hours(1);

/// How long after an answer that left the join going on the server is asked again: twice as
/// long each time, up to the second.
const ASKED_AGAIN_AFTER: Duration = Duration::from_secs(2);
const ASKED_AGAIN_WITHIN: Duration = Duration::from_secs(30);

/// A request that broke off after this long had reached the server, which goes on with it. One
/// that broke off sooner did not get there: offline, or the server is not there.
const REACHED_AFTER: Duration = Duration::from_secs(5);

/// When sync is looked at for the room, and how often from then on: most joins are answered
/// long before.
const SYNC_WATCHED_AFTER: Duration = Duration::from_secs(5);
const SYNC_WATCHED_EVERY: Duration = Duration::from_secs(1);

/// How long the answer to the request gets to come after sync brought the room: the SDK does
/// the last things of a join with it.
const ANSWER_MAY_FOLLOW: Duration = Duration::from_secs(3);

/// What a room is joined by.
pub(crate) enum Way<'a> {
    /// Its ID, on this server or by an invitation.
    Id(&'a RoomId),
    /// Its address or ID, through servers that know it.
    Through(&'a RoomOrAliasId, &'a [OwnedServerName]),
}

/// What is to be done after a request to join that brought no join.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    /// It failed: told to the user.
    Tell,
    /// The join may be going on: the server is asked again.
    Ask,
    /// The server has too much to do, and is asked again after this long.
    AskAfter(Duration),
}

/// What comes after a request to join that ended with `error` after `lasted`; `going_on` where
/// an earlier one had reached the server.
fn next(error: &Error, lasted: Duration, going_on: bool) -> Next {
    let Error::Sdk(error) = error else {
        return Next::Tell;
    };
    let reached = going_on || lasted >= REACHED_AFTER;
    if let matrix_sdk::Error::Http(http) = error
        && let HttpError::Reqwest(broken) = &**http
    {
        // A server refused for plain HTTP was not asked at all.
        if crate::transport::refused(error) {
            return Next::Tell;
        }
        #[cfg(not(target_family = "wasm"))]
        if broken.is_connect() && !going_on {
            return Next::Tell;
        }
        return if reached || broken.is_timeout() {
            Next::Ask
        } else {
            Next::Tell
        };
    }
    let Some(answer) = error.as_client_api_error() else {
        return Next::Tell;
    };
    if let Some(ErrorKind::LimitExceeded(limit)) = answer.error_kind() {
        return match limit.retry_after {
            Some(RetryAfter::Delay(wait)) => Next::AskAfter(wait.max(ASKED_AGAIN_AFTER)),
            _ => Next::Ask,
        };
    }
    match &answer.body {
        // What a homeserver says of a join is its last word, but for this. (Asaroton said it
        // until 24 December 2026; there is no code for it.)
        ErrorBody::Standard(said) => {
            if said.message.to_lowercase().contains("already in progress") {
                Next::Ask
            } else {
                Next::Tell
            }
        }
        // Not a homeserver's words, so those of a proxy before it.
        _ => match answer.status_code.as_u16() {
            // Its time was up, waiting for the homeserver (524 is Cloudflare's).
            504 | 524 => Next::Ask,
            // It lost the homeserver: one that starts again comes back.
            502 | 503 | 520..=523 if reached => Next::Ask,
            _ => Next::Tell,
        },
    }
}

/// What the first of the two to finish came to, with the other gone by then, and what it held
/// or stood in line for let go of. (`select` alone leaves it where the caller pinned it, no
/// longer going on: the SDK's lock on its store, which a join's answer takes at its end to note
/// a conversation of two, was then never free again, for the same note below nor for any sync.
/// The device heard nothing more until the app was started again.)
async fn first<A, B>(one: impl Future<Output = A>, other: impl Future<Output = B>) -> Either<A, B> {
    match select(pin!(one), pin!(other)).await {
        Either::Left((one, _)) => Either::Left(one),
        Either::Right((other, _)) => Either::Right(other),
    }
}

impl App {
    /// Joins a room, and returns it once the server says that the user is in it, or sync does:
    /// after minutes, for a large room on another server (see the top of this file).
    pub(crate) async fn join_by(&self, way: Way<'_>) -> Result<Room> {
        // (What the SDK notes of a conversation of two when it has the answer.)
        let direct = match &way {
            Way::Id(id) => match self.client.get_room(id) {
                Some(room) if room.state() == RoomState::Invited => {
                    room.is_direct().await.unwrap_or_default()
                }
                _ => false,
            },
            Way::Through(..) => false,
        };
        match first(self.asked_until_joined(&way), self.brought_by_sync(&way)).await {
            Either::Left(joined) => joined,
            Either::Right(room) => {
                tracing::info!(room = %room.room_id(), "joined, as sync says; the server's answer did not come");
                if direct && let Err(e) = room.set_is_direct(true).await {
                    tracing::warn!(room = %room.room_id(), "not noted as a conversation of two: {e}");
                }
                Ok(room)
            }
        }
    }

    /// Asks the server to join the room until it says how that went.
    async fn asked_until_joined(&self, way: &Way<'_>) -> Result<Room> {
        let begun = Instant::now();
        let mut again_after = ASKED_AGAIN_AFTER;
        let mut going_on = false;
        loop {
            let asked = Instant::now();
            let error = match self.pausing.through(|| self.asked_to_join(way)).await {
                Ok(room) => return Ok(room),
                Err(e) => e,
            };
            let wait = match next(&error, asked.elapsed(), going_on) {
                Next::Tell => return Err(error),
                Next::Ask => {
                    going_on = true;
                    let wait = again_after;
                    again_after = (again_after * 2).min(ASKED_AGAIN_WITHIN);
                    wait
                }
                Next::AskAfter(wait) => wait,
            };
            if begun.elapsed() + wait > ASKED_FOR {
                tracing::warn!("a join the server never answered for: {error}");
                return Err(Error::JoinUnanswered);
            }
            tracing::info!(
                "no answer yet to a join, which is asked about again in {} s: {error}",
                wait.as_secs()
            );
            sleep(wait).await;
        }
    }

    async fn asked_to_join(&self, way: &Way<'_>) -> Result<Room> {
        // (Not asked again by the SDK, which does so for a quarter of an hour, natively, for
        // any answer of 500 and up: a server that could not join says so in such an answer.)
        let config = RequestConfig::new().disable_retry().timeout(ONE_ASKING);
        Ok(match way {
            Way::Id(id) => {
                self.client
                    .join_room_by_id_with_config(id, Some(config))
                    .await?
            }
            Way::Through(address, via) => {
                self.client
                    .join_room_by_id_or_alias_with_config(address, via, Some(config))
                    .await?
            }
        })
    }

    /// Returns the room once this device knows from sync that the user is in it, and never
    /// where that does not come.
    async fn brought_by_sync(&self, way: &Way<'_>) -> Room {
        sleep(SYNC_WATCHED_AFTER).await;
        let id = loop {
            match self.id_of(way).await {
                Ok(id) => break id,
                Err(e) => tracing::debug!("which room is being joined is not known yet: {e}"),
            }
            sleep(ASKED_AGAIN_WITHIN).await;
        };
        loop {
            if let Some(room) = self.client.get_room(&id)
                && room.state() == RoomState::Joined
            {
                sleep(ANSWER_MAY_FOLLOW).await;
                return room;
            }
            sleep(SYNC_WATCHED_EVERY).await;
        }
    }

    async fn id_of(&self, way: &Way<'_>) -> Result<OwnedRoomId> {
        let address = match way {
            Way::Id(id) => return Ok((*id).to_owned()),
            Way::Through(address, _) => *address,
        };
        Ok(match <&RoomId>::try_from(address) {
            Ok(id) => id.to_owned(),
            Err(alias) => self.id_of_alias(alias).await?,
        })
    }

    async fn id_of_alias(&self, alias: &RoomAliasId) -> Result<OwnedRoomId> {
        Ok(self.client.resolve_room_alias(alias).await?.room_id)
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::{
        RumaApiError,
        ruma::{
            api::error::{
                Error as Refusal, FromHttpResponseError, LimitExceededErrorData, StandardErrorBody,
            },
            exports::http::StatusCode,
        },
    };

    use super::*;

    const SOON: Duration = Duration::from_millis(80);
    const LATE: Duration = Duration::from_secs(60);

    /// The answer `status` with `body`, to a request to join.
    fn answer(status: u16, body: ErrorBody) -> Error {
        let refusal = Refusal::new(StatusCode::from_u16(status).unwrap(), body);
        let http = HttpError::Api(Box::new(FromHttpResponseError::Server(
            RumaApiError::MatrixError(refusal),
        )));
        Error::Sdk(http.into())
    }

    fn said(status: u16, kind: ErrorKind, words: &str) -> Error {
        let body = ErrorBody::Standard(StandardErrorBody::new(kind, words.to_owned()));
        answer(status, body)
    }

    fn page(status: u16) -> Error {
        let body = ErrorBody::NotJson {
            bytes: "<html>Gateway Time-out</html>".into(),
            deserialization_error: std::sync::Arc::new(
                serde_json::from_str::<serde_json::Value>("<").unwrap_err(),
            ),
        };
        answer(status, body)
    }

    /// Sync brings the room while the server's answer to the join is at its last, holding a lock
    /// or in line for one: whatever is done next that needs the lock has it.
    #[tokio::test]
    async fn the_one_that_came_second_holds_nothing() {
        let lock = tokio::sync::Mutex::new(());
        let held = async {
            let _held = lock.lock().await;
            sleep(LATE).await;
        };
        let brought = first(held, sleep(SOON)).await;
        assert!(matches!(brought, Either::Right(())));
        drop(lock.try_lock().expect("let go of"));

        let own = lock.lock().await;
        let in_line = async {
            let _held = lock.lock().await;
        };
        let brought = first(in_line, sleep(SOON)).await;
        assert!(matches!(brought, Either::Right(())));
        drop(own);
        let after = matrix_sdk::timeout::timeout(lock.lock(), LATE).await;
        assert!(after.is_ok(), "the lock went to one that no longer asks");
    }

    /// A proxy whose time was up, and a join that is going on already, are no failure:
    /// however soon they come.
    #[test]
    fn a_join_that_goes_on_is_asked_about_again() {
        for lasted in [SOON, LATE] {
            for status in [504, 524] {
                assert_eq!(next(&page(status), lasted, false), Next::Ask, "{status}");
            }
            let words = "a join to this room is already in progress";
            let going_on = said(403, ErrorKind::Forbidden, words);
            assert_eq!(next(&going_on, lasted, false), Next::Ask);
        }
        let own_shape = answer(
            504,
            ErrorBody::Json(serde_json::json!({ "message": "late" })),
        );
        assert_eq!(next(&own_shape, SOON, false), Next::Ask);
    }

    /// What the homeserver itself says is told, also of a join it was asked about before; a
    /// gateway error of its own among it (it could not join through any server).
    #[test]
    fn a_refusal_is_told() {
        for going_on in [false, true] {
            for error in [
                said(
                    403,
                    ErrorKind::Forbidden,
                    "You are not invited to this room.",
                ),
                said(404, ErrorKind::NotFound, "No known servers"),
                said(502, ErrorKind::Unknown, "no server could be reached"),
                said(504, ErrorKind::Unknown, "the other server did not answer"),
                page(404),
                Error::ParentalControl,
            ] {
                assert_eq!(next(&error, LATE, going_on), Next::Tell, "{error}");
            }
        }
    }

    /// A proxy that lost the homeserver: told where it did so at once, as the server is not
    /// there; asked again where the join had begun.
    #[test]
    fn a_server_that_starts_again_is_asked_again() {
        assert_eq!(next(&page(502), SOON, false), Next::Tell);
        assert_eq!(next(&page(502), SOON, true), Next::Ask);
        assert_eq!(next(&page(503), LATE, false), Next::Ask);
    }

    #[test]
    fn a_server_with_too_much_to_do_is_asked_when_it_says() {
        let limited = |wait| {
            let mut limit = LimitExceededErrorData::new();
            limit.retry_after = Some(RetryAfter::Delay(wait));
            said(429, ErrorKind::LimitExceeded(limit), "Too many requests")
        };
        assert_eq!(
            next(&limited(LATE), SOON, false),
            Next::AskAfter(LATE),
            "as long as it says"
        );
        assert_eq!(
            next(&limited(SOON), SOON, false),
            Next::AskAfter(ASKED_AGAIN_AFTER),
            "not at once"
        );
    }

    /// A server that is not there is told at once; one that was asked before is asked again.
    #[tokio::test]
    async fn a_server_not_reached_is_told_at_once() {
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = closed.local_addr().unwrap().port();
        drop(closed);
        let refused = reqwest::Client::new()
            .post(format!("http://127.0.0.1:{port}/_matrix/client/v3/join/x"))
            .send()
            .await
            .unwrap_err();
        let error = Error::Sdk(HttpError::Reqwest(refused).into());
        assert_eq!(next(&error, LATE, false), Next::Tell);
        assert_eq!(next(&error, SOON, true), Next::Ask);
    }
}
