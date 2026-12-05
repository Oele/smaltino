//! Going to a date in a conversation (as Element offers it from the line of a day): the
//! homeserver says which event of the room was the first on or after a moment (MSC3030, in
//! the specification since 1.6), and the clients open the conversation there, as they do at
//! a message found by searching.

use matrix_sdk::ruma::{
    MilliSecondsSinceUnixEpoch, UInt,
    api::{Direction, client::room::get_event_by_timestamp, error::ErrorKind},
};

use crate::{App, Result};

impl App {
    /// The ID of the room's first event at or after `timestamp` (milliseconds since the
    /// Unix epoch; 0 for the room's very start), or none where nothing was said since.
    pub async fn event_at(&self, room_id: &str, timestamp: u64) -> Result<Option<String>> {
        let room = self.room(room_id)?;
        let at = MilliSecondsSinceUnixEpoch(UInt::new_saturating(timestamp));
        let request = get_event_by_timestamp::v1::Request::new(
            room.room_id().to_owned(),
            at,
            Direction::Forward,
        );
        match self.client.send(request).await {
            Ok(found) => Ok(Some(found.event_id.to_string())),
            Err(e) if matches!(e.client_api_error_kind(), Some(ErrorKind::NotFound)) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
}
