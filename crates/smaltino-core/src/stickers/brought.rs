//! Pictures that another service holds, made a pack here: fetched one by one as they are
//! asked for (`crate::outside`), looked at as the pictures of a ZIP are, and put at the
//! user's homeserver, for a new pack of a room or into the user's own.

use std::{
    collections::HashSet,
    sync::atomic::{AtomicU32, AtomicUsize, Ordering},
    time::Duration,
};

use futures_util::{StreamExt, TryStreamExt, stream};
use matrix_sdk::{RoomState, ruma::TransactionId};
use serde::Serialize;
use serde_json::{Value, json};
use url::Url;

use super::{
    CREDIT_CHARS, EMOTICON, NAME_CHARS, OWN_BEFORE, PACK, PackImage, PackUse, emoji_zip, pack_name,
    shown_line,
};
use crate::{
    App, Error, Result,
    outside::{Outside, Problem},
    words::t,
};

/// How many pictures are fetched, looked at and uploaded side by side.
const AT_ONCE: usize = 4;

/// How large all pictures of one import may be together.
const ALL_AT_MOST: usize = 64 * 1024 * 1024;

/// How long one picture may take to come.
pub(super) const PICTURE_WITHIN: Duration = Duration::from_secs(20);

/// After this many in a row that did not come, the service is taken for gone.
const FAILED_AT_MOST: u32 = 8;

/// How large the user's own pack may become, which is one piece of what the account keeps:
/// as large as a room's pack may be (`emoji_zip::packs`), and what a picture in it takes
/// beside its name, about.
const OWN_AT_MOST: usize = 56 * 1024;
const PER_PICTURE: usize = 260;

/// How many pictures came to stand in the pack, and how many could not be had or were none.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Brought {
    pub added: u32,
    pub left_out: u32,
}

/// One picture to bring: what it is to be called, what it shows, and where it is.
pub(super) struct Wanted {
    pub(super) name: String,
    pub(super) body: Option<String>,
    pub(super) url: Url,
}

/// The pack they go into: a new one of `room` called `title`, or the user's own.
pub(super) struct Target<'a> {
    pub(super) room: Option<&'a str>,
    pub(super) title: &'a str,
    /// Whom they are owed to.
    pub(super) credit: Option<String>,
    pub(super) usage: PackUse,
}

/// What the credit of a pack says once pictures of someone else's are added to it.
fn owed_to_both(before: Option<&str>, credit: Option<&str>) -> Option<String> {
    let both = match (before, credit) {
        (Some(before), Some(credit)) if before.contains(credit) => before.to_owned(),
        (Some(before), Some(credit)) => format!("{before}, {credit}"),
        (one, other) => one.or(other)?.to_owned(),
    };
    shown_line(&both, CREDIT_CHARS)
}

impl App {
    /// What asks other services, made when it is first needed.
    pub(super) fn outside(&self) -> std::result::Result<&Outside, Problem> {
        if let Some(outside) = self.outside.get() {
            return Ok(outside);
        }
        let made = Outside::new(crate::transport::plain_http_allowed())?;
        Ok(self.outside.get_or_init(|| made))
    }

    /// The names taken where the pack goes; refused where the user may not make one.
    async fn names_taken(&self, room: Option<&str>) -> Result<HashSet<String>> {
        let packs = if let Some(id) = room {
            if self.room(id)?.state() != RoomState::Joined {
                return Err(Error::CannotAddEmoji);
            }
            let (packs, may_change) = self.packs().with_permissions(id, EMOTICON).await?;
            if !may_change {
                return Err(Error::CannotAddEmoji);
            }
            packs
        } else {
            vec![self.packs().own_pack(super::ANY).await]
        };
        Ok(packs
            .into_iter()
            .flat_map(|pack| pack.images)
            .map(|image| image.name.to_ascii_lowercase())
            .collect())
    }

