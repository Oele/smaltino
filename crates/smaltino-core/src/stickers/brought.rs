//! Pictures that another service holds, made a pack here: fetched one by one as they are
//! asked for (`crate::outside`), looked at as the pictures of a ZIP are, and put at the
//! user's homeserver, for a new pack of a room or into the user's own.

use std::{
    collections::HashSet,
    sync::{
        Mutex,
        atomic::{AtomicU32, AtomicUsize, Ordering},
    },
    time::Duration,
};

use futures_util::{StreamExt, TryStreamExt, stream};
use matrix_sdk::{
    RoomState,
    config::RequestConfig,
    ruma::{
        TransactionId,
        api::error::{ErrorKind, RetryAfter},
    },
    sleep::sleep,
};
use serde::Serialize;
use serde_json::{Value, json};
use url::Url;

use super::{
    CREDIT_CHARS, EMOTICON, NAME_CHARS, PACK, PackImage, PackUse, WAITED_FOR, emoji_zip, own,
    pack_name, picture::Picture, shown_line,
};
use crate::{
    App, Callback, Error, Result,
    outside::{Outside, Problem},
    words::t,
};

/// How many pictures are fetched, looked at and uploaded side by side.
const AT_ONCE: usize = 4;

/// How large all pictures of one import may be together.
const ALL_AT_MOST: usize = 64 * 1024 * 1024;

/// How long one picture may take to go up.
const UPLOADED_WITHIN: Duration = Duration::from_secs(60);

/// How long one picture may take to come.
pub(super) const PICTURE_WITHIN: Duration = Duration::from_secs(20);

/// After this many in a row that did not come, the service is taken for gone; and so is the
/// user's homeserver, after this many that it gave no answer to.
const FAILED_AT_MOST: u32 = 8;

/// How often a picture is offered to a homeserver that asks to wait, and how long at most
/// it is waited for each time.
const OFFERED_AT_MOST: u32 = 4;
const WAITED_AT_MOST: Duration = Duration::from_secs(30);

/// How far an import is: how many of `all` its pictures were fetched and uploaded, or left out.
/// With the last of them the pack is written, which is not to be stopped halfway.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Bringing {
    pub done: u32,
    pub all: u32,
}

/// How many pictures came to stand in the pack, and how many could not be had, were none, or
/// were not taken by the user's homeserver.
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

/// The pictures of an import at the user's homeserver, of which the pack is still to be written.
pub(super) struct Ready<'a> {
    target: Target<'a>,
    /// The pack's name as it is written.
    title: String,
    images: Vec<PackImage>,
    left_out: u32,
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Whether the server gave an answer at all, be it one of a proxy before it that says no.
fn was_answered(error: &Error) -> bool {
    let answer = match error {
        Error::Sdk(e) => e.as_client_api_error(),
        Error::Http(e) => e.as_client_api_error(),
        _ => None,
    };
    answer.is_some_and(|answer| answer.status_code.is_client_error())
}

