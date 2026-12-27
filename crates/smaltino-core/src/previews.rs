//! Previews of links: what a page says of itself, shown under the message that names it.
//!
//! The homeserver fetches the page, not this device, so the site learns nothing about the
//! user. The homeserver, however, learns the link. In a room it can read anyway that tells
//! it nothing new; in an encrypted room it would, so there the server is asked only when
//! the user has said so.
//!
//! A homeserver may make no previews at all, and since Matrix 1.20 it can say so among its
//! capabilities (`m.preview_url`, MSC4452). One that does is asked about no link; the apps
//! then offer none either ([`App::previews_available`]). A preview another app sent along
//! with its message (`bundled.rs`) is shown all the same: no server is asked for that.

use std::{collections::HashMap, time::Duration};

use matrix_sdk::{
    config::RequestConfig,
    ruma::{
        api::{
            client::{authenticated_media::get_media_preview, discovery::get_capabilities},
            error::ErrorKind,
        },
        html::{Html, NodeRef},
        time::Instant,
    },
    timeout::timeout,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{App, Result};

/// How long the homeserver's answer that a link has no preview is kept: it may have one
/// later (a site that turned its fetcher away lets it in, its fetcher is changed). A
/// preview it gave is kept for as long as the app runs.
const NONE_KEPT: Duration = Duration::from_mins(10);

/// How long the homeserver's capabilities are waited for, for whether it makes previews
/// ([`App::previews_available`]). In the browser the SDK sets no time limit on a request, and
/// one that never got an answer would have held back every preview of the session; natively
/// a request runs out only after half a minute, and is then tried again.
const CAPABILITIES_WAIT: Duration = Duration::from_secs(10);

/// What is known of links (`App::previews`): the homeserver's answer for each, and when it
/// was had.
#[derive(Debug, Default)]
pub(crate) struct Known(HashMap<String, (Option<LinkPreview>, Instant)>);

impl Known {
    /// The answer for `url` that still holds `now`: `None` where the server is to be asked.
    fn get(&self, url: &str, now: Instant) -> Option<&Option<LinkPreview>> {
        let (preview, had) = self.0.get(url)?;
        (preview.is_some() || now.saturating_duration_since(*had) < NONE_KEPT).then_some(preview)
    }

    fn put(&mut self, url: String, preview: Option<LinkPreview>, now: Instant) {
        self.0.insert(url, (preview, now));
    }

    /// The preview the homeserver gave of `url`, where it was asked and gave one: for a message
    /// that is sent on (`bundled.rs`), for which it is asked nothing.
    pub(crate) fn given(&self, url: &str) -> Option<LinkPreview> {
        self.0.get(url)?.0.clone()
    }

    fn forget(&mut self, url: &str) {
        self.0.remove(url);
    }
}

/// What a page says of itself.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkPreview {
    /// The link the preview is of, as it stands in the message; one written from `www.`
    /// on has `https://` before it.
    pub url: String,
    pub title: Option<String>,
    pub description: Option<String>,
    /// The name of the site, where the page gives one. The page chooses it: a page can
    /// call itself anything, so it is shown beside `host`, never in its place.
    pub site: Option<String>,
    /// Where the link really leads: its host, in lowercase and in ASCII (a name in other
    /// scripts as punycode, so that one that only looks like another's shows as different),
    /// without a port or a user.
    pub host: String,
    /// The page's picture as the homeserver keeps it, an `mxc://` URI: for
    /// [`App::avatar`], which gives a small version of it. In a preview its sender sent
    /// along in an encrypted room (`bundled.rs`) the picture is encrypted too: then this is
    /// a handle such as an attachment's `source`, which [`App::avatar`] takes as well.
    pub image: Option<String>,
}

/// A link in a message that hides a part of itself (a spoiler): what the message shows of it
/// must not be told where the reader has not opened that part. An app names it nowhere until
/// then, not in the message's menu either, and asks for no preview of it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MessageLink {
    /// Where it leads, as a preview names it ([`LinkPreview::url`]).
    pub url: String,
    /// The hidden part it is in, by its number: the first that the message hides is 0. (What
    /// is hidden in something hidden is one with it.) `None` for a link in sight.
    pub hidden: Option<u32>,
}

