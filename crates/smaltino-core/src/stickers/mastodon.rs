//! The emoji of a Mastodon server, or of another that tells them the same way (Akkoma,
//! Pleroma, `GoToSocial`): asked of it by its name, to take some along into a pack
//! (Mastodon's public API, `GET /api/v1/custom_emojis`). The server may keep the pictures at
//! another one, which then is asked for them.

use std::{
    collections::{BTreeMap, HashSet},
    time::Duration,
};

use serde::{Deserialize, Serialize, de};
use serde_json::value::RawValue;
use url::Url;

use super::{
    NAME_CHARS, PackUse,
    brought::{Bringing, Brought, PICTURE_WITHIN, Target, Wanted},
    emoji_zip, pack_name, shown_line,
};
use crate::{
    App, Callback, Error, Result, Stopper,
    outside::{Outside, Problem, reachable},
    words::t_with,
};

/// How large the list of a server's emoji may be, how long it may take, and how many of them
/// are shown: a large server has some thousands.
const LIST_AT_MOST: usize = 8 * 1024 * 1024;
const LIST_WITHIN: Duration = Duration::from_secs(30);
const SHOWN_AT_MOST: usize = 5000;

/// How large one picture may be: as one of a ZIP.
const PICTURE_AT_MOST: usize = 1024 * 1024;

/// How many can be taken along at once.
const TAKEN_AT_MOST: usize = 1000;

/// How long the name of a group is shown, in characters.
const GROUP_CHARS: usize = NAME_CHARS;

/// An emoji of a server's, by the name it has there.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerEmoji {
    pub name: String,
    /// Where its picture is, for `App::server_emoji_picture`.
    pub url: String,
}

/// Emoji that a server has put together.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ServerEmojiGroup {
    /// The server's own name for them; none for those it put nowhere, which come last.
    pub name: Option<String>,
    pub emoji: Vec<ServerEmoji>,
}

/// What a server answered: which emoji it offers.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ServerEmojiList {
    /// The server that was asked.
    pub server: String,
    pub groups: Vec<ServerEmojiGroup>,
    /// Whether it has more than are here.
    pub cut: bool,
}

/// The server that is meant by what was typed: its name, or an address there.
fn server_address(typed: &str, would_ask: impl Fn(&Url) -> bool) -> Option<Url> {
    let typed = typed.trim();
    let whole = if typed.contains("://") {
        typed.to_owned()
    } else {
        // (`@me@example.social` is someone there.)
        format!("https://{}", typed.rsplit('@').next()?)
    };
    let mut url = Url::parse(&whole).ok()?;
    url.set_path("");
    url.set_query(None);
    url.set_fragment(None);
    would_ask(&url).then_some(url)
}

/// How a server is named to the user, and in the credit of a pack.
fn name_of(server: &Url) -> String {
    let host = server.host_str().unwrap_or_default();
    server
        .port()
        .map_or_else(|| host.to_owned(), |port| format!("{host}:{port}"))
}

/// Hands over the entries of a list one by one, so that a list of anything whatever takes no
/// more memory than it has letters.
struct Each<F>(F);

impl<'de, F: FnMut(&'de RawValue)> de::Visitor<'de> for Each<F> {
    type Value = ();

    fn expecting(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("a list")
    }

    fn visit_seq<A: de::SeqAccess<'de>>(
        mut self,
        mut list: A,
    ) -> std::result::Result<(), A::Error> {
        while let Some(entry) = list.next_element()? {
            self.0(entry);
        }
        Ok(())
    }
}

/// The emoji in a server's answer, by its groups, and whether some are left out for their
/// number. Those it does not offer in its own picker, or whose picture would not be asked
/// for, are not there; one that is said twice is there once (the apps tell them apart by name
/// and address).
fn read_list(
    answer: &[u8],
    would_ask: impl Fn(&Url) -> bool,
) -> Option<(Vec<ServerEmojiGroup>, bool)> {
    #[derive(Deserialize)]
    struct Said {
        shortcode: String,
        url: String,
        #[serde(default)]
        visible_in_picker: Option<bool>,
        #[serde(default)]
        category: Option<String>,
    }
    let mut groups: BTreeMap<(bool, String, Option<String>), Vec<ServerEmoji>> = BTreeMap::new();
    let mut known: HashSet<(String, Url)> = HashSet::new();
    let mut cut = false;
    let take = Each(|entry: &RawValue| {
        let Ok(said) = serde_json::from_str::<Said>(entry.get()) else {
            return;
        };
        if said.visible_in_picker == Some(false) {
            return;
        }
        let (Ok(name), Some(url)) = (
            pack_name(&said.shortcode),
            Url::parse(&said.url).ok().filter(&would_ask),
        ) else {
            return;
        };
        if known.contains(&(name.clone(), url.clone())) {
            return;
        }
        if known.len() == SHOWN_AT_MOST {
            cut = true;
            return;
        }
        known.insert((name.clone(), url.clone()));
        let group = said
            .category
            .and_then(|group| shown_line(&group, GROUP_CHARS));
        let place = (
            group.is_none(),
            group.as_deref().unwrap_or_default().to_lowercase(),
            group,
        );
        groups.entry(place).or_default().push(ServerEmoji {
            name,
            url: url.into(),
        });
    });
    de::Deserializer::deserialize_seq(&mut serde_json::Deserializer::from_slice(answer), take)
        .ok()?;
    let groups = groups
        .into_iter()
        .map(|((_, _, name), mut emoji)| {
            emoji.sort_by_cached_key(|one| one.name.to_ascii_lowercase());
            ServerEmojiGroup { name, emoji }
        })
        .collect();
    Some((groups, cut))
}