/// What the credit of a pack says once pictures of someone else's are added to it.
pub(super) fn owed_to_both(before: Option<&str>, credit: Option<&str>) -> Option<String> {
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

    /// The names taken where a new pack of a room goes; refused where the user may not make
    /// one. (In the user's own pack it is the server that knows, at the end.)
    async fn names_taken(&self, room: Option<&str>) -> Result<HashSet<String>> {
        let Some(id) = room else {
            return Ok(HashSet::new());
        };
        if self.room(id)?.state() != RoomState::Joined {
            return Err(Error::CannotAddEmoji);
        }
        let (packs, may_change) = self
            .packs()
            .with_permissions(id, EMOTICON, WAITED_FOR)
            .await?;
        if !may_change {
            return Err(Error::CannotAddEmoji);
        }
        Ok(packs
            .into_iter()
            .flat_map(|pack| pack.images)
            .map(|image| image.name.to_ascii_lowercase())
            .collect())
    }

    /// Puts a picture at the user's homeserver, which may ask to wait a while: an import is
    /// many at once. (The SDK waits by itself, but not in a browser. And it goes on for a
    /// quarter of an hour where the server is broken: here a few times is enough.)
    async fn offer(&self, picture: Picture) -> Result<String> {
        let mime = picture.mime;
        let kind = mime.parse().map_err(|_| Error::BadMime(mime.to_owned()))?;
        for _ in 1..OFFERED_AT_MOST {
            let once = RequestConfig::short_retry().timeout(UPLOADED_WITHIN);
            let bytes = picture.bytes.clone();
            let sent = self.client.media().upload(&kind, bytes, Some(once));
            let refused = match sent.await {
                Ok(sent) => return Ok(sent.content_uri.to_string()),
                Err(e) => Error::from(e),
            };
            let Some(ErrorKind::LimitExceeded(limit)) = refused.refused_as() else {
                return Err(refused);
            };
            let wait = match limit.retry_after {
                Some(RetryAfter::Delay(wait)) => wait,
                _ => Duration::from_secs(1),
            };
            sleep(wait.min(WAITED_AT_MOST)).await;
        }
        self.put_up(picture).await
    }

    /// Fetches what is `wanted`, and puts what is a picture at the user's homeserver. One
    /// that does not come, or is none, is left out, and so is one that the homeserver does not
    /// take; an error where none is left, or where the service, the session or the homeserver
    /// is gone.
    async fn pictures_from_outside(
        &self,
        wanted: Vec<Wanted>,
        picture_at_most: usize,
        read: impl Fn(Vec<u8>) -> Option<Vec<u8>>,
        tell: &Callback<Bringing>,
    ) -> Result<Vec<PackImage>> {
        let outside = self.outside().map_err(|p| p.about(""))?;
        let all = count(wanted.len());
        tell(Bringing { done: 0, all });
        let done = &AtomicU32::new(0);
        let (size, failed) = (AtomicUsize::new(0), AtomicU32::new(0));
        let (size, failed, read) = (&size, &failed, &read);
        let (unanswered, refused) = (&AtomicU32::new(0), &Mutex::new(None));
        let images: Vec<Option<PackImage>> = stream::iter(wanted)
            .map(|one| async move {
                let taken = async move {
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
                        .filter(|b| {
                            size.fetch_add(b.len(), Ordering::Relaxed) + b.len() <= ALL_AT_MOST
                        })
                        .and_then(|bytes| emoji_zip::one_picture(&bytes).ok())
                    else {
                        return Ok(None);
                    };
                    let (mime, size) = (picture.mime, picture.bytes.len() as u64);
                    let (width, height) = (picture.width, picture.height);
                    let url = match self.offer(picture).await {
                        Ok(url) => url,
                        // Signed out: nothing else will be taken either.
                        Err(e)
                            if matches!(e.refused_as(), Some(ErrorKind::UnknownToken { .. })) =>
                        {
                            return Err(e);
                        }
                        Err(e) => {
                            let gone = !was_answered(&e)
                                && unanswered.fetch_add(1, Ordering::Relaxed) + 1 >= FAILED_AT_MOST;
                            if gone {
                                return Err(e);
                            }
                            tracing::warn!("a picture was not taken by the homeserver: {e}");
                            *refused.lock().unwrap() = Some(e);
                            return Ok(None);
                        }
                    };
                    unanswered.store(0, Ordering::Relaxed);
                    Ok::<_, Error>(Some(PackImage {
                        body: one.body.unwrap_or_else(|| one.name.clone()),
                        name: one.name,
                        url,
                        mime: Some(mime.to_owned()),
                        width: Some(width),
                        height: Some(height),
                        size: Some(size),
                    }))
                }
                .await;
                let done = done.fetch_add(1, Ordering::Relaxed) + 1;
                tell(Bringing { done, all });
                taken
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
            // Those that came were all refused at home.
            if let Some(refused) = refused.lock().unwrap().take() {
                return Err(refused);
            }
            return Err(Error::Outside(t(
                "none of these pictures could be had or used",
            )));
        }
        Ok(images)
    }

    /// Fetches what is `wanted`, for the pack of it that [`App::write_brought`] makes. `read`
    /// makes the picture of what came (Signal's come locked); `tell` hears how far it is.
    /// Nothing is written yet, but the pictures at the homeserver: it can be left at any
    /// moment (`crate::Stopper`). An error where no picture came
    /// ([`App::pictures_from_outside`]).
    pub(super) async fn bring<'a>(
        &self,
        target: Target<'a>,
        wanted: Vec<Wanted>,
        picture_at_most: usize,
        read: impl Fn(Vec<u8>) -> Option<Vec<u8>>,
        tell: &Callback<Bringing>,
    ) -> Result<Ready<'a>> {
        self.parental.check()?;
        let title = shown_line(target.title, NAME_CHARS).unwrap_or_default();
        if target.room.is_some()
            && (title.is_empty() || target.title.trim().chars().count() > NAME_CHARS)
        {
            return Err(Error::BadPackDetails);
        }
        let mut used = self.names_taken(target.room).await?;
        let all = wanted.len();
        // Said before anything is fetched; looked at once more as they are put in.
        if target.room.is_none() && self.packs().own().await.len() + all > own::PICTURES_AT_MOST {
            return Err(Error::OwnPackFull);
        }
        let images: Vec<PackImage> = self
            .pictures_from_outside(wanted, picture_at_most, read, tell)
            .await?
            .into_iter()
            .map(|mut image| {
                let name = pack_name(&image.name).unwrap_or_else(|_| "picture".to_owned());
                image.name = emoji_zip::unique_name(name, &mut used);
                image
            })
            .collect();
        Ok(Ready {
            left_out: count(all - images.len()),
            target,
            title,
            images,
        })
    }

    /// Makes the pack of what was fetched, or adds it to the user's own.
    pub(super) async fn write_brought(&self, ready: Ready<'_>) -> Result<Brought> {
        let Ready {
            target,
            title,
            images,
            left_out,
        } = ready;
        let added = count(images.len());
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
            self.add_to_own_pack(images, target.credit.as_deref(), target.usage, true)
                .await?;
        }
        if let Ok(outside) = self.outside() {
            outside.forget();
        }
        Ok(Brought { added, left_out })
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