/// How much of a description is passed on; pages write essays there.
const DESCRIPTION: usize = 300;

/// The first link in `text` that a preview could be of: an `http` or `https` address, or
/// one written from `www.` on, which is taken to be `https` (as the clients show it),
/// without what merely stands around it (a bracket, the full stop of the sentence). Links
/// to Matrix itself, which is what naming a person makes, are passed over.
pub fn first_link(text: &str) -> Option<String> {
    links_in(text).next().map(|(_, link)| link)
}

/// Each link in `text` that a preview could be of, in order, as [`first_link`] finds the
/// first: as it is written there, and as a preview names it (with `https://` before one
/// written from `www.` on).
pub(crate) fn links_in(text: &str) -> impl Iterator<Item = (&str, String)> {
    text.split_whitespace().filter_map(link_in)
}

/// The link in one word of a message, if it holds one: see [`links_in`].
fn link_in(word: &str) -> Option<(&str, String)> {
    let start = word
        .find("https://")
        .or_else(|| word.find("http://"))
        .or_else(|| www_at(word))?;
    // (No address has a `<` in it: there the mark that ends an underlining begins.)
    let mut link = word[start..].split('<').next().unwrap_or_default();
    // A Markdown link, `[words](address)`, ends at its bracket; so does `<address>`.
    if start > 0 {
        let closing = match word.as_bytes()[start - 1] {
            b'(' => Some(')'),
            b'<' => Some('>'),
            b'[' => Some(']'),
            _ => None,
        };
        if let Some(end) = closing.and_then(|closing| link.find(closing)) {
            link = &link[..end];
        }
    }
    let written = link.trim_end_matches(['.', ',', ';', ':', '!', '?', '"', '\'', ')', ']', '>']);
    let link = if written.starts_with("www.") {
        format!("https://{written}")
    } else {
        written.to_owned()
    };
    let host = link.split_once("://").map_or("", |(_, rest)| {
        rest.split(['/', '?', '#']).next().unwrap_or("")
    });
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    if host.is_empty() || !host.contains('.') || host.eq_ignore_ascii_case("matrix.to") {
        return None;
    }
    Some((written, link))
}

/// Where an address written from `www.` on begins in `word`: at its start, or after an
/// opening bracket or quote; not inside another word or address. It needs a dot after the
/// `www.` with something on both sides of it.
fn www_at(word: &str) -> Option<usize> {
    let start = word.find("www.")?;
    let before = word[..start].chars().next_back();
    if before.is_some_and(|before| !matches!(before, '(' | '<' | '[' | '"' | '\'')) {
        return None;
    }
    let host = word[start + 4..]
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("");
    let (name, rest) = host.split_once('.')?;
    let rest = rest.trim_end_matches(['.', ',', ';', ':', '!', '?', '"', '\'', ')', ']', '>']);
    (!name.is_empty() && !rest.is_empty()).then_some(start)
}

pub(crate) fn said(preview: &Value, key: &str) -> Option<String> {
    let words = preview
        .get(key)?
        .as_str()?
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    (!words.is_empty()).then_some(words)
}

/// The host of `url` as [`LinkPreview::host`] has it.
pub(crate) fn host_of(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_ascii_lowercase))
        .unwrap_or_default()
}

/// The first link that a formatted message shows: the address of a link in it (`<a
/// href>`, over `http` or `https`), or an address written out in its words and not inside
/// a link, as the apps make a link of it. What a link's words say is not where it leads,
/// and the preview is of where it leads. Links to Matrix itself are passed over, as in
/// [`first_link`]; and so are those its writer hid (a spoiler), which are not in sight.
pub fn first_shown_link(html: &str) -> Option<String> {
    links_of(html)
        .into_iter()
        .find(|link| link.hidden.is_none())
        .map(|link| link.url)
}

/// Every link a formatted message holds, in order, as [`first_shown_link`] finds the first,
/// also those that are shown only once the reader opens what hides them.
pub(crate) fn shown_links(html: &str) -> Vec<String> {
    links_of(html).into_iter().map(|link| link.url).collect()
}

