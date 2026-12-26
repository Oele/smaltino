//! A sticker pack of Signal's, by the link that shares it, made a pack here.
//!
//! The link holds the pack's ID and its key (`https://signal.art/addstickers/`, in the part
//! after `#`, which a browser sends to nobody). Signal's store has the pack locked: what it
//! learns is this device's network address and which pack is asked for, and neither what is
//! in it nor the key.
//!
//! The format, as public texts on it have it: the pack's list (`manifest.proto`) and each
//! picture are locked alike. HKDF (SHA-256, a salt of 32 zero bytes, "Sticker Pack") makes 64
//! bytes of the pack's key: the first half opens AES-256-CBC, the second an HMAC-SHA-256 over
//! what comes before it at the end. The list is a small protobuf: a title, an author, a
//! cover, and the stickers, each with a number and an emoji. The pictures are WebP, PNG
//! (which may move) or GIF.

use std::time::Duration;

use aes::Aes256;
use cbc::cipher::{BlockModeDecrypt, KeyIvInit, block_padding::Pkcs7};
use hkdf::Hkdf;
use hmac::{Hmac, KeyInit, Mac};
use prost::Message;
use serde::Serialize;
use sha2::Sha256;
use url::Url;

use super::{
    CREDIT_CHARS, NAME_CHARS, PackUse,
    brought::{Bringing, Brought, PICTURE_WITHIN, Target, Wanted},
    emoji_zip, shown_line,
};
use crate::{
    App, Callback, Error, Result, Stopper,
    outside::{Outside, Problem},
    words::t,
};

/// Where Signal keeps the packs.
const STORE: &str = "https://cdn-ca.signal.org/stickers";

/// How large a pack's list may be, and how long it may take. (Two hundred stickers take a
/// few thousand bytes.)
const LIST_AT_MOST: usize = 256 * 1024;
const LIST_WITHIN: Duration = Duration::from_secs(30);

/// As many stickers as Signal lets one pack have.
const STICKERS_AT_MOST: usize = 200;

/// How large one picture may be, locked: what an emoji of a ZIP may be, and the lock.
const PICTURE_AT_MOST: usize = 1024 * 1024 + 64;

/// How many characters of what a sticker says it stands for are taken: one emoji.
const EMOJI_CHARS: usize = 16;

/// A sticker of a pack.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SignalSticker {
    /// Its number in the pack, for `App::signal_sticker`.
    pub id: u32,
    /// The emoji it stands for, if the pack says one.
    pub emoji: Option<String>,
}

/// What is behind a link to a sticker pack of Signal's.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SignalPack {
    pub title: Option<String>,
    pub author: Option<String>,
    pub stickers: Vec<SignalSticker>,
}

#[derive(Clone, PartialEq, Message)]
struct Manifest {
    #[prost(string, optional, tag = "1")]
    title: Option<String>,
    #[prost(string, optional, tag = "2")]
    author: Option<String>,
    #[prost(message, repeated, tag = "4")]
    stickers: Vec<Listed>,
}

#[derive(Clone, PartialEq, Message)]
struct Listed {
    #[prost(uint32, optional, tag = "1")]
    id: Option<u32>,
    #[prost(string, optional, tag = "2")]
    emoji: Option<String>,
}

/// What a link says: which pack, and what opens it.
struct Link {
    pack: String,
    key: [u8; 32],
    /// Where the pack is: [`STORE`], but for a test's stand-in.
    store: String,
}

/// Exactly `N` bytes, written in letters.
fn bytes<const N: usize>(hex: &str) -> Option<[u8; N]> {
    let mut read = [0; N];
    if hex.len() != N * 2 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    for (byte, at) in read.iter_mut().zip((0..).step_by(2)) {
        *byte = u8::from_str_radix(&hex[at..at + 2], 16).ok()?;
    }
    Some(read)
}