/// Asks a server which emoji it has.
async fn ask(outside: &Outside, typed: &str) -> Result<ServerEmojiList> {
    let would_ask = |url: &Url| outside.would_ask(url);
    let address =
        server_address(typed, would_ask).ok_or_else(|| Problem::NotReachable.about(""))?;
    let server = name_of(&address);
    let list = address
        .join("/api/v1/custom_emojis")
        .map_err(|_| Problem::NotReachable.about(""))?;
    let not_told = || {
        Error::Outside(t_with(
            "{server} does not tell which emoji it has",
            &[("server", &server)],
        ))
    };
    let answer = match outside.fetch(&list, LIST_AT_MOST, LIST_WITHIN).await {
        Ok(answer) => answer,
        Err(Problem::Refused(401 | 403 | 404 | 410)) => return Err(not_told()),
        Err(problem) => return Err(problem.about(&server)),
    };
    let (groups, cut) = read_list(&answer, would_ask).ok_or_else(not_told)?;
    Ok(ServerEmojiList {
        server,
        groups,
        cut,
    })
}

impl App {
    /// The name of the server that would be asked for its emoji, by what was typed so far:
    /// to say it before it is asked. None where that is no server's. Asks nothing.
    #[allow(clippy::unused_self)] // a method for the apps, as the others are
    pub fn emoji_server(&self, typed: &str) -> Option<String> {
        let open = crate::transport::plain_http_allowed();
        server_address(typed, |url| reachable(url, open)).map(|server| name_of(&server))
    }

    /// The emoji of a Mastodon server, by its name. The server sees this device's network
    /// address, and nothing else of the user: they are told so first.
    pub async fn server_emoji(&self, server: &str) -> Result<ServerEmojiList> {
        self.parental.check()?;
        let outside = self.outside().map_err(|p| p.about(server))?;
        outside.forget();
        ask(outside, server).await
    }

    /// The picture of one of them, to show it.
    pub async fn server_emoji_picture(&self, url: &str) -> Result<Vec<u8>> {
        self.parental.check()?;
        let url = Url::parse(url).map_err(|_| Problem::NotReachable.about(""))?;
        let server = name_of(&url);
        let bytes = self
            .outside()
            .map_err(|p| p.about(&server))?
            .fetch_kept(&url, PICTURE_AT_MOST, PICTURE_WITHIN)
            .await
            .map_err(|p| p.about(&server))?;
        Ok(emoji_zip::one_picture(&bytes)?.bytes)
    }