/// What an element's attribute says.
fn attribute(node: &NodeRef, name: &str) -> Option<String> {
    node.as_element()?
        .attrs
        .borrow()
        .iter()
        .find(|attribute| attribute.name.local.as_ref() == name)
        .map(|attribute| attribute.value.to_string())
}

fn is_named(node: &NodeRef, name: &str) -> bool {
    node.as_element()
        .is_some_and(|element| element.name.local.as_ref() == name)
}

/// Whether what is in this element is hidden until the reader asks for it (a spoiler).
fn hides(node: &NodeRef) -> bool {
    is_named(node, "span") && attribute(node, "data-mx-spoiler").is_some()
}

/// Whether an element has words or pictures, and all of them in something that is hidden.
fn all_hidden(element: &NodeRef) -> bool {
    let mut something = false;
    let mut nodes: Vec<NodeRef> = element.children().collect();
    while let Some(node) = nodes.pop() {
        if hides(&node) {
            something = true;
            continue;
        }
        let in_sight = node
            .as_text()
            .is_some_and(|text| !text.borrow().trim().is_empty());
        if in_sight || is_named(&node, "img") {
            return false;
        }
        nodes.extend(node.children());
    }
    something
}

/// Every link in a formatted message, in order, each with what hides it. The parts that are
/// hidden are counted as the apps count them: by where they begin, one inside another not by
/// itself. (Read once, from its start to its end: what `safe_html` wrote is not deep.)
pub(crate) fn links_of(html: &str) -> Vec<MessageLink> {
    let html = Html::parse(html);
    let mut found = Vec::new();
    let mut parts_hidden = 0;
    // In document order: each node, then its children, then its next sibling; with the hidden
    // part that it is in, and whether it is among the words of a link.
    let mut nodes: Vec<(NodeRef, Option<u32>, bool)> =
        html.children().map(|node| (node, None, false)).collect();
    nodes.reverse();
    while let Some((node, mut hidden, mut in_link)) = nodes.pop() {
        if hidden.is_none() && hides(&node) {
            hidden = Some(parts_hidden);
            parts_hidden += 1;
        }
        if is_named(&node, "a") {
            let href = attribute(&node, "href").unwrap_or_default();
            let lower = href.trim().to_ascii_lowercase();
            if (lower.starts_with("https://") || lower.starts_with("http://"))
                && let Some(url) = first_link(href.trim())
            {
                // One whose words are all hidden is itself: with the first of them.
                let hidden = hidden.or_else(|| all_hidden(&node).then_some(parts_hidden));
                found.push(MessageLink { url, hidden });
            }
            // A link's own words are its words, not another link.
            in_link = true;
        }
        if !in_link && let Some(text) = node.as_text() {
            found.extend(links_in(&text.borrow()).map(|(_, url)| MessageLink { url, hidden }));
        }
        let mut children: Vec<_> = node
            .children()
            .map(|child| (child, hidden, in_link))
            .collect();
        children.reverse();
        nodes.extend(children);
    }
    found
}

/// The link a message's preview is of: the first one it shows, formatted (`html`) or not; none
/// that is hidden (for one that the reader has opened, an app gives that link alone).
pub(crate) fn previewed_link(text: &str, html: Option<&str>) -> Option<String> {
    match html {
        Some(html) => first_shown_link(html),
        None => first_link(text),
    }
}

pub(crate) fn read(url: &str, preview: &Value) -> Option<LinkPreview> {
    let image = said(preview, "og:image").filter(|image| image.starts_with("mxc://"));
    read_with(url, preview, image)
}

/// As [`read`], with the picture given apart: one sent encrypted is not where a page names
/// its picture (`bundled.rs`).
pub(crate) fn read_with(url: &str, preview: &Value, image: Option<String>) -> Option<LinkPreview> {
    let description = said(preview, "og:description").map(|all| {
        if all.chars().count() > DESCRIPTION {
            all.chars().take(DESCRIPTION).collect::<String>() + "…"
        } else {
            all
        }
    });
    let found = LinkPreview {
        url: url.to_owned(),
        title: said(preview, "og:title"),
        description,
        site: said(preview, "og:site_name"),
        host: host_of(url),
        image,
    };
    // A page that says nothing of itself has no preview.
    (found.title.is_some() || found.description.is_some() || found.image.is_some()).then_some(found)
}

