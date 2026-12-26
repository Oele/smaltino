//! Sharing one's place as it changes, for a while (MSC3489, "live location", as Element has
//! it): a share starts with an event in the room's state under the user's own ID (how long
//! it lasts, from when), each new place goes as an event that points at that one, and the
//! share ends when its time is up or the user stops it, which says so in the same state.
//!
//! The core does not find the device's place itself: the clients follow it (the browser
//! while the page is open, Android in a service of its own) and hand each new one to
//! `share_location_now`, for each room it is shared in. What a share looks like to those in
//! the room is in the timeline (`EventBody::LiveLocation`).

use std::time::Duration;

use matrix_sdk::{
    BeaconError, Room,
    deserialized_responses::SyncOrStrippedState,
    ruma::{
        OwnedEventId, UserId,
        events::{SyncStateEvent, beacon_info::BeaconInfoEventContent},
    },
    sleep::sleep,
};
use serde::Serialize;

use crate::{App, Error, Place, Result};

/// A room the user shares their place in now, and until when.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LocationShare {
    pub room_id: String,
    /// When the share ends by itself, in milliseconds since the Unix epoch.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub until: u64,
}

/// The longest a share may last: as long as Element offers.
const LONGEST: Duration = Duration::from_hours(8);

/// How long a share that was started is waited for in what the device knows (see
/// `start_sharing_location`), and how often that is looked at.
const KNOWN_CHECKS: u32 = 150;
const KNOWN_CHECK_INTERVAL: Duration = Duration::from_millis(100);

impl App {
    /// Starts sharing the user's place in the room for `minutes` (at most eight hours). The
    /// place itself follows, by `share_location_now`; until the first one, the room is told
    /// that a place is coming. A share already going on in the room is ended by this one.
    pub async fn start_sharing_location(&self, room_id: &str, minutes: u32) -> Result<()> {
        self.parental.check()?;
        let room = self.room(room_id)?;
        let lasting = Duration::from_secs(u64::from(minutes) * 60).min(LONGEST);
        if lasting.is_zero() {
            return Err(Error::NotLongEnough);
        }
        crate::held::refuse_where_held(&room).await?;
        let started = room
            .start_live_location_share(u64::try_from(lasting.as_millis()).unwrap_or(u64::MAX), None)
            .await?;
        // A place goes with the share as the device knows it, which it does once sync has
        // brought the share back, a moment later: not before then, or the first place would
        // find no share to go with.
        let me = self.client.user_id().ok_or(Error::NotSignedIn)?.to_owned();
        for _ in 0..KNOWN_CHECKS {
            if own_share(&room, &me)
                .await?
                .is_some_and(|(id, _)| id == started.event_id)
            {
                break;
            }
            sleep(KNOWN_CHECK_INTERVAL).await;
        }
        Ok(())
    }

    /// Tells the room where the user is now (`uncertainty` in metres, where known), in a
    /// share going on there. Where somebody's changed identity holds that back, the latest place
    /// goes once that is settled (`held.rs`).
    pub async fn share_location_now(
        &self,
        room_id: &str,
        latitude: f64,
        longitude: f64,
        uncertainty: Option<f64>,
    ) -> Result<()> {
        let place = Place::new(latitude, longitude, uncertainty)?;
        let room = self.room(room_id)?;
        match room.send_location_beacon(place.geo_uri()).await {
            Ok(_) => Ok(()),
            Err(BeaconError::Other(e)) if crate::held::held_back(&e) => {
                self.held.hold_place(room.room_id(), place);
                Ok(())
            }
            Err(e) => Err(Error::NotSharingLocation(e.to_string())),
        }
    }

    /// Stops sharing the user's place in the room. Nothing happens where it was not shared
    /// any more.
    pub async fn stop_sharing_location(&self, room_id: &str) -> Result<()> {
        let room = self.room(room_id)?;
        self.held.forget_place(room.room_id());
        match room.stop_live_location_share().await {
            Ok(_) | Err(BeaconError::NotLive | BeaconError::NotFound) => {}
            Err(e) => return Err(Error::NotSharingLocation(e.to_string())),
        }
        // Over as the device knows it too, once sync has brought that back: so that what
        // `sharing_location` says next does not have it going on still.
        let me = self.client.user_id().ok_or(Error::NotSignedIn)?.to_owned();
        for _ in 0..KNOWN_CHECKS {
            if !own_share(&room, &me)
                .await?
                .is_some_and(|(_, share)| share.is_live())
            {
                break;
            }
            sleep(KNOWN_CHECK_INTERVAL).await;
        }
        Ok(())
    }

    /// The rooms the user shares their place in now, from what this device knows of them:
    /// for a client to go on following the place (after a restart too) and to show that
    /// it is shared.
    pub async fn sharing_location(&self) -> Result<Vec<LocationShare>> {
        let me = self.client.user_id().ok_or(Error::NotSignedIn)?.to_owned();
        let mut shares = Vec::new();
        for room in self.client.joined_rooms() {
            if let Some((_, share)) = own_share(&room, &me).await?
                && share.is_live()
            {
                shares.push(LocationShare {
                    room_id: room.room_id().to_string(),
                    until: until(&share),
                });
            }
        }
        shares.sort_by(|a, b| a.room_id.cmp(&b.room_id));
        Ok(shares)
    }
}

/// The user's latest share in the room as the device knows it, going on or not: its event
/// and what it says.
async fn own_share(
    room: &Room,
    me: &UserId,
) -> Result<Option<(OwnedEventId, BeaconInfoEventContent)>> {
    let Some(raw) = room
        .get_state_event_static_for_key::<BeaconInfoEventContent, _>(me)
        .await?
    else {
        return Ok(None);
    };
    Ok(match raw.deserialize() {
        Ok(SyncOrStrippedState::Sync(SyncStateEvent::Original(event))) => {
            Some((event.event_id, event.content))
        }
        _ => None,
    })
}

/// When a share ends by itself, in milliseconds since the Unix epoch.
fn until(share: &BeaconInfoEventContent) -> u64 {
    let lasting = u64::try_from(share.timeout.as_millis()).unwrap_or(u64::MAX);
    u64::from(share.ts.0).saturating_add(lasting)
}
