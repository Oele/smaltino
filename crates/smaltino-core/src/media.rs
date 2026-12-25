//! Pictures and files: fetching what others sent, and the user's own name and picture.
//!
//! The SDK downloads, decrypts and caches. Interfaces get plain bytes and turn them into
//! whatever their platform draws.

use matrix_sdk::{
    media::{MediaFormat, MediaRequestParameters, MediaThumbnailSettings},
    ruma::{
        OwnedMxcUri, UInt, api::client::media::get_content_thumbnail::v3::Method,
        events::room::MediaSource,
    },
};

use crate::{App, Error, Person, Result};

impl App {
    /// The bytes of an attachment. `source` is the `source` or `thumbnail` of a media
    /// event in the timeline; for an encrypted room the result is already decrypted.
    /// Asked while the app is paused, or cut off by a pause, it is fetched after the resume
    /// (`pause.rs`): a picture that was loading when the app left the screen is there when
    /// it comes back.
    pub async fn media(&self, source: &str) -> Result<Vec<u8>> {
        self.media_with_refresh(source, false).await
    }

    /// Refresh the cache for this source when the user retries a failed or stalled preview.
    pub async fn media_with_refresh(&self, source: &str, refresh: bool) -> Result<Vec<u8>> {
        let source: MediaSource =
            serde_json::from_str(source).map_err(|_| Error::BadMediaSource)?;
        self.media_file(source, refresh).await
    }

    pub(crate) async fn media_file(&self, source: MediaSource, refresh: bool) -> Result<Vec<u8>> {
        let request = MediaRequestParameters {
            source,
            format: MediaFormat::File,
        };
        self.fetched(&request, refresh).await
    }

    /// What `request` asks for, from the cache or the server: over a pause, if one comes.
    async fn fetched(&self, request: &MediaRequestParameters, refresh: bool) -> Result<Vec<u8>> {
        self.pausing
            .through(|| async {
                let media = self.client.media();
                Ok(if refresh {
                    media.refresh_media_content(request).await?
                } else {
                    media.get_media_content(request, true).await?
                })
            })
            .await
    }

    /// A small square version of an unencrypted picture, such as an avatar: at most `size`
    /// pixels wide and high, scaled by the homeserver. Also the picture of a link's preview
    /// that was sent along encrypted (`LinkPreview::image`, then a handle as for `media`):
    /// no server can make that smaller, so it comes whole, decrypted.
    pub async fn avatar(&self, mxc_uri: &str, size: u32) -> Result<Vec<u8>> {
        if mxc_uri.starts_with('{') {
            return self.media(mxc_uri).await;
        }
        let size = UInt::from(size);
        let request = MediaRequestParameters {
            source: MediaSource::Plain(OwnedMxcUri::from(mxc_uri)),
            format: MediaFormat::Thumbnail(MediaThumbnailSettings::with_method(
                Method::Crop,
                size,
                size,
            )),
        };
        self.fetched(&request, false).await
    }

    /// The user's own name and picture, as the server has them.
    pub async fn profile(&self) -> Result<Person> {
        // Asked for one by one, a field that is not set comes back as "not found" from
        // some servers; the whole profile does not.
        Ok(self.find_person(self.user_id()).await?.unwrap_or(Person {
            user_id: self.user_id().to_owned(),
            display_name: None,
            avatar_url: None,
        }))
    }

    /// Changes the name others see. An empty name removes it.
    pub async fn set_display_name(&self, name: &str) -> Result<()> {
        let name = name.trim();
        let name = (!name.is_empty()).then_some(name);
        Ok(self.client.account().set_display_name(name).await?)
    }

    /// Uploads a picture and makes it the user's avatar. Returns its `mxc://` URI.
    pub async fn set_avatar(&self, mime: &str, bytes: Vec<u8>) -> Result<String> {
        let mime = mime.parse().map_err(|_| Error::BadMime(mime.to_owned()))?;
        let url = self.client.account().upload_avatar(&mime, bytes).await?;
        Ok(url.to_string())
    }
}