impl App {
    /// Whether the homeserver makes previews of links, as it says among its capabilities
    /// (`m.preview_url`, Matrix 1.20): true where it says nothing of them, as servers from
    /// before then do, and they are asked as always. Read once for the session, when first
    /// wanted; where no answer came (none at all within [`CAPABILITIES_WAIT`], or the
    /// request failed), it is asked again next time, and meanwhile taken as true. Where it
    /// is false, [`App::link_preview`] asks the server nothing, and the apps offer no
    /// preview of a link being written.
    pub async fn previews_available(&self) -> bool {
        let read = self
            .previews_made
            .get_or_try_init(|| async {
                let asked = self
                    .client
                    .send(get_capabilities::v3::Request::new())
                    .with_request_config(RequestConfig::short_retry());
                match timeout(async { asked.await }, CAPABILITIES_WAIT).await {
                    // Left out, the capability is true (ruma's default), as the spec has it.
                    Ok(Ok(answer)) => Ok(answer.capabilities.preview_url.enabled),
                    // A server that answers, but not with its capabilities, says nothing.
                    Ok(Err(e)) if e.as_client_api_error().is_some() => Ok(true),
                    Ok(Err(e)) => Err(e.to_string()),
                    Err(_) => Err(format!(
                        "no answer within {} s",
                        CAPABILITIES_WAIT.as_secs()
                    )),
                }
            })
            .await;
        match read {
            Ok(made) => *made,
            Err(e) => {
                tracing::debug!("the server's capabilities, for previews: {e}");
                true
            }
        }
    }

    /// The preview of the first link in `text`, a message of the room `room_id`; `None`
    /// when there is no link, when the page says nothing of itself, when the server makes
    /// no previews ([`App::previews_available`]), or when it may not be asked. Where the
    /// message is formatted, `html` is its formatting (as the core gave it), and the preview
    /// is of the first link shown in that ([`first_shown_link`]): the words of a message and
    /// what it shows can differ, and the card belongs with what is shown.
    ///
    /// The homeserver is asked about a link from a room it can read. About a link from an
    /// encrypted room, or from one not known for certain to be unencrypted, it is asked
    /// only with `sealed_too`: the user's word that the server may learn such links.
    /// A preview is kept for as long as the app runs; the answer that there is none, for ten
    /// minutes.
    pub async fn link_preview(
        &self,
        room_id: &str,
        text: &str,
        html: Option<&str>,
        sealed_too: bool,
    ) -> Result<Option<LinkPreview>> {
        let Some(url) = previewed_link(text, html) else {
            return Ok(None);
        };
        let room = self.room(room_id)?;
        if !sealed_too && !crate::search::server_can_read(&room).await {
            return Ok(None);
        }
        if !self.previews_available().await {
            return Ok(None);
        }
        let known = self
            .previews
            .lock()
            .expect("not poisoned")
            .get(&url, Instant::now())
            .cloned();
        if let Some(known) = known {
            return Ok(known);
        }
        let request = get_media_preview::v1::Request::new(url.clone());
        // Not tried again and again for minutes: a card waits for it (a box's, too).
        let asked = self
            .client
            .send(request)
            .with_request_config(RequestConfig::short_retry());
        let found = match asked.await {
            Ok(answer) => answer
                .data
                .and_then(|data| serde_json::from_str::<Value>(data.get()).ok())
                .and_then(|preview| read(&url, &preview)),
            // The server's "no" (it could not fetch the page, or does not make previews)
            // is an answer; a request that never got one is tried again next time. So is one
            // refused as too many at once, which says nothing of the page.
            Err(e) if matches!(e.client_api_error_kind(), Some(ErrorKind::LimitExceeded(_))) => {
                return Ok(None);
            }
            Err(e) if e.as_client_api_error().is_some() => None,
            Err(_) => return Ok(None),
        };
        self.previews
            .lock()
            .expect("not poisoned")
            .put(url, found.clone(), Instant::now());
        Ok(found)
    }