impl Link {
    /// Reads `https://signal.art/addstickers/#pack_id=…&pack_key=…`, and the same as
    /// Signal's own app has it (`sgnl://addstickers/?…`). In a test build (`tested`) a link
    /// over plain HTTP is to a stand-in for Signal, which is the store as well: no test asks
    /// Signal.
    fn read(link: &str, tested: bool) -> Option<Self> {
        let url = Url::parse(link.trim()).ok()?;
        let mut store = STORE.to_owned();
        let said = match (url.scheme(), url.host_str()?) {
            ("https", "signal.art") if url.path().trim_end_matches('/') == "/addstickers" => {
                url.fragment()?
            }
            ("sgnl", "addstickers") => url.query()?,
            ("http", _) if tested && url.path() == "/addstickers/" => {
                store = url.join("/stickers").ok()?.into();
                url.fragment()?
            }
            _ => return None,
        };
        let value = |name: &str| {
            url::form_urlencoded::parse(said.as_bytes())
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.to_ascii_lowercase())
        };
        let pack = value("pack_id")?;
        bytes::<16>(&pack)?;
        Some(Self {
            key: bytes(&value("pack_key")?)?,
            pack,
            store,
        })
    }

    /// The link that the user gave, in this build.
    fn given(link: &str) -> Result<Self> {
        Self::read(link, crate::transport::plain_http_allowed())
            .ok_or_else(|| Error::Outside(t("that is not a link to a sticker pack of Signal")))
    }

    /// Opens what the store has locked with this pack's key; none where it was locked with
    /// another, or changed since.
    fn open(&self, locked: &[u8]) -> Option<Vec<u8>> {
        let mut keys = [0; 64];
        Hkdf::<Sha256>::new(Some(&[0; 32]), &self.key)
            .expand(b"Sticker Pack", &mut keys)
            .ok()?;
        let (key, seal_key) = keys.split_at(32);
        let (sealed, seal) = locked.split_at_checked(locked.len().checked_sub(32)?)?;
        let (iv, inside) = sealed.split_at_checked(16)?;
        let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(seal_key).ok()?;
        mac.update(sealed);
        mac.verify_slice(seal).ok()?;
        cbc::Decryptor::<Aes256>::new_from_slices(key, iv)
            .ok()?
            .decrypt_padded_vec::<Pkcs7>(inside)
            .ok()
    }

    /// The address of one file of the pack.
    fn file(&self, name: &str) -> Result<Url> {
        Url::parse(&format!("{}/{}/{name}", self.store, self.pack))
            .map_err(|_| said_of(Problem::NotReachable))
    }
}

/// What the store's refusal means: it has no such pack, or no longer.
fn said_of(problem: Problem) -> Error {
    match problem {
        Problem::Refused(403 | 404 | 410) => {
            Error::Outside(t("Signal does not have this sticker pack (any more)"))
        }
        problem => problem.about("Signal"),
    }
}

/// The list of a pack: each sticker once, cut and cleaned as another's words are.
fn read_list(list: &[u8]) -> Option<SignalPack> {
    let list = Manifest::decode(list).ok()?;
    let mut stickers: Vec<SignalSticker> = Vec::new();
    for listed in list.stickers {
        let id = listed.id.unwrap_or_default();
        if stickers.len() < STICKERS_AT_MOST && !stickers.iter().any(|one| one.id == id) {
            let emoji = listed.emoji.and_then(|said| shown_line(&said, EMOJI_CHARS));
            stickers.push(SignalSticker { id, emoji });
        }
    }
    let line = |said: Option<String>, chars| shown_line(&said?, chars);
    Some(SignalPack {
        title: line(list.title, NAME_CHARS),
        author: line(list.author, CREDIT_CHARS),
        stickers,
    })
}

async fn ask(outside: &Outside, link: &Link) -> Result<SignalPack> {
    let locked = outside
        .fetch_kept(&link.file("manifest.proto")?, LIST_AT_MOST, LIST_WITHIN)
        .await
        .map_err(said_of)?;
    link.open(&locked)
        .and_then(|list| read_list(&list))
        .filter(|pack| !pack.stickers.is_empty())
        .ok_or_else(|| {
            Error::Outside(t(
                "this sticker pack does not open: the link may not be whole",
            ))
        })
}

