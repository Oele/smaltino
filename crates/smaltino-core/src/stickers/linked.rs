//! Packs from elsewhere, by the link to the room that holds them. A link is only looked
//! behind here: nothing is joined and nothing is added by it. Joining is `App::join`, a
//! step of its own that the interface asks about first; adding (`App::add_packs`) works
//! only for a room the user is in, and only for packs it holds.

use matrix_sdk::{RoomState, ruma::RoomOrAliasId};
use serde::Serialize;

use super::ImagePack;
use crate::{App, Error, Result, RoomPreview};

/// How many packs of a room are shown behind a link; a room is not likely to have more, and
/// one that was made to, does not fill the screen and the memory.
const SHOWN_AT_MOST: usize = 50;

/// In a room with more people than this, the packs are not looked at before it is joined:
/// they can be had only with the whole state of the room, everyone in it included.
const LOOKED_INTO_AT_MOST: u64 = 5000;

/// What a link to a room leads to, for its packs.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LinkedPacks {
    pub room: RoomPreview,
    /// What to join the room by (`App::join`) where the user is not in it; its packs cannot
    /// be added before that.
    pub address: Option<String>,
    /// The packs with a picture in them. None where they are not shown to those outside the
    /// room (or it is too large to look into): then only joining it tells.
    pub packs: Option<Vec<ImagePack>>,
}

impl App {
    /// The room behind a link, or behind an address or ID as it is written, with its packs
    /// as far as they can be seen from here. Asks the server; changes nothing.
    pub async fn packs_behind(&self, link: &str) -> Result<LinkedPacks> {
        // Parental control: rooms are not looked for while it holds, as they are not joined.
        self.parental.check()?;
        let link = link.trim();
        let not_a_room = || Error::NotARoomAddress(link.chars().take(200).collect());
        let as_link = match <&RoomOrAliasId>::try_from(link) {
            Ok(_) => format!("https://matrix.to/#/{link}"),
            Err(_) => link.to_owned(),
        };
        let target = self.link_target(&as_link).await?.ok_or_else(not_a_room)?;
        let by = target
            .room_id
            .as_deref()
            .or(target.address.as_deref())
            .ok_or_else(not_a_room)?;
        let mut room = self.room_preview(by).await?;
        // (A room joined a moment ago may be known here as joined before the preview is.)
        room.joined = target.joined;
        let packs = if room.joined {
            Some(self.packs().held_by(&room.id).await?.packs)
        } else if room.members > LOOKED_INTO_AT_MOST {
            None
        } else {
            // Told to anyone where the room can be read by anyone; refused otherwise.
            match self.packs().held_by(&room.id).await {
                Ok(held) => Some(held.packs),
                Err(e) => {
                    tracing::debug!("the packs of {} are not shown from outside: {e}", room.id);
                    None
                }
            }
        };
        Ok(LinkedPacks {
            address: target.address.filter(|_| !target.joined),
            room,
            packs: packs.map(|packs| {
                packs
                    .into_iter()
                    .filter(|pack| !pack.images.is_empty())
                    .take(SHOWN_AT_MOST)
                    .collect()
            }),
        })
    }

    /// Has packs of a room with the user in every room, by their keys. Refused for a room
    /// the user is not in: this joins nothing.
    pub async fn add_packs(&self, room_id: &str, keys: &[String]) -> Result<()> {
        let room = self.room(room_id).map_err(|_| Error::NotInRoom)?;
        self.parental.check_room(&room)?;
        if room.state() != RoomState::Joined {
            return Err(Error::NotInRoom);
        }
        let held = self.packs().held_by(room_id).await?.packs;
        if keys.is_empty() || !keys.iter().all(|key| held.iter().any(|p| p.key == *key)) {
            return Err(Error::NoSuchPack);
        }
        for key in keys {
            self.set_pack_everywhere(room_id, key, true).await?;
        }
        Ok(())
    }
}