    /// As [`App::link_preview`], but the homeserver is asked anew, whatever it answered
    /// before: for the user who tries again where it gave none.
    pub async fn link_preview_again(
        &self,
        room_id: &str,
        text: &str,
        html: Option<&str>,
        sealed_too: bool,
    ) -> Result<Option<LinkPreview>> {
        if let Some(url) = previewed_link(text, html) {
            self.previews.lock().expect("not poisoned").forget(&url);
        }
        self.link_preview(room_id, text, html, sealed_too).await
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Known, LinkPreview, first_link, links_of, previewed_link, read};
    use matrix_sdk::ruma::time::Instant;
    use serde_json::json;

    /// The answer that a link has no preview is asked again after ten minutes; a preview
    /// found stays.
    #[test]
    fn no_preview_is_asked_again_after_a_while() {
        let then = Instant::now();
        let found = LinkPreview {
            url: "https://glass.example.org/".into(),
            title: Some("Glass".into()),
            description: None,
            site: None,
            host: "glass.example.org".into(),
            image: None,
        };
        let mut known = Known::default();
        known.put(
            "https://glass.example.org/".into(),
            Some(found.clone()),
            then,
        );
        known.put("https://kiln.example.net/".into(), None, then);
        assert_eq!(known.get("https://kiln.example.net/", then), Some(&None));
        let soon = then + Duration::from_mins(9);
        assert_eq!(known.get("https://kiln.example.net/", soon), Some(&None));
        let later = then + Duration::from_mins(10);
        assert_eq!(known.get("https://kiln.example.net/", later), None);
        assert_eq!(
            known.get(
                "https://glass.example.org/",
                later + Duration::from_hours(1)
            ),
            Some(&Some(found))
        );
        assert_eq!(known.get("https://other.example.com/", then), None);
        // Asked again, the answer is new: kept anew.
        known.put("https://kiln.example.net/".into(), None, later);
        assert_eq!(
            known.get("https://kiln.example.net/", later + Duration::from_mins(1)),
            Some(&None)
        );
    }

    /// A formatted message whose words name one page and whose link leads to another: the
    /// preview is of where the link leads, which is what the message shows and opens.
    #[test]
    fn the_preview_is_of_the_link_the_message_shows() {
        let text = "pay at https://bank.example.org/pay";
        let html =
            "pay at <a href=\"https://evil.example.net/pay\">https://bank.example.org/pay</a>";
        assert_eq!(
            previewed_link(text, Some(html)),
            Some("https://evil.example.net/pay".into())
        );
        // A link written out in the formatted words, not inside a link, as the apps show it.
        assert_eq!(
            previewed_link("x", Some("<p>see <em>www.example.org/glass</em>.</p>")),
            Some("https://www.example.org/glass".into())
        );
        // Matrix's own links (a mention) and other schemes are passed over.
        assert_eq!(
            previewed_link(
                "x",
                Some(
                    "<a href=\"https://matrix.to/#/@a:b.c\">Ada</a>: <a href=\"mailto:a@b.c\">mail</a> <a href=\"http://example.org/a\">here</a>"
                )
            ),
            Some("http://example.org/a".into())
        );
        // Words in a link are not a link of their own.
        assert_eq!(
            previewed_link(
                "x",
                Some("<a href=\"mailto:a@b.c\">https://bank.example.org</a>")
            ),
            None
        );
        // Without formatting, the words.
        assert_eq!(
            previewed_link(text, None),
            Some("https://bank.example.org/pay".into())
        );
    }

    /// A link that the writer hid (a spoiler) has no preview: that would tell what is hidden.
    #[test]
    fn a_hidden_link_has_no_preview() {
        for hidden in [
            "it is <span data-mx-spoiler><a href=\"https://example.org/end\">this one</a></span>",
            "it is <span data-mx-spoiler=\"the end\">https://example.org/end</span>",
            "it is <b><span data-mx-spoiler><i>the <span data-mx-color=\"#ff0000\">https://example.org/end</span></i></span></b>",
            // Nor one all of whose words are hidden: nothing of it is seen.
            "it is <a href=\"https://example.org/end\"> <span data-mx-spoiler>this one</span></a>",
        ] {
            assert_eq!(
                previewed_link("it is https://example.org/end", Some(hidden)),
                None,
                "{hidden}"
            );
        }
        // The first one in sight has.
        assert_eq!(
            previewed_link(
                "x",
                Some(
                    "<span data-mx-spoiler>https://example.org/end</span>, by https://example.org/writer"
                )
            ),
            Some("https://example.org/writer".into())
        );
        assert_eq!(
            previewed_link(
                "x",
                Some("<a href=\"https://example.org/a\">a <span data-mx-spoiler>b</span></a>")
            ),
            Some("https://example.org/a".into())
        );
    }