/// What a sticker is called in a pack here: after its emoji, in letters, or after the pack.
fn name_of(sticker: &SignalSticker) -> String {
    sticker.emoji.as_deref().and_then(emojis::get).map_or_else(
        || "sticker".to_owned(),
        |emoji| {
            emoji
                .shortcode()
                .map_or_else(|| emoji.name().replace(' ', "_"), str::to_owned)
        },
    )
}

impl App {
    /// The sticker pack behind a link of Signal's: its title, its author and what is in it.
    /// Signal sees this device's network address and which pack it is: the user is told so
    /// first.
    pub async fn signal_pack(&self, link: &str) -> Result<SignalPack> {
        self.parental.check()?;
        let link = Link::given(link)?;
        let outside = self.outside().map_err(said_of)?;
        outside.forget();
        ask(outside, &link).await
    }

    /// The picture of one sticker of that pack, to show it.
    pub async fn signal_sticker(&self, link: &str, id: u32) -> Result<Vec<u8>> {
        self.parental.check()?;
        let link = Link::given(link)?;
        let url = link.file(&format!("full/{id}"))?;
        let locked = self
            .outside()
            .map_err(said_of)?
            .fetch_kept(&url, PICTURE_AT_MOST, PICTURE_WITHIN)
            .await
            .map_err(said_of)?;
        let picture = link.open(&locked).ok_or(Error::BadEmojiZip)?;
        Ok(emoji_zip::one_picture(&picture)?.bytes)
    }

    /// Makes a pack of all its stickers: a new one of a room, called `title`, for those who
    /// may change its packs, or in the user's own (`room_id` none). Its author stays whom it
    /// is owed to. `on_progress` and `stopper`: as for [`App::bring_server_emoji`].
    pub async fn bring_signal_pack(
        &self,
        room_id: Option<&str>,
        title: &str,
        link: &str,
        on_progress: Callback<Bringing>,
        stopper: &Stopper,
    ) -> Result<Brought> {
        self.parental.check()?;
        let link = Link::given(link)?;
        let bringing = async {
            let outside = self.outside().map_err(said_of)?;
            let pack = ask(outside, &link).await?;
            let wanted = pack
                .stickers
                .into_iter()
                .map(|sticker| {
                    Ok(Wanted {
                        name: name_of(&sticker),
                        url: link.file(&format!("full/{}", sticker.id))?,
                        body: sticker.emoji,
                    })
                })
                .collect::<Result<_>>()?;
            let target = Target {
                room: room_id,
                title,
                credit: pack.author,
                usage: PackUse::Sticker,
            };
            let read = |locked: Vec<u8>| link.open(&locked);
            self.bring(target, wanted, PICTURE_AT_MOST, read, &on_progress)
                .await
        };
        self.write_brought(stopper.unless_stopped(bringing).await?)
            .await
    }
}

#[cfg(test)]
mod tests {
    use cbc::cipher::BlockModeEncrypt;
    use wiremock::{Mock, MockServer, ResponseTemplate, matchers::path};

    use super::*;

    const PNG: &[u8] = include_bytes!("../../../../tests/fixtures/picture.png");

    fn a_link() -> Link {
        let (pack, key) = ("0f".repeat(16), "a1".repeat(32));
        Link::read(
            &format!("https://signal.art/addstickers/#pack_id={pack}&pack_key={key}"),
            false,
        )
        .unwrap()
    }

    /// Locks as Signal does, written out here on its own: the other way round of `Link::open`.
    fn locked(key: &[u8; 32], inside: &[u8]) -> Vec<u8> {
        let mac = |key: &[u8], said: &[&[u8]]| {
            let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(key).unwrap();
            for part in said {
                mac.update(part);
            }
            mac.finalize().into_bytes().to_vec()
        };
        // HKDF by its definition (RFC 5869): one HMAC to extract, one for each half.
        let extracted = mac(&[0; 32], &[key]);
        let first = mac(&extracted, &[b"Sticker Pack", &[1]]);
        let second = mac(&extracted, &[&first, b"Sticker Pack", &[2]]);
        let iv = [9; 16];
        let mut all = iv.to_vec();
        all.extend(
            cbc::Encryptor::<Aes256>::new_from_slices(&first, &iv)
                .unwrap()
                .encrypt_padded_vec::<Pkcs7>(inside),
        );
        all.extend(mac(&second, &[&all]));
        all
    }

