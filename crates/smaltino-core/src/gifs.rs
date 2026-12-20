//! Moving pictures to send, found at Giphy: what is wanted is searched for there, and the
//! one chosen is fetched and sent as a picture like any other, so that nobody who reads it
//! has to ask Giphy for anything.
//!
//! Giphy learns what the user searches for, and which pictures their device then fetches;
//! nothing about their account or their rooms. It works with a key that whoever built the
//! app got from Giphy; without one there is no search.

use matrix_sdk::reqwest::Url;
use serde::Serialize;
use serde_json::Value;

use crate::{App, Error, Result};

const SEARCH: &str = "https://api.giphy.com/v1/gifs/search";
const TRENDING: &str = "https://api.giphy.com/v1/gifs/trending";

/// How many are asked for at once.
const AT_ONCE: &str = "24";

/// The largest picture that is fetched to be sent, in bytes.
const AT_MOST: usize = 8 * 1024 * 1024;

/// A moving picture that was found.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Gif {
    pub id: String,
    /// What it shows, in a few words; may be empty.
    pub title: String,
    /// A small version to choose by: where to fetch it (see `App::gif_bytes`), and its
    /// size in pixels.
    pub preview_url: String,
    pub preview_width: u32,
    pub preview_height: u32,
    /// The version to send.
    pub url: String,
    pub width: u32,
    pub height: u32,
}

/// A number that Giphy writes as text.
fn number(of: &Value, key: &str) -> Option<u32> {
    let value = of.get(key)?;
    value
        .as_str()
        .and_then(|text| text.parse().ok())
        .or_else(|| value.as_u64().and_then(|n| u32::try_from(n).ok()))
}

/// One version of a picture: where it is and how large.
fn version(images: &Value, name: &str) -> Option<(String, u32, u32)> {
    let version = images.get(name)?;
    let url = version.get("url")?.as_str()?;
    at_giphy(url).then_some(())?;
    Some((
        url.to_owned(),
        number(version, "width")?,
        number(version, "height")?,
    ))
}

/// Whether an address is one of Giphy's, over a safe connection: nothing else is fetched
/// on its say-so.
fn at_giphy(url: &str) -> bool {
    Url::parse(url).is_ok_and(|url| {
        url.scheme() == "https"
            && url
                .host_str()
                .is_some_and(|host| host == "giphy.com" || host.ends_with(".giphy.com"))
    })
}

/// The pictures in an answer of Giphy's. What lacks a version to show or to send is left
/// out.
fn read(answer: &Value) -> Vec<Gif> {
    answer
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|found| {
            let images = found.get("images")?;
            // Small and light to choose by; for sending, one that Giphy keeps under two
            // megabytes, or else the one of a fixed height.
            let (preview_url, preview_width, preview_height) =
                version(images, "fixed_height_small")
                    .or_else(|| version(images, "fixed_height"))?;
            let (url, width, height) =
                version(images, "downsized").or_else(|| version(images, "fixed_height"))?;
            Some(Gif {
                id: found.get("id")?.as_str()?.to_owned(),
                title: found
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .trim()
                    .to_owned(),
                preview_url,
                preview_width,
                preview_height,
                url,
                width,
                height,
            })
        })
        .collect()
}

impl App {
    /// Moving pictures at Giphy for what is sought, or the ones much used there right now
    /// when nothing is. Only what Giphy rates as fit for everyone. `key` is the key of
    /// whoever built the app.
    pub async fn gif_search(&self, key: &str, sought: &str) -> Result<Vec<Gif>> {
        let sought = sought.trim();
        let mut query = vec![("api_key", key), ("limit", AT_ONCE), ("rating", "g")];
        let address = if sought.is_empty() {
            TRENDING
        } else {
            query.push(("q", sought));
            SEARCH
        };
        let url =
            Url::parse_with_params(address, &query).map_err(|e| Error::Gifs(e.to_string()))?;
        let answer = self
            .client
            .http_client()
            .raw()
            .get(url)
            .send()
            .await
            .map_err(|e| Error::Gifs(e.without_url().to_string()))?;
        if !answer.status().is_success() {
            return Err(Error::Gifs(match answer.status().as_u16() {
                401 | 403 => crate::words::t("Giphy does not take this app's key"),
                429 => crate::words::t("too many searches for now; Giphy takes more in a while"),
                status => crate::words::t_with("Giphy answered {status}", &[("status", &status)]),
            }));
        }
        let answer = answer
            .bytes()
            .await
            .map_err(|e| Error::Gifs(e.without_url().to_string()))?;
        let answer: Value = serde_json::from_slice(&answer)
            .map_err(|_| Error::Gifs(crate::words::t("Giphy's answer could not be read")))?;
        Ok(read(&answer))
    }

    /// The bytes of a picture at Giphy: a small one to show, or the one to send. Nothing
    /// is fetched from anywhere else.
    pub async fn gif_bytes(&self, url: &str) -> Result<Vec<u8>> {
        if !at_giphy(url) {
            return Err(Error::Gifs(crate::words::t(
                "that is not a picture at Giphy",
            )));
        }
        let answer = self
            .client
            .http_client()
            .raw()
            .get(url)
            .send()
            .await
            .and_then(matrix_sdk::reqwest::Response::error_for_status)
            .map_err(|e| Error::Gifs(e.without_url().to_string()))?;
        let bytes = answer
            .bytes()
            .await
            .map_err(|e| Error::Gifs(e.without_url().to_string()))?;
        if bytes.len() > AT_MOST {
            return Err(Error::Gifs(crate::words::t(
                "that picture is too large to send",
            )));
        }
        Ok(bytes.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{at_giphy, read};

    #[test]
    fn an_answer_gives_its_pictures() {
        let found = read(&json!({
            "data": [
                {
                    "id": "abc", "title": " Cat Waving GIF ",
                    "images": {
                        "fixed_height_small": { "url": "https://media1.giphy.com/s.gif", "width": "150", "height": "100" },
                        "fixed_height": { "url": "https://media1.giphy.com/h.gif", "width": "300", "height": "200" },
                        "downsized": { "url": "https://media1.giphy.com/d.gif", "width": "480", "height": "320", "size": "900000" },
                    },
                },
                // One whose pictures are somewhere else is not taken on anyone's word.
                {
                    "id": "elsewhere", "title": "",
                    "images": {
                        "fixed_height_small": { "url": "https://example.org/s.gif", "width": "150", "height": "100" },
                        "downsized": { "url": "https://example.org/d.gif", "width": "480", "height": "320" },
                    },
                },
                { "id": "bare", "images": {} },
            ],
        }));
        assert_eq!(found.len(), 1);
        let cat = &found[0];
        assert_eq!(
            (cat.id.as_str(), cat.title.as_str()),
            ("abc", "Cat Waving GIF")
        );
        assert_eq!(cat.preview_url, "https://media1.giphy.com/s.gif");
        assert_eq!((cat.preview_width, cat.preview_height), (150, 100));
        assert_eq!(cat.url, "https://media1.giphy.com/d.gif");
        assert_eq!((cat.width, cat.height), (480, 320));
    }

    #[test]
    fn only_giphy_over_a_safe_connection_is_giphy() {
        assert!(at_giphy("https://media2.giphy.com/media/x/giphy.gif?cid=1"));
        assert!(at_giphy("https://giphy.com/x.gif"));
        assert!(!at_giphy("http://media2.giphy.com/x.gif"));
        assert!(!at_giphy("https://giphy.com.example.org/x.gif"));
        assert!(!at_giphy("https://notgiphy.com/x.gif"));
        assert!(!at_giphy("mxc://giphy.com/x"));
    }
}