    /// Takes emoji of a server along: into a new pack of a room, called `title`, for those
    /// who may change its packs, or into the user's own (`room_id` none). The server is
    /// named as the one they are owed to. `on_progress` hears how far it is. Nothing is
    /// written before all pictures are there, and until then `stopper` ends it; from then on
    /// the pack is written to its end, and `stopper` says that it comes too late.
    pub async fn bring_server_emoji(
        &self,
        room_id: Option<&str>,
        title: &str,
        server: &str,
        emoji: Vec<ServerEmoji>,
        on_progress: Callback<Bringing>,
        stopper: &Stopper,
    ) -> Result<Brought> {
        if emoji.is_empty() || emoji.len() > TAKEN_AT_MOST {
            return Err(Error::Outside(t_with(
                "choose between 1 and {most} emoji",
                &[("most", &TAKEN_AT_MOST)],
            )));
        }
        let wanted = emoji
            .into_iter()
            .map(|one| {
                Ok(Wanted {
                    url: Url::parse(&one.url).map_err(|_| Problem::NotReachable.about(""))?,
                    name: one.name,
                    body: None,
                })
            })
            .collect::<Result<_>>()?;
        let target = Target {
            room: room_id,
            title,
            credit: self.emoji_server(server),
            usage: PackUse::Emoji,
        };
        let bringing = self.bring(target, wanted, PICTURE_AT_MOST, Some, &on_progress);
        self.write_brought(stopper.unless_stopped(bringing).await?)
            .await
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use serde_json::{Value, json};
    use wiremock::{Mock, MockServer, ResponseTemplate, matchers::path};

    use super::*;
    use crate::outside::reachable;

    fn safe(url: &Url) -> bool {
        reachable(url, false)
    }

    #[test]
    fn a_server_is_meant_by_its_name_or_an_address_there() {
        for typed in [
            "example.social",
            " Example.Social ",
            "https://example.social",
            "https://example.social/@ada/123?x=1#y",
            "@ada@example.social",
        ] {
            let server = server_address(typed, safe).unwrap();
            assert_eq!(server.as_str(), "https://example.social/", "{typed}");
            assert_eq!(name_of(&server), "example.social");
        }
        let elsewhere = server_address("example.social:8443", safe).unwrap();
        assert_eq!(name_of(&elsewhere), "example.social:8443");
        for typed in [
            "",
            "example",
            "example social",
            "http://example.social",
            "192.168.1.1",
            "router.local",
            "@ada@",
            "javascript:alert(1)",
        ] {
            assert_eq!(server_address(typed, safe), None, "{typed}");
        }
    }

    fn one(name: &str, group: Option<&str>) -> Value {
        json!({"shortcode": name, "url": format!("https://files.example.social/{name}.png"),
               "static_url": "https://files.example.social/still.png", "visible_in_picker": true, "category": group})
    }

    #[test]
    fn emoji_are_there_by_group_as_the_server_has_them() {
        let mut hidden = one("hidden", None);
        hidden["visible_in_picker"] = json!(false);
        let mut home = one("home", None);
        home["url"] = json!("https://192.168.1.1/a.png");
        let mut plain = one("plain", None);
        plain["url"] = json!("http://files.example.social/a.png");
        let answer = json!([
            one("zebra", Some("Animals")),
            one("Blob cat", None),
            one("ape", Some("Animals")),
            one("kiln", Some("a\nbove\u{202e}")),
            hidden, home, plain,
            {"shortcode": "nowhere"}, 7, null, [one("nested", None)],
            // Said again, in the same group and in another: there once.
            one("ape", Some("Animals")), one("ape", None),
        ]);
        let (groups, cut) = read_list(answer.to_string().as_bytes(), safe).unwrap();
        let shown: Vec<_> = groups
            .iter()
            .map(|group| {
                let names: Vec<_> = group.emoji.iter().map(|e| e.name.as_str()).collect();
                (group.name.as_deref(), names)
            })
            .collect();
        assert_eq!(
            shown,
            [
                (Some("a bove"), vec!["kiln"]),
                (Some("Animals"), vec!["ape", "zebra"]),
                (None, vec!["Blob_cat"]),
            ]
        );
        assert!(!cut);
        assert_eq!(
            groups[1].emoji[0].url,
            "https://files.example.social/ape.png"
        );
        for no_list in ["", "{}", "[", "<html>", "[{},"] {
            assert!(read_list(no_list.as_bytes(), safe).is_none(), "{no_list}");
        }
    }

    #[test]
    fn no_more_emoji_are_shown_than_can_be() {
        let all: Vec<_> = (0..=SHOWN_AT_MOST)
            .map(|n| one(&format!("e{n}"), None))
            .collect();
        let read = |some: &[Value]| read_list(json!(some).to_string().as_bytes(), safe).unwrap();
        let (groups, cut) = read(&all);
        assert_eq!((groups[0].emoji.len(), cut), (SHOWN_AT_MOST, true));
        assert!(!read(&all[1..]).1);
        // As much of nothing as an answer may hold is passed over in a time that grows with it
        // (some seconds unoptimised, more on a busy machine), not with its square.
        let nothing = format!("[{}0]", "0,".repeat(LIST_AT_MOST / 2 - 2));
        let started = Instant::now();
        assert_eq!(read_list(nothing.as_bytes(), safe), Some((vec![], false)));
        assert!(started.elapsed() < Duration::from_secs(90));
    }

    #[tokio::test]
    async fn a_server_is_asked_once_and_what_it_says_is_put_in_words() {
        let server = MockServer::builder().start().await;
        let outside = Outside::new(true).unwrap();
        let name = server.address().to_string();
        let answers = async |answer: ResponseTemplate| {
            server.reset().await;
            Mock::given(path("/api/v1/custom_emojis"))
                .respond_with(answer)
                .mount(&server)
                .await;
            ask(&outside, &server.uri()).await
        };
        let list = ResponseTemplate::new(200).set_body_json(json!([one("ape", None)]));
        let told = answers(list).await.unwrap();
        assert_eq!(told.server, name);
        assert_eq!(told.groups[0].emoji.len(), 1);
        assert_eq!(server.received_requests().await.unwrap().len(), 1);
        let said = async |answer| answers(answer).await.unwrap_err().to_string();
        let not_told = format!("{name} does not tell which emoji it has");
        assert_eq!(said(ResponseTemplate::new(404)).await, not_told);
        let page = ResponseTemplate::new(200).set_body_string("<html>");
        assert_eq!(said(page).await, not_told);
        assert_eq!(
            said(ResponseTemplate::new(503)).await,
            format!("{name} answered 503")
        );
        let vast = ResponseTemplate::new(200).set_body_bytes(vec![b' '; LIST_AT_MOST + 1]);
        assert_eq!(said(vast).await, format!("what {name} sent is too large"));
    }
}