    #[test]
    fn a_link_says_which_pack_and_what_opens_it() {
        let (pack, key) = ("0F".repeat(16), "a1".repeat(32));
        for link in [
            format!(" https://signal.art/addstickers/#pack_id={pack}&pack_key={key} "),
            format!("https://signal.art/addstickers#pack_key={key}&pack_id={pack}&x=y"),
            format!("sgnl://addstickers/?pack_id={pack}&pack_key={key}"),
        ] {
            let read = Link::read(&link, false).unwrap();
            assert_eq!(read.pack, "0f".repeat(16));
            assert_eq!(read.key, [0xa1; 32]);
            assert_eq!(read.store, STORE);
        }
        let stand_in = format!("http://localhost:80/addstickers/#pack_id={pack}&pack_key={key}");
        assert_eq!(
            Link::read(&stand_in, true).unwrap().store,
            "http://localhost/stickers"
        );
        for link in [
            String::new(),
            pack.clone(),
            format!("https://signal.art/addstickers/#pack_id={pack}"),
            // (Sent to the server, a key would not be one: only after the `#`.)
            format!("https://signal.art/addstickers/?pack_id={pack}&pack_key={key}"),
            format!("https://signal.art/addstickers/#pack_id=..%2f..%2f&pack_key={key}"),
            format!("https://signal.art/addstickers/#pack_id={pack}&pack_key={key}00"),
            format!(
                "https://signal.art/addstickers/#pack_id={pack}&pack_key=zz{}",
                &key[2..]
            ),
            format!(
                "https://signal.art/addstickers/#pack_id=é{}&pack_key={key}",
                &pack[2..]
            ),
            format!("https://signal.art.example.org/addstickers/#pack_id={pack}&pack_key={key}"),
            format!("https://signal.art/other/#pack_id={pack}&pack_key={key}"),
            format!("http://signal.art/addstickers/#pack_id={pack}&pack_key={key}"),
            stand_in,
        ] {
            assert!(Link::read(&link, false).is_none(), "{link}");
        }
    }

    #[test]
    fn only_what_was_locked_with_the_packs_key_opens() {
        let link = a_link();
        for inside in [b"".as_slice(), b"clay", &[7; 16], PNG] {
            assert_eq!(link.open(&locked(&link.key, inside)).unwrap(), inside);
        }
        let whole = locked(&link.key, PNG);
        assert!(link.open(&locked(&[3; 32], PNG)).is_none());
        for at in [0, 20, whole.len() - 1] {
            let mut changed = whole.clone();
            changed[at] ^= 1;
            assert!(link.open(&changed).is_none());
        }
        for short in [0, 31, 32, 48, 64] {
            assert!(link.open(&whole[..short]).is_none());
        }
    }

    /// A pack locked by a program that shares nothing with this one (`make.py` beside it).
    #[test]
    fn a_pack_locked_elsewhere_opens() {
        let link = Link::read(
            &format!(
                "https://signal.art/addstickers/#pack_id=0123456789abcdef0123456789abcdef&pack_key={}",
                "a1".repeat(32)
            ),
            false,
        )
        .unwrap();
        let list = include_bytes!("../../../../tests/fixtures/signal/manifest.proto");
        let pack = read_list(&link.open(list).unwrap()).unwrap();
        assert_eq!(pack.title.as_deref(), Some("Clay cups"));
        assert_eq!(pack.author.as_deref(), Some("Ada Potter"));
        assert_eq!(pack.stickers.len(), 3);
        let first = include_bytes!("../../../../tests/fixtures/signal/0");
        let picture = emoji_zip::one_picture(&link.open(first).unwrap()).unwrap();
        assert_eq!((picture.width, picture.height), (32, 32));
    }