    /// Fetches what is `wanted`, and puts what is a picture at the user's homeserver. One
    /// that does not come, or is none, is left out; an error where none is left, or where the
    /// service is gone.
    async fn pictures_from_outside(
        &self,
        wanted: Vec<Wanted>,
        picture_at_most: usize,
        read: impl Fn(Vec<u8>) -> Option<Vec<u8>>,
    ) -> Result<Vec<PackImage>> {
        let outside = self.outside().map_err(|p| p.about(""))?;
        let (size, failed) = (AtomicUsize::new(0), AtomicU32::new(0));
        let (size, failed, read) = (&size, &failed, &read);
        let images: Vec<Option<PackImage>> = stream::iter(wanted)
            .map(|one| async move {
                if failed.load(Ordering::Relaxed) >= FAILED_AT_MOST {
                    return Ok(None);
                }
                let got = outside
                    .fetch_kept(&one.url, picture_at_most, PICTURE_WITHIN)
                    .await;
                let bytes = match got {
                    Ok(bytes) => bytes,
                    Err(Problem::NoAnswer) => {
                        failed.fetch_add(1, Ordering::Relaxed);
                        return Ok(None);
                    }
                    Err(_) => return Ok(None),
                };
                failed.store(0, Ordering::Relaxed);
                let Some(picture) = read(bytes)
                    .filter(|b| size.fetch_add(b.len(), Ordering::Relaxed) + b.len() <= ALL_AT_MOST)
                    .and_then(|bytes| emoji_zip::one_picture(bytes).ok())
                else {
                    return Ok(None);
                };
                let bytes = picture.bytes.len() as u64;
                let url = self.upload_for_pack(picture.mime, picture.bytes).await?;
                Ok::<_, Error>(Some(PackImage {
                    body: one.body.unwrap_or_else(|| one.name.clone()),
                    name: one.name,
                    url,
                    mime: Some(picture.mime.to_owned()),
                    width: Some(picture.width),
                    height: Some(picture.height),
                    size: Some(bytes),
                }))
            })
            .buffered(AT_ONCE)
            .try_collect()
            .await?;
        if failed.load(Ordering::Relaxed) >= FAILED_AT_MOST {
            return Err(Error::Outside(t(
                "the pictures no longer come; nothing was added",
            )));
        }
        let images: Vec<PackImage> = images.into_iter().flatten().collect();
        if images.is_empty() {
            return Err(Error::Outside(t(
                "none of these pictures could be had or used",
            )));
        }
        Ok(images)
    }

    /// Fetches what is `wanted`, and makes the pack of it, or adds it to the user's own.
    /// `read` makes the picture of what came (Signal's come locked). Nothing is written where
    /// no picture came ([`App::pictures_from_outside`]).
    pub(super) async fn bring(
        &self,
        target: Target<'_>,
        wanted: Vec<Wanted>,
        picture_at_most: usize,
        read: impl Fn(Vec<u8>) -> Option<Vec<u8>>,
    ) -> Result<Brought> {
        self.parental.check()?;
        let title = shown_line(target.title, NAME_CHARS).unwrap_or_default();
        if target.room.is_some()
            && (title.is_empty() || target.title.trim().chars().count() > NAME_CHARS)
        {
            return Err(Error::BadPackDetails);
        }
        let mut used = self.names_taken(target.room).await?;
        let all = wanted.len();
        if target.room.is_none() {
            let kept = self.packs().kept(OWN_BEFORE).await;
            let more: usize = wanted.iter().map(|one| one.name.len() + PER_PICTURE).sum();
            if kept.map_or(0, |kept| kept.to_string().len()) + more > OWN_AT_MOST {
                return Err(Error::OwnPackFull);
            }
        }
        let images: Vec<PackImage> = self
            .pictures_from_outside(wanted, picture_at_most, read)
            .await?
            .into_iter()
            .map(|mut image| {
                let name = pack_name(&image.name).unwrap_or_else(|_| "picture".to_owned());
                image.name = emoji_zip::unique_name(name, &mut used);
                image
            })
            .collect();
        let added = images.len();
        if let Some(room) = target.room {
            let room = self.room(room)?;
            let images = images.into_iter().map(|image| {
                let mut entry = json!({"url": image.url, "info": {
                    "mimetype": image.mime, "w": image.width, "h": image.height, "size": image.size,
                }});
                if image.body != image.name {
                    entry["body"] = Value::String(image.body);
                }
                (image.name, entry)
            });
            let credit = target.credit.as_deref();
            for content in emoji_zip::packs(&title, credit, target.usage, images.collect())? {
                let key = TransactionId::new();
                self.write_pack(room.room_id(), PACK, key.as_str(), &content)
                    .await?;
            }
        } else {
            let before = self.packs().own_pack(super::ANY).await.attribution;
            let owed = owed_to_both(before.as_deref(), target.credit.as_deref());
            self.put_in_own_pack(images, owed.as_deref(), target.usage)
                .await?;
        }
        if let Ok(outside) = self.outside() {
            outside.forget();
        }
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        Ok(Brought {
            added: count(added),
            left_out: count(all - added),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{CREDIT_CHARS, owed_to_both};

    #[test]
    fn a_pack_of_ones_own_says_whom_all_of_it_is_owed_to() {
        assert_eq!(owed_to_both(None, None), None);
        assert_eq!(owed_to_both(None, Some("Ada")).as_deref(), Some("Ada"));
        assert_eq!(owed_to_both(Some("Ada"), None).as_deref(), Some("Ada"));
        assert_eq!(
            owed_to_both(Some("OpenMoji"), Some("Ada")).as_deref(),
            Some("OpenMoji, Ada")
        );
        assert_eq!(
            owed_to_both(Some("OpenMoji, Ada"), Some("Ada")).as_deref(),
            Some("OpenMoji, Ada")
        );
        let long = owed_to_both(Some(&"x".repeat(CREDIT_CHARS)), Some("Ada")).unwrap();
        assert_eq!(long.chars().count(), CREDIT_CHARS);
    }
}