    /// Which hidden part each link is in, by the numbers the apps count them by.
    #[test]
    fn links_say_what_hides_them() {
        let links = |html| -> Vec<(String, Option<u32>)> {
            links_of(html)
                .into_iter()
                .map(|link| (link.url, link.hidden))
                .collect()
        };
        let at = |path: &str, hidden| (format!("https://example.org/{path}"), hidden);
        assert_eq!(
            links(
                "https://example.org/a <p><span data-mx-spoiler>nothing</span> \
                 <span data-mx-spoiler=\"why\"><a href=\"https://example.org/b\">b</a> \
                 <span data-mx-spoiler>www.example.org/c</span></span></p> \
                 <span data-mx-color=\"#ff0000\">https://example.org/d</span> \
                 <span data-mx-spoiler>https://example.org/a</span>"
            ),
            [
                at("a", None),
                at("b", Some(1)),
                ("https://www.example.org/c".to_owned(), Some(1)),
                at("d", None),
                at("a", Some(2)),
            ]
        );
        // What is hidden among a link's words counts too; a link with none in sight is hidden.
        assert_eq!(
            links(
                "<a href=\"https://example.org/a\">a <span data-mx-spoiler>b</span></a> \
                 <a href=\"https://example.org/b\"> <span data-mx-spoiler>b</span></a> \
                 <span data-mx-spoiler>https://example.org/c</span>"
            ),
            [at("a", None), at("b", Some(1)), at("c", Some(2))]
        );
    }

    /// The card says where the link leads beside what the page calls itself.
    #[test]
    fn a_preview_names_the_host_it_is_from() {
        let page = json!({ "og:title": "Your bank", "og:site_name": "bank.example.org" });
        let preview = read("https://user@Evil.Example.NET:8443/pay", &page).expect("a preview");
        assert_eq!(preview.site.as_deref(), Some("bank.example.org"));
        assert_eq!(preview.host, "evil.example.net");
        // A name in another script, as punycode: it cannot pass for its look-alike.
        let preview = read("https://bаnk.example.org/", &page).expect("a preview");
        assert_eq!(preview.host, "xn--bnk-6cd.example.org");
    }

    #[test]
    fn the_first_link_of_a_message() {
        let link = |text| first_link(text);
        assert_eq!(link("no link here"), None);
        assert_eq!(
            link("see https://example.org/glass."),
            Some("https://example.org/glass".into())
        );
        assert_eq!(
            link("(as on http://example.org/a)"),
            Some("http://example.org/a".into())
        );
        assert_eq!(
            link("[prices](https://example.org/p?x=1) and more"),
            Some("https://example.org/p?x=1".into())
        );
        assert_eq!(
            link("<https://example.org/>"),
            Some("https://example.org/".into())
        );
        assert_eq!(
            link("https://matrix.to/#/@a:b.c then https://example.org"),
            Some("https://example.org".into())
        );
        assert_eq!(link("http://localhost/x"), None);
        // Underlined, as it is typed: the mark is no part of it.
        assert_eq!(
            link("<u>https://example.org/kiln</u>"),
            Some("https://example.org/kiln".into())
        );
        assert_eq!(
            link("https://user@example.org/x"),
            Some("https://user@example.org/x".into())
        );
        // Written from www. on, as people do; taken to be https, as the clients show it.
        assert_eq!(
            link("see www.example.org/glass."),
            Some("https://www.example.org/glass".into())
        );
        assert_eq!(
            link("(www.example.org)"),
            Some("https://www.example.org".into())
        );
        assert_eq!(link("www.example"), None);
        assert_eq!(link("awww.example.org"), None);
        assert_eq!(link("www."), None);
    }
}