    fn listed(title: &str, author: &str, stickers: &[(u32, &str)]) -> Vec<u8> {
        let stickers = stickers
            .iter()
            .map(|&(id, emoji)| Listed {
                id: Some(id),
                emoji: Some(emoji.to_owned()),
            })
            .collect();
        Manifest {
            title: Some(title.to_owned()),
            author: Some(author.to_owned()),
            stickers,
        }
        .encode_to_vec()
    }

    #[test]
    fn a_packs_words_are_cut_and_its_stickers_counted() {
        // Written byte by byte: a title, an author, a cover, which is passed over, and
        // stickers 0 (which protobuf may leave unsaid) and 1.
        let by_hand =
            b"\x0a\x04Clay\x12\x03Ada\x1a\x02\x08\x01\x22\x05\x12\x03\xe2\x98\x95\x22\x02\x08\x01";
        let pack = read_list(by_hand).unwrap();
        assert_eq!(pack.title.as_deref(), Some("Clay"));
        assert_eq!(pack.author.as_deref(), Some("Ada"));
        let stickers: Vec<_> = pack
            .stickers
            .iter()
            .map(|one| (one.id, one.emoji.as_deref()))
            .collect();
        assert_eq!(stickers, [(0, Some("☕")), (1, None)]);

        let many: Vec<_> = (0..500).map(|n| (n / 2, "🐱")).collect();
        let pack = read_list(&listed(&"x".repeat(1000), "A\nda\u{202e}", &many)).unwrap();
        assert_eq!(pack.title.unwrap().chars().count(), NAME_CHARS);
        assert_eq!(pack.author.as_deref(), Some("A da"));
        assert_eq!(pack.stickers.len(), STICKERS_AT_MOST);
        let bare = read_list(&listed(" ", "", &[(1, "")])).unwrap();
        assert_eq!((bare.title, bare.author), (None, None));
        assert!(read_list(b"\x0a\xff\xff\xff\xff\x0f").is_none());
    }

    #[test]
    fn a_sticker_is_called_after_its_emoji() {
        let called = |emoji: Option<&str>| {
            name_of(&SignalSticker {
                id: 1,
                emoji: emoji.map(str::to_owned),
            })
        };
        assert_eq!(called(Some("☕")), "coffee");
        assert_eq!(called(Some("🐱")), "cat");
        assert_eq!(called(Some("clay")), "sticker");
        assert_eq!(called(None), "sticker");
    }

    #[tokio::test]
    async fn a_pack_is_asked_for_by_its_id_alone() {
        let server = MockServer::builder().start().await;
        let outside = Outside::new(true).unwrap();
        let link = Link {
            store: server.uri(),
            ..a_link()
        };
        let list = locked(&link.key, &listed("Clay", "Ada", &[(0, "☕")]));
        let answers = async |answer: ResponseTemplate| {
            server.reset().await;
            outside.forget();
            Mock::given(path(format!("/{}/manifest.proto", link.pack)))
                .respond_with(answer)
                .mount(&server)
                .await;
            ask(&outside, &link).await
        };
        let answer = |bytes: Vec<u8>| ResponseTemplate::new(200).set_body_bytes(bytes);
        let pack = answers(answer(list.clone())).await.unwrap();
        assert_eq!(pack.title.as_deref(), Some("Clay"));
        // (The key stays here.)
        let asked = server.received_requests().await.unwrap();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].url.query(), None);

        let said = async |answer| answers(answer).await.unwrap_err().to_string();
        assert_eq!(
            said(ResponseTemplate::new(403)).await,
            "Signal does not have this sticker pack (any more)"
        );
        let broken = "this sticker pack does not open: the link may not be whole";
        assert_eq!(said(answer(locked(&[3; 32], &list))).await, broken);
        let empty = locked(&link.key, &listed("Clay", "Ada", &[]));
        assert_eq!(said(answer(empty)).await, broken);
        let vast = answer(vec![0; LIST_AT_MOST + 1]);
        assert!(said(vast).await.ends_with("is too large"));
    }
}
