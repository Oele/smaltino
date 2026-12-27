//! Sharing one's place as it changes, for a while (MSC3489, "live location", as Element has
//! it): a share starts with an event in the room's state under the user's own ID (how long
//! it lasts, from when), each new place goes as an event that points at that one, and the
//! share ends when its time is up or the user stops it, which says so in the same state.
//!
//! The core does not find the device's place itself: the clients follow it (the browser
//! while the page is open, Android in a service of its own) and hand each new one to
//! `share_location_now`, for each room it is shared in. What a share looks like to those in
//! the room is in the timeline (`EventBody::LiveLocation`).

use std::{collections::HashSet, time::Duration};

use matrix_sdk::{
    BeaconError, Room,
    config::RequestConfig,
    deserialized_responses::SyncOrStrippedState,
    ruma::{
        MilliSecondsSinceUnixEpoch, OwnedEventId, OwnedUserId, UserId,
        events::{SyncStateEvent, beacon::BeaconEventContent, beacon_info::BeaconInfoEventContent},
    },
    sleep::sleep,
};
use serde::Serialize;

use crate::{App, Error, Place, Result, clock::Clock};

/// A room the user shares their place in now, and until when.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LocationShare {
    pub room_id: String,
    /// When the share ends by itself, by this device's clock, also where that is wrong
    /// (`clock.rs`): milliseconds since the Unix epoch.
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
        let me = self.client.user_id().ok_or(Error::NotSignedIn)?.to_owned();
        // (From now by the homeserver's clock: the others reckon by it when it is over. The
        // SDK's own way to start one takes this device's.)
        let now = MilliSecondsSinceUnixEpoch(self.clock().now().try_into().unwrap_or_default());
        let share = BeaconInfoEventContent::new(None, lasting, true, Some(now));
        let started = room.send_state_event_for_key(&me, share).await?;
        // A place goes with the share as the device knows it, which it does once sync has
        // brought the share back, a moment later: not before then, or the first place would
        // find no share to go with.
        for _ in 0..KNOWN_CHECKS {
            if share_of(&room, &me)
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
        let me = self.client.user_id().ok_or(Error::NotSignedIn)?.to_owned();
        let (started, share) = share_of(&room, &me)
            .await?
            .ok_or_else(|| Error::NotSharingLocation(BeaconError::NotFound.to_string()))?;
        // (The SDK's own way to send one asks this device's clock whether the share goes on.)
        if !is_on(&share, self.clock()) {
            return Err(Error::NotSharingLocation(BeaconError::NotLive.to_string()));
        }
        let sent = room
            .send(BeaconEventContent::new(started, place.geo_uri(), None))
            .with_request_config(RequestConfig::new().retry_limit(6))
            .await;
        match sent {
            Ok(_) => Ok(()),
            Err(e) if crate::held::held_back(&e) => {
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
            if !share_of(&room, &me)
                .await?
                .is_some_and(|(_, share)| is_on(&share, self.clock()))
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
            if let Some((_, share)) = share_of(&room, &me).await?
                && is_on(&share, self.clock())
            {
                shares.push(LocationShare {
                    room_id: room.room_id().to_string(),
                    until: self.clock().ahead().ours(until(&share)),
                });
            }
        }
        shares.sort_by(|a, b| a.room_id.cmp(&b.room_id));
        Ok(shares)
    }
}

/// The latest share of `user` in the room as the device knows it, going on or not: its event
/// and what it says.
async fn share_of(
    room: &Room,
    user: &UserId,
) -> Result<Option<(OwnedEventId, BeaconInfoEventContent)>> {
    let Some(raw) = room
        .get_state_event_static_for_key::<BeaconInfoEventContent, _>(user)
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

/// Whether a share goes on: neither stopped, nor over by the homeserver's clock.
fn is_on(share: &BeaconInfoEventContent, clock: &Clock) -> bool {
    share.live && clock.now() < until(share)
}

/// The shares among `shares` (whose event, by whom) that this device's clock alone has over:
/// neither stopped nor replaced, as the state of the room says. The SDK's timeline says of a
/// share only whether it goes on by that clock.
pub(crate) async fn not_stopped(
    room: &Room,
    shares: Vec<(OwnedEventId, OwnedUserId)>,
) -> HashSet<OwnedEventId> {
    let mut on = HashSet::new();
    for (event_id, sender) in shares {
        if let Ok(Some((latest, share))) = share_of(room, &sender).await
            && latest == event_id
            && share.live
        {
            on.insert(event_id);
        }
    }
    on
}

/// When a share ends by itself, by the homeserver's clock: milliseconds since the Unix epoch.
fn until(share: &BeaconInfoEventContent) -> u64 {
    let lasting = u64::try_from(share.timeout.as_millis()).unwrap_or(u64::MAX);
    u64::from(share.ts.0).saturating_add(lasting)
}
