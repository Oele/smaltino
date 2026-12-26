//! Import custom emoji from selected files or a ZIP, and export a ZIP.
//! Nothing is extracted to disk.
//! Keep the picture intact (in particular, preserve animation), and nothing else that its file
//! says: `picture.rs`.
use std::{
    collections::{HashMap, HashSet},
    io::{Cursor, Read, Write},
    path::Path,
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use futures_util::{StreamExt, TryStreamExt, stream};
use image::ImageFormat;
use matrix_sdk::{
    RoomState,
    ruma::{TransactionId, time::Instant},
    sleep::sleep,
};
use serde::Serialize;
use serde_json::{Map, Value, json, value::RawValue};
use sha2::{Digest, Sha256};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

use super::{
    EMOTICON, NAME_AT_MOST, PACK, PackUse, WAITED_FOR,
    by_hand::{self, MAX_MOVING, MAX_MOVING_MEMORY, MAX_MOVING_SIDE, limits, moves, reader},
    pack_name,
    picture::Picture,
};
use crate::{App, Error, Result};

pub(super) const MIB: usize = 1024 * 1024;
pub(super) const MAX_ARCHIVE: usize = 16 * MIB;
const MAX_ENTRIES: usize = 2048;
const MAX_IMAGES: usize = 1000;
/// What one picture may be, as a file (with [`MIB`]) and on each side, and what reading it may
/// take. One that moves may be as large as where it is put into a pack by hand (`by_hand.rs`):
/// what is in a pack can be saved, and what was saved can be read again. All together have the
/// same limits either way.
pub(super) const MAX_SIDE: u32 = 1024;
pub(super) const MAX_MEMORY: u64 = 16 * MIB as u64;
/// For all pictures together: as many as a pack takes, each as large as Matrix has a sticker
/// (512 pixels on each side). They are read one after the other, so this is time, not memory;
/// and others get their turn in between ([`Turns`]).
const MAX_PIXELS: u64 = MAX_IMAGES as u64 * 512 * 512;
/// So much of a file says what kind of picture it is.
const BEGINNING: u64 = 16;
/// How long pictures are read before something else gets its turn.
const STRETCH: Duration = Duration::from_millis(20);
const MANIFESTS: [&str; 2] = ["pack.json", "meta.json"];

/// An in-memory image selection. The supplied name is never opened as a path.
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, serde::Deserialize)]
pub struct EmojiFile {
    pub name: String,
    #[serde(with = "serde_bytes")]
    pub bytes: Vec<u8>,
}

enum Source<'a> {
    Zip(&'a [u8]),
    Files(Vec<EmojiFile>),
}

/// A picture shown before importing. Its name is how it will be written in the room.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct EmojiZipImage {
    pub name: String,
    pub mime: String,
    pub base64: String,
}

/// The usable pictures in selection or archive order and how many files were left out.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct EmojiZipPreview {
    pub images: Vec<EmojiZipImage>,
    pub skipped: u32,
}

pub(super) fn unique_name(base: String, used: &mut HashSet<String>) -> String {
    if used.insert(base.to_ascii_lowercase()) {
        return base;
    }
    let mut n = 2;
    loop {
        let suffix = format!("_{n}");
        // pack_name returns ASCII only.
        let kept = base.len().min(NAME_AT_MOST - suffix.len());
        let name = format!("{}{suffix}", &base[..kept]);
        if used.insert(name.to_ascii_lowercase()) {
            return name;
        }
        n += 1;
    }
}

fn shortcode(path: &str) -> Option<String> {
    // Inspect the original name. ZIP libraries can strip a leading slash or
    // normalise a parent component before handing back an enclosed path.
    let path = path.replace('\\', "/");
    if path.starts_with('/')
        || path.contains([':', '\0'])
        || path
            .split('/')
            .any(|part| (part != "." && part.starts_with('.')) || part == "__MACOSX")
    {
        return None;
    }
    let stem = Path::new(&path).file_stem()?.to_str()?;
    // Slack uses +1 for thumbs up. '+' isn't allowed in a pack name.
    pack_name(if stem == "+1" { "plus_one" } else { stem }).ok()
}

/// Gives way between pictures: in the browser all of the core runs on one thread, and nothing
/// else happens there, not even a message coming in, while pictures are read.
struct Turns(Instant);

impl Turns {
    fn new() -> Self {
        Self(Instant::now())
    }

    async fn give_way(&mut self) {
        if self.0.elapsed() >= STRETCH {
            sleep(Duration::from_millis(1)).await;
            self.0 = Instant::now();
        }
    }
}

/// The pictures that were read whole, by the digests of their files: the import that comes after
/// a preview does not read them once more.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Looked {
    before: HashSet<[u8; 32]>,
    now: HashSet<[u8; 32]>,
}

impl Looked {
    /// For the next look. (Those of the last selection alone: 32 bytes for each picture.)
    fn looked(self) -> Self {
        Self {
            before: self.now,
            now: HashSet::new(),
        }
    }
}

fn picture(bytes: &[u8], pixels_left: &mut u64) -> Result<Option<(ImageFormat, u32, u32)>> {
    picture_once(bytes, pixels_left, &mut Looked::default())
}

/// The kind of a picture, and its width and height as it says them: nothing else is read.
fn measured(bytes: &[u8]) -> Option<(ImageFormat, u32, u32)> {
    let Ok(format @ (ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif | ImageFormat::WebP)) =
        image::guess_format(bytes)
    else {
        return None;
    };
    let (width, height) = reader(bytes, format, limits(MAX_MOVING_SIDE, MAX_MEMORY))
        .into_dimensions()
        .ok()?;
    (width > 0 && height > 0).then_some((format, width, height))
}

/// Whether it is no larger than a picture may be that stands still.
fn is_small(bytes: &[u8], width: u32, height: u32) -> bool {
    bytes.len() <= MIB && width.max(height) <= MAX_SIDE
}

/// Whether what begins so can be a picture that moves.
fn may_move(beginning: &[u8]) -> bool {
    matches!(
        image::guess_format(beginning),
        Ok(ImageFormat::Png | ImageFormat::Gif | ImageFormat::WebP)
    )
}

fn picture_once(
    bytes: &[u8],
    pixels_left: &mut u64,
    looked: &mut Looked,
) -> Result<Option<(ImageFormat, u32, u32)>> {
    let Some((format, width, height)) = measured(bytes) else {
        return Ok(None);
    };
    let room = if is_small(bytes, width, height) {
        limits(MAX_SIDE, MAX_MEMORY)
    } else if bytes.len() <= MAX_MOVING
        && width.max(height) <= MAX_MOVING_SIDE
        && moves(bytes, format)
    {
        limits(MAX_MOVING_SIDE, MAX_MOVING_MEMORY)
    } else {
        return Ok(None);
    };
    *pixels_left = pixels_left
        .checked_sub(u64::from(width) * u64::from(height))
        .ok_or(Error::BadEmojiZip)?;
    let digest = Sha256::digest(bytes).into();
    if !looked.before.contains(&digest)
        && !looked.now.contains(&digest)
        && reader(bytes, format, room).decode().is_err()
    {
        return Ok(None);
    }
    looked.now.insert(digest);
    Ok(Some((format, width, height)))
}

struct Entry {
    name: String,
    format: ImageFormat,
}

impl Entry {
    fn filename(&self) -> String {
        format!("{}.{}", self.name, self.format.extensions_str()[0])
    }
}

// Pleroma and Misskey. Only include the exported names and actual image types.
fn manifests(entries: &[Entry]) -> [Vec<u8>; 2] {
    let mut files = Map::new();
    let mut emojis = Vec::with_capacity(entries.len());
    for entry in entries {
        let filename = entry.filename();
        emojis.push(json!({
            "downloaded": true, "fileName": filename,
            "emoji": {
                "name": entry.name, "type": entry.format.to_mime_type(),
                "aliases": [], "category": null
            }
        }));
        files.insert(entry.name.clone(), Value::String(filename));
    }
    [
        json!({"pack": {}, "files": files}).to_string().into_bytes(),
        json!({"metaVersion": 2, "emojis": emojis})
            .to_string()
            .into_bytes(),
    ]
}

/// One picture at a time, so the app need not keep a second copy of the pack.
pub(super) struct Export {
    zip: ZipWriter<Cursor<Vec<u8>>>,
    entries: Vec<Entry>,
    used: HashSet<String>,
    remaining: Option<usize>,
    bytes_left: usize,
    pixels_left: u64,
}

impl Export {
    pub(super) fn new(count: usize) -> Result<Self> {
        if count == 0 {
            return Err(Error::BadEmojiZip);
        }
        if count > MAX_IMAGES {
            return Err(Error::PackTooLarge);
        }
        Ok(Self {
            zip: ZipWriter::new(Cursor::new(Vec::new())),
            entries: Vec::with_capacity(count),
            used: HashSet::new(),
            remaining: Some(count),
            bytes_left: MAX_ARCHIVE,
            pixels_left: MAX_PIXELS,
        })
    }

    fn write_file(&mut self, filename: &str, data: &[u8]) -> Result<()> {
        // Stored entries also fit the reader's larger uncompressed byte budget.
        self.bytes_left = self
            .bytes_left
            .checked_sub(data.len())
            .ok_or(Error::PackTooLarge)?;
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        self.zip
            .start_file(filename, options)
            .map_err(|_| Error::BadEmojiZip)?;
        self.zip.write_all(data).map_err(|_| Error::BadEmojiZip)
    }

    pub(super) fn push(&mut self, name: &str, bytes: &[u8]) -> Result<()> {
        // A failed push invalidates the whole export, even if the caller continues.
        let left = self
            .remaining
            .take()
            .and_then(|n| n.checked_sub(1))
            .ok_or(Error::BadEmojiZip)?;
        if bytes.len() > self.bytes_left {
            return Err(Error::PackTooLarge);
        }
        // (An error, rather than none: over the budget. And one that another app put there can
        // be larger than any here.)
        let (format, width, height) = picture(bytes, &mut self.pixels_left)
            .map_err(|_| Error::PackTooLarge)?
            .ok_or(if bytes.len() > MIB {
                Error::PackTooLarge
            } else {
                Error::BadEmojiZip
            })?;
        // What another app, or Smaltino before this, left in its file is not handed on.
        let picture = by_hand::as_seen(format, bytes, width, height).ok_or(Error::BadEmojiZip)?;
        let mut base = pack_name(name).map_err(|_| Error::BadEmojiZip)?;
        // Windows treats these as device names even with an image extension.
        if matches!(
            base.to_ascii_uppercase().as_bytes(),
            b"CON"
                | b"PRN"
                | b"AUX"
                | b"NUL"
                | [b'C', b'O', b'M', b'0'..=b'9']
                | [b'L', b'P', b'T', b'0'..=b'9']
        ) {
            base.insert(0, '_');
        }
        let entry = Entry {
            name: unique_name(base, &mut self.used),
            format: picture.format(),
        };
        self.write_file(&entry.filename(), &picture.bytes)?;
        self.entries.push(entry);
        self.remaining = Some(left);
        Ok(())
    }

    pub(super) fn finish(mut self) -> Result<Vec<u8>> {
        if self.remaining != Some(0) {
            return Err(Error::BadEmojiZip);
        }
        for (filename, data) in MANIFESTS.into_iter().zip(manifests(&self.entries)) {
            // (Read again up to this.)
            if data.len() > MIB {
                return Err(Error::PackTooLarge);
            }
            self.write_file(filename, &data)?;
        }
        let data = self
            .zip
            .finish()
            .map_err(|_| Error::BadEmojiZip)?
            .into_inner();
        // Include all headers and the central directory in the final size check.
        if data.len() > MAX_ARCHIVE {
            return Err(Error::PackTooLarge);
        }
        Ok(data)
    }
}

// A manifest suggests names only. A second name for the same path makes the
// suggestion ambiguous. Do not recover it from a later entry or the other file.
type Names = HashMap<String, Option<String>>;
const MAX_HINT_BYTES: usize = 1024;

fn suggest(names: &mut Names, path: String, name: &str) {
    if path.len() > MAX_HINT_BYTES
        || path.contains(['\\', ':'])
        || path.chars().any(char::is_control)
        || path
            .split('/')
            .any(|part| part.is_empty() || part.starts_with('.') || part == "__MACOSX")
        || name.len() > MAX_HINT_BYTES
        || name.contains(['/', '\\', ':'])
        || name.chars().any(char::is_control)
    {
        return;
    }
    if let Ok(name) = pack_name(name) {
        names
            .entry(path)
            .and_modify(|hint| *hint = None)
            .or_insert(Some(name));
    }
}

// Keep unneeded data (aliases, URLs, etc.) out of memory. Read at most as
// many entries as a ZIP may hold, including invalid or missing pictures.
struct ReadNames;

impl<'de> serde::de::Visitor<'de> for ReadNames {
    type Value = Names;

    fn expecting(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("a pack file map or an emoji list")
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(
        self,
        mut files: A,
    ) -> std::result::Result<Names, A::Error> {
        let mut names = Names::new();
        let mut seen = HashSet::new();
        while let Some((name, value)) = files.next_entry::<String, &'de RawValue>()? {
            if seen.len() == MAX_ENTRIES || !seen.insert(name.clone()) {
                return Err(serde::de::Error::custom("too many or repeated pack keys"));
            }
            if let Ok(path) = serde_json::from_str(value.get()) {
                suggest(&mut names, path, &name);
            }
        }
        Ok(names)
    }

    fn visit_seq<A: serde::de::SeqAccess<'de>>(
        self,
        mut emojis: A,
    ) -> std::result::Result<Names, A::Error> {
        #[derive(serde::Deserialize)]
        struct Local<'a> {
            #[serde(rename = "fileName")]
            path: String,
            downloaded: bool,
            #[serde(borrow)]
            emoji: &'a RawValue,
        }
        #[derive(serde::Deserialize)]
        struct Emoji {
            name: String,
        }
        let mut names = Names::new();
        let mut count = 0;
        while let Some(value) = emojis.next_element::<&'de RawValue>()? {
            count += 1;
            if count > MAX_ENTRIES {
                return Err(serde::de::Error::custom("too many emoji"));
            }
            if value.get().starts_with('{')
                && let Ok(local) = serde_json::from_str::<Local>(value.get())
                && local.downloaded
                && local.emoji.get().starts_with('{')
                && let Ok(emoji) = serde_json::from_str::<Emoji>(local.emoji.get())
            {
                suggest(&mut names, local.path, &emoji.name);
            }
        }
        Ok(names)
    }
}

fn read_names(manifest: usize, bytes: &[u8]) -> Option<Names> {
    #[derive(serde::Deserialize)]
    struct Index<'a> {
        #[serde(borrow)]
        files: Option<&'a RawValue>,
        #[serde(borrow)]
        emojis: Option<&'a RawValue>,
    }
    let index: Index<'_> = serde_json::from_slice(bytes).ok()?;
    if MANIFESTS[manifest] == "pack.json" {
        let mut reader = serde_json::Deserializer::from_str(index.files?.get());
        serde::Deserializer::deserialize_map(&mut reader, ReadNames).ok()
    } else {
        let mut reader = serde_json::Deserializer::from_str(index.emojis?.get());
        serde::Deserializer::deserialize_seq(&mut reader, ReadNames).ok()
    }
}

/// One picture that stands by itself, looked at as one of a ZIP is that stands still.
pub(super) fn one_picture(bytes: &[u8]) -> Result<Picture> {
    let (format, width, height) = small_one(bytes).ok_or(Error::BadEmojiZip)?;
    by_hand::as_seen(format, bytes, width, height).ok_or(Error::BadEmojiZip)
}

/// The width and height of one picture that stands by itself, if it is within what one emoji
/// may be, whether it moves or not.
pub(super) fn size_of_one(bytes: &[u8]) -> Option<(u32, u32)> {
    small_one(bytes).map(|(_, width, height)| (width, height))
}

fn small_one(bytes: &[u8]) -> Option<(ImageFormat, u32, u32)> {
    let (_, width, height) = measured(bytes)?;
    if !is_small(bytes, width, height) {
        return None;
    }
    picture(bytes, &mut { MAX_PIXELS }).ok()?
}

/// What the pictures of an import may still take together.
struct Left {
    images: usize,
    pixels: u64,
    /// By how much those that are written anew may be larger than their files were: those are
    /// counted where they come from.
    grown: usize,
}

impl Left {
    fn new() -> Self {
        Self {
            images: MAX_IMAGES,
            pixels: MAX_PIXELS,
            grown: MAX_ARCHIVE,
        }
    }
}

fn checked_picture(
    name: String,
    bytes: &[u8],
    left: &mut Left,
    looked: &mut Looked,
) -> Result<Option<Picture>> {
    let Some((format, width, height)) = picture_once(bytes, &mut left.pixels, looked)? else {
        return Ok(None);
    };
    let Some(mut picture) = by_hand::as_seen(format, bytes, width, height) else {
        return Ok(None);
    };
    left.images = left.images.checked_sub(1).ok_or(Error::BadEmojiZip)?;
    left.grown = left
        .grown
        .checked_sub(picture.bytes.len().saturating_sub(bytes.len()))
        .ok_or(Error::BadEmojiZip)?;
    picture.name = name;
    Ok(Some(picture))
}

// Keep the picker's order, including distinct files with the same basename.
// Only a ZIP can supply manifests. A loose file cannot rename another selection.
async fn selected_files(
    files: Vec<EmojiFile>,
    mut used: HashSet<String>,
    looked: &mut Looked,
) -> Result<(Vec<Picture>, u32)> {
    let count = files.len();
    if !(1..=MAX_ENTRIES).contains(&count) {
        return Err(Error::BadEmojiZip);
    }
    let mut budget = MAX_ARCHIVE;
    for file in &files {
        budget = budget
            .checked_sub(file.bytes.len())
            .ok_or(Error::BadEmojiZip)?;
    }
    let mut images = Vec::new();
    let mut left = Left::new();
    let mut turns = Turns::new();
    for EmojiFile { name, bytes } in files {
        turns.give_way().await;
        if name.len() > MAX_HINT_BYTES || name.ends_with(['/', '\\']) {
            continue;
        }
        let Some(base) = shortcode(&name) else {
            continue;
        };
        if let Some(mut image) = checked_picture(base, &bytes, &mut left, looked)? {
            image.name = unique_name(image.name, &mut used);
            images.push(image);
        }
    }
    let skipped = u32::try_from(count - images.len()).map_err(|_| Error::BadEmojiZip)?;
    Ok((images, skipped))
}

async fn unpack(
    bytes: &[u8],
    mut used: HashSet<String>,
    looked: &mut Looked,
) -> Result<(Vec<Picture>, u32)> {
    if bytes.len() > MAX_ARCHIVE {
        return Err(Error::BadEmojiZip);
    }
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| Error::BadEmojiZip)?;
    if zip.len() > MAX_ENTRIES || zip.has_overlapping_files().unwrap_or(true) {
        return Err(Error::BadEmojiZip);
    }
    let mut files = 0;
    let mut images = Vec::new();
    let mut bytes_left = 24 * MIB;
    let mut left = Left::new();
    let mut paths = Vec::new();
    let mut metadata = [Names::new(), Names::new()];
    let mut turns = Turns::new();
    for index in 0..zip.len() {
        turns.give_way().await;
        let raw = zip.by_index_raw(index).map_err(|_| Error::BadEmojiZip)?;
        if raw.is_dir() {
            continue;
        }
        files += 1;
        if !raw.is_file() || raw.encrypted() || raw.size() > MAX_MOVING as u64 {
            continue;
        }
        let Ok(path) = raw.name() else {
            continue;
        };
        let Some(base) = shortcode(&path) else {
            continue;
        };
        // Never normalize a manifest path or redirect a hint through an
        // alternate Unicode name. An empty path cannot match a suggestion.
        let path = if path.len() <= MAX_HINT_BYTES && path.as_bytes() == raw.name_raw() {
            path.into_owned()
        } else {
            String::new()
        };
        let manifest = MANIFESTS.iter().position(|&name| name == path);
        let size = raw.size();
        drop(raw);
        let large = size > MIB as u64;
        if large && manifest.is_some() {
            continue;
        }
        let Ok(file) = zip.by_index(index) else {
            continue;
        };
        // Account even for bad files, and never rely on the uncompressed size in a ZIP header.
        // Of a large one no more than its beginning is unfolded, unless it can be a picture that
        // moves: nothing else may be so large.
        let mut data = Vec::new();
        let mut file = file.take(if large { BEGINNING } else { size + 1 });
        let mut result = file.read_to_end(&mut data);
        if large && result.is_ok() && may_move(&data) {
            file.set_limit(size + 1 - BEGINNING);
            result = file.read_to_end(&mut data);
        }
        bytes_left = bytes_left
            .checked_sub(data.len())
            .ok_or(Error::BadEmojiZip)?;
        if result.is_err() || data.len() as u64 != size {
            continue;
        }
        if let Some(i) = manifest
            && data.iter().find(|byte| !byte.is_ascii_whitespace()) == Some(&b'{')
        {
            metadata[i] = read_names(i, &data).unwrap_or_default();
            continue;
        }
        if let Some(image) = checked_picture(base, &data, &mut left, looked)? {
            paths.push(path);
            images.push(image);
        }
    }
    // Both indexes may come last. Apply only unambiguous hints to validated
    // images, then resolve collisions in archive order as for ordinary ZIPs.
    let mut consumed = [false; 2];
    for (image, path) in images.iter_mut().zip(paths) {
        let hints = metadata.each_ref().map(|names| names.get(&path));
        let selected = match hints {
            [Some(Some(name)), None] | [None, Some(Some(name))] => Some(name),
            [Some(Some(a)), Some(Some(b))] if a == b => Some(a),
            _ => None,
        };
        if let Some(name) = selected {
            image.name.clone_from(name);
            for (i, hint) in hints.iter().enumerate() {
                consumed[i] |= hint.is_some();
            }
        }
        image.name = unique_name(std::mem::take(&mut image.name), &mut used);
    }
    let skipped = files - images.len() - consumed.into_iter().filter(|v| *v).count();
    Ok((
        images,
        u32::try_from(skipped).map_err(|_| Error::BadEmojiZip)?,
    ))
}

// Leave room for the pack name, the homeserver's event envelope and signatures.
pub(super) fn packs(
    title: &str,
    credit: Option<&str>,
    usage: PackUse,
    uploaded: Vec<(String, Value)>,
) -> Result<Vec<Value>> {
    const IMAGE_BUDGET: usize = 56 * 1024;
    let mut result = Vec::new();
    let mut images = Map::new();
    let mut size = 0;
    let mut finish = |images: Map<String, Value>| {
        let name = if result.is_empty() {
            title.to_owned()
        } else {
            format!("{title} ({})", result.len() + 1)
        };
        let mut pack = json!({"display_name": name});
        if let Some(credit) = credit {
            pack["attribution"] = json!(credit);
        }
        if let Some(uses) = usage.written() {
            pack["usage"] = uses;
        }
        result.push(json!({"pack": pack, "images": images}));
    };
    for (name, value) in uploaded {
        // Names contain only ASCII letters, digits, '-' and '_', so no escaping.
        let cost = name.len() + 4 + value.to_string().len();
        if cost > IMAGE_BUDGET {
            return Err(Error::BadEmojiZip);
        }
        if images.len() == 350 || size + cost > IMAGE_BUDGET {
            finish(std::mem::take(&mut images));
            size = 0;
        }
        size += cost;
        images.insert(name, value);
    }
    if !images.is_empty() {
        finish(images);
    }
    Ok(result)
}

impl App {
    async fn read_emoji(&self, room_id: &str, source: Source<'_>) -> Result<(Vec<Picture>, u32)> {
        let room = self.room(room_id)?;
        if room.state() != RoomState::Joined {
            return Err(Error::CannotAddEmoji);
        }
        let (packs, may_change) = self
            .packs()
            .with_permissions(room_id, EMOTICON, WAITED_FOR)
            .await?;
        if !may_change {
            return Err(Error::CannotAddEmoji);
        }
        let used = packs
            .into_iter()
            .flat_map(|pack| pack.images)
            .map(|image| image.name.to_ascii_lowercase())
            .collect();
        let mut looked = std::mem::take(&mut *self.pictures_looked_at.lock().unwrap()).looked();
        let read = match source {
            Source::Zip(bytes) => unpack(bytes, used, &mut looked).await,
            Source::Files(files) => selected_files(files, used, &mut looked).await,
        };
        if read.is_ok() {
            *self.pictures_looked_at.lock().unwrap() = looked;
        }
        read
    }

    /// Check names against the room and the user's other packs without uploading anything.
    pub async fn preview_emoji_zip(&self, room_id: &str, bytes: &[u8]) -> Result<EmojiZipPreview> {
        self.preview_emoji(room_id, Source::Zip(bytes)).await
    }

    /// Preview local files in selection order without creating a ZIP or uploading them.
    pub async fn preview_emoji_files(
        &self,
        room_id: &str,
        files: Vec<EmojiFile>,
    ) -> Result<EmojiZipPreview> {
        self.preview_emoji(room_id, Source::Files(files)).await
    }

    async fn preview_emoji(&self, room_id: &str, source: Source<'_>) -> Result<EmojiZipPreview> {
        let (pictures, skipped) = self.read_emoji(room_id, source).await?;
        let images = pictures
            .into_iter()
            .map(|p| EmojiZipImage {
                name: p.name,
                mime: p.mime.to_owned(),
                base64: STANDARD.encode(p.bytes),
            })
            .collect();
        Ok(EmojiZipPreview { images, skipped })
    }

    /// Import exactly the names the user approved. Each new pack gets a fresh state key,
    /// so writing it cannot replace the default pack or another member's changes.
    pub async fn import_emoji_zip(
        &self,
        room_id: &str,
        title: &str,
        bytes: &[u8],
        names: &[String],
    ) -> Result<u32> {
        self.import_emoji(room_id, title, Source::Zip(bytes), names)
            .await
    }

    /// Pass the same files, in the same order, and the names approved in the preview.
    pub async fn import_emoji_files(
        &self,
        room_id: &str,
        title: &str,
        files: Vec<EmojiFile>,
        names: &[String],
    ) -> Result<u32> {
        self.import_emoji(room_id, title, Source::Files(files), names)
            .await
    }

    async fn import_emoji(
        &self,
        room_id: &str,
        title: &str,
        source: Source<'_>,
        names: &[String],
    ) -> Result<u32> {
        let title = title.trim();
        if title.is_empty() || title.chars().count() > 80 || names.is_empty() {
            return Err(Error::EmojiPreviewChanged);
        }
        let (pictures, _) = self.read_emoji(room_id, source).await?;
        if !pictures.iter().map(|p| &p.name).eq(names) {
            return Err(Error::EmojiPreviewChanged);
        }
        let uploaded = stream::iter(pictures)
            .map(|p| async move {
                let info = json!({
                    "mimetype": p.mime, "w": p.width, "h": p.height, "size": p.bytes.len(),
                });
                let name = p.name.clone();
                let url = self.put_up(p).await?;
                Ok::<_, Error>((name, json!({ "url": url, "info": info })))
            })
            .buffered(4)
            .try_collect::<Vec<_>>()
            .await?;
        let room = self.room(room_id)?;
        for content in packs(title, None, PackUse::Emoji, uploaded)? {
            self.write_pack(
                room.room_id(),
                PACK,
                TransactionId::new().as_str(),
                &content,
            )
            .await?;
        }
        u32::try_from(names.len()).map_err(|_| Error::BadEmojiZip)
    }
}

#[cfg(test)]
mod tests {
    use image::metadata::Orientation;

    use super::*;
    use crate::stickers::picture_samples as samples;

    const ZIP: &[u8] = include_bytes!("../../../../tests/fixtures/emoji.zip");
    const PNG: &[u8] = include_bytes!("../../../../tests/fixtures/picture.png");

    fn now<T>(reading: impl Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(reading)
    }

    fn unpack(bytes: &[u8], used: HashSet<String>) -> Result<(Vec<Picture>, u32)> {
        now(super::unpack(bytes, used, &mut Looked::default()))
    }

    fn selected_files(files: Vec<EmojiFile>, used: HashSet<String>) -> Result<(Vec<Picture>, u32)> {
        now(super::selected_files(files, used, &mut Looked::default()))
    }

    fn file(name: &str, bytes: &[u8]) -> EmojiFile {
        EmojiFile {
            name: name.to_owned(),
            bytes: bytes.to_vec(),
        }
    }

    /// While a large selection is read, something else on the same thread goes on.
    #[test]
    fn others_get_their_turn_while_pictures_are_read() {
        let mut large = Cursor::new(Vec::new());
        image::RgbImage::from_fn(700, 700, |x, y| {
            image::Rgb([x * y, x, x ^ y].map(|n| n.to_le_bytes()[0]))
        })
        .write_to(&mut large, ImageFormat::Jpeg)
        .unwrap();
        // (Each a picture of its own.)
        let files: Vec<EmojiFile> = (0..12_u8)
            .map(|n| file(&format!("p{n}.jpg"), &[large.get_ref(), &[n][..]].concat()))
            .collect();
        let zipped = {
            let files: Vec<(&str, &[u8])> = files.iter().map(|f| (&*f.name, &*f.bytes)).collect();
            archive(&files)
        };
        let count = async |reading: std::pin::Pin<Box<dyn Future<Output = usize> + '_>>| {
            let mut had = 0;
            let mut reading = reading;
            let mut every = tokio::time::interval(Duration::from_millis(1));
            // (One for each time that it could, not all that it missed.)
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tokio::select! {
                    biased;
                    read = &mut reading => return (read, had),
                    _ = every.tick() => had += 1,
                }
            }
        };
        now(async {
            let mut looked = Looked::default();
            let started = Instant::now();
            let reading = async {
                let read = super::selected_files(files.clone(), HashSet::new(), &mut looked).await;
                read.unwrap().0.len()
            };
            let (read, had) = count(Box::pin(reading)).await;
            eprintln!("{had} turns in {:?}", started.elapsed());
            assert_eq!(read, 12);
            assert!(had >= 5, "{had}");
            let mut again = Looked::default();
            let reading = async {
                let read = super::unpack(&zipped, HashSet::new(), &mut again).await;
                read.unwrap().0.len()
            };
            let (read, had) = count(Box::pin(reading)).await;
            assert_eq!(read, 12);
            assert!(had >= 5, "{had}");
            assert_eq!(looked, again);

            // What the preview looked at is not read once more.
            let mut again = again.looked();
            let started = Instant::now();
            let read = super::unpack(&zipped, HashSet::new(), &mut again).await;
            assert_eq!(read.unwrap().0.len(), 12);
            eprintln!("known already: {:?}", started.elapsed());
        });
    }

    /// A picture that was read whole is known by all of its bytes, and by nothing less.
    #[test]
    fn only_what_was_read_whole_is_not_read_again() {
        // (Its size can be read, and not the picture.)
        let broken = &PNG[..PNG.len() / 2];
        let mut looked = Looked::default();
        assert!(
            picture_once(PNG, &mut { MAX_PIXELS }, &mut looked)
                .unwrap()
                .is_some()
        );
        assert!(
            picture_once(broken, &mut { MAX_PIXELS }, &mut looked)
                .unwrap()
                .is_none()
        );
        assert_eq!(looked.now.len(), 1);
        // One that is known is not read: this one could not be.
        looked.before.insert(Sha256::digest(broken).into());
        assert!(
            picture_once(broken, &mut { MAX_PIXELS }, &mut looked)
                .unwrap()
                .is_some()
        );
        // The pixels count all the same.
        assert!(picture_once(PNG, &mut 1, &mut looked).is_err());
    }

    fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for &(name, data) in files {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn a_slack_archive_keeps_gifs_and_skips_the_readme() {
        let (images, skipped) = unpack(ZIP, HashSet::from(["wave".to_owned()])).unwrap();
        assert_eq!((images.len(), skipped), (2, 1));
        assert_eq!(images[0].name, "wave_2");
        assert_eq!(images[0].bytes, PNG);
        assert_eq!(images[1].name, "party-cat");
        assert_eq!(images[1].mime, "image/gif");
        assert_eq!((images[1].width, images[1].height), (1, 1));
    }

    #[test]
    fn an_export_keeps_the_images_and_describes_each_in_both_manifests() {
        let (original, _) = unpack(ZIP, HashSet::new()).unwrap();
        let gif = &original[1].bytes;
        let mut export = Export::new(2).unwrap();
        export.push("Wave", PNG).unwrap();
        export.push("wave", gif).unwrap();
        let bytes = export.finish().unwrap();
        let mut zip = ZipArchive::new(Cursor::new(&bytes)).unwrap();
        let names = zip
            .file_names()
            .map(|name| name.unwrap().into_owned())
            .collect::<Vec<_>>();
        assert_eq!(names, ["Wave.png", "wave_2.gif", "pack.json", "meta.json"]);
        let pack: Value = serde_json::from_reader(zip.by_name("pack.json").unwrap()).unwrap();
        assert_eq!(
            pack,
            json!({
                "pack": {}, "files": {"Wave": "Wave.png", "wave_2": "wave_2.gif"}
            })
        );
        let meta: Value = serde_json::from_reader(zip.by_name("meta.json").unwrap()).unwrap();
        assert_eq!(
            meta,
            json!({
                "metaVersion": 2, "emojis": [
                    {"fileName": "Wave.png", "downloaded": true,
                     "emoji": {"name": "Wave", "type": "image/png", "aliases": [], "category": null}},
                    {"fileName": "wave_2.gif", "downloaded": true,
                     "emoji": {"name": "wave_2", "type": "image/gif", "aliases": [], "category": null}}
                ]
            })
        );
        let (images, skipped) = unpack(&bytes, HashSet::from(["wave".to_owned()])).unwrap();
        assert_eq!((images.len(), skipped), (2, 0));
        assert_eq!(images[0].name, "Wave_2");
        assert_eq!(images[0].bytes, PNG);
        assert_eq!(images[1].name, "wave_2_2");
        assert_eq!(&images[1].bytes, gif);
    }

    #[test]
    fn an_export_uses_short_flat_filenames_and_the_real_image_format() {
        let long = "x".repeat(NAME_AT_MOST + 50);
        let names: [&str; 5] = [r"../path\cat.gif", "con", "_Con", &long, &long];
        let mut export = Export::new(names.len()).unwrap();
        for name in names {
            export.push(name, PNG).unwrap();
        }
        let (images, skipped) = unpack(&export.finish().unwrap(), HashSet::new()).unwrap();
        assert_eq!((images.len(), skipped), (5, 0));
        assert_eq!(images[0].name, "___path_cat_gif");
        assert_eq!(images[0].mime, "image/png");
        assert_eq!(images[1].name, "_con");
        assert_eq!(images[2].name, "_Con_2");
        assert_eq!(images[3].name, "x".repeat(NAME_AT_MOST));
        assert_eq!(
            images[4].name,
            format!("{}_2", "x".repeat(NAME_AT_MOST - 2))
        );
    }

    #[test]
    fn unrelated_json_files_still_count_as_skipped() {
        let bytes = archive(&[
            ("wave.png", PNG),
            (
                "pack.json",
                br#"{"files":{"wave":"missing.png"},"pack":{}}"#,
            ),
            ("meta.json", b"{}"),
            ("other/meta.json", b"not JSON"),
        ]);
        let (images, skipped) = unpack(&bytes, HashSet::new()).unwrap();
        assert_eq!((images.len(), skipped), (1, 3));
        let disguised = archive(&[("pack.json", PNG), ("meta.json", b"{}")]);
        let (images, skipped) = unpack(&disguised, HashSet::new()).unwrap();
        assert_eq!((images.len(), skipped), (1, 1));
        assert_eq!(images[0].name, "pack");
    }

    #[test]
    fn a_late_pack_index_names_the_original_images_in_archive_order() {
        let (original, _) = unpack(ZIP, HashSet::new()).unwrap();
        let gif = &original[1].bytes;
        let files = r#"
            {"files":{"sun rise":"one/raw.png","Sun Rise":"木/été/raw.png","absent":"404.png"}}
        "#;
        let bytes = archive(&[
            ("木/été/raw.png", gif),
            ("one/raw.png", PNG),
            ("other/raw.png", PNG),
            ("pack.json", files.as_bytes()),
        ]);
        let (images, skipped) = unpack(&bytes, HashSet::from(["sun_rise".to_owned()])).unwrap();
        assert_eq!((images.len(), skipped), (3, 0));
        assert_eq!(images[0].name, "Sun_Rise_2");
        assert_eq!(&images[0].bytes, gif);
        assert_eq!(images[0].mime, "image/gif");
        assert_eq!(images[1].name, "sun_rise_3");
        assert_eq!(images[1].bytes, PNG);
        assert_eq!(images[2].name, "raw");
    }

    #[test]
    fn only_a_downloaded_local_emoji_can_suggest_a_name() {
        let meta = br#"{"emojis":[
            {"fileName":"a.png","downloaded":false,"emoji":{"name":"false"}},
            {"fileName":"b.png","emoji":{"name":"missing"}},
            {"fileName":"c.png","downloaded":"true","emoji":{"name":"string"}},
            {"fileName":"d.png","downloaded":true,"emoji":{"aliases":["wrong"]}},
            {"fileName":"e.png","downloaded":true,"emoji":{"name":7}},
            {"fileName":"f.png","downloaded":true,"emoji":{"name":"Lime","type":"image/gif","aliases":["a"]}}
        ]}"#;
        let bytes = archive(&[
            ("meta.json", meta),
            ("a.png", PNG),
            ("b.png", PNG),
            ("c.png", PNG),
            ("d.png", PNG),
            ("e.png", PNG),
            ("f.png", PNG),
        ]);
        let (images, skipped) = unpack(&bytes, HashSet::new()).unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(
            images.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            ["a", "b", "c", "d", "e", "Lime"]
        );
        assert_eq!(images[5].mime, "image/png");
    }

    #[test]
    fn a_manifest_counts_only_when_it_names_a_valid_picture() {
        let bytes = archive(&[
            ("wave.png", PNG),
            ("pack.json", br#"{"files":{"wave":"wave.png"}}"#),
            ("nested/pack.json", br#"{"files":{"no":"wave.png"}}"#),
            ("nested/meta.json", br#"{"emojis":[]}"#),
            ("broken.png", &PNG[..32]),
            ("meta.json", br#"{"emojis":[{"fileName":"broken.png","downloaded":true,"emoji":{"name":"no"}}]}"#),
        ]);
        let (images, skipped) = unpack(&bytes, HashSet::new()).unwrap();
        assert_eq!((images.len(), skipped), (1, 4));
        assert_eq!(images[0].name, "wave");
    }

    #[test]
    fn conflicting_hints_and_duplicate_keys_fall_back_to_the_stem() {
        let indexes: &[(&[u8], &[u8])] = &[
            (br#"{"files":{"first":"a.png","second":"a.png"}}"#, b"{}"),
            (br#"{"files":{"same":"missing.png","same":"a.png"}}"#, b"{}"),
            (br#"{"files":{},"files":{"last":"a.png"}}"#, b"{}"),
            (b"{}", br#"{"emojis":[{"fileName":"a.png","downloaded":true,"emoji":{"name":"x","name":"y"}}]}"#),
            (b"{}", br#"{"emojis":[{"fileName":"a.png","downloaded":false,"downloaded":true,"emoji":{"name":"x"}}]}"#),
            (br#"{"files":{"one":"a.png"}}"#, br#"{"emojis":[{"fileName":"a.png","downloaded":true,"emoji":{"name":"two"}}]}"#),
            (br#"{"files":["a.png"]}"#, br#"{"emojis":{"fileName":"a.png"}}"#),
            (br#"{"files":{"name":"a.png"}}"#, br#"{"emojis":[
                {"fileName":"a.png","downloaded":true,"emoji":{"name":"name"}},
                {"fileName":"a.png","downloaded":true,"emoji":{"name":"different"}}
            ]}"#),
        ];
        for &(pack, meta) in indexes {
            let bytes = archive(&[("a.png", PNG), ("pack.json", pack), ("meta.json", meta)]);
            let (images, skipped) = unpack(&bytes, HashSet::new()).unwrap();
            assert_eq!((images[0].name.as_str(), skipped), ("a", 2));
        }
    }

    #[test]
    fn a_hint_must_match_a_safe_path_exactly() {
        let files = json!({"files": {
            "leaf":"a.png", "case":"Sub/a.png", "dot":"./sub/a.png", "extra":"sub//a.png",
            "up":"other/../sub/a.png", "slash":"sub\\a.png", "absolute":"/sub/a.png",
            "remote":"https://example.invalid/sub/a.png", "alias":"alias:a",
            "hidden":".hidden/a.png", "drive":"C:/sub/a.png",
            "../escape":"sub/a.png", "alias:code":"sub/a.png"
        }});
        let bytes = archive(&[
            ("sub/a.png", PNG),
            (".hidden/a.png", PNG),
            ("pack.json", &serde_json::to_vec(&files).unwrap()),
        ]);
        let (images, skipped) = unpack(&bytes, HashSet::new()).unwrap();
        assert_eq!((images.len(), skipped), (1, 2));
        assert_eq!(images[0].name, "a");
    }

    #[test]
    fn excessive_or_malformed_indexes_leave_ordinary_import_intact() {
        let mut files = Map::new();
        for i in 0..=MAX_ENTRIES {
            files.insert(format!("name{i}"), json!(format!("{i}.png")));
        }
        let mut emojis = vec![Value::Null; MAX_ENTRIES];
        emojis.push(json!({"fileName":"0.png","downloaded":true,"emoji":{"name":"last"}}));
        let cases: &[(&[u8], &[u8])] = &[
            (
                &serde_json::to_vec(&json!({"files":files})).unwrap(),
                &serde_json::to_vec(&json!({"emojis":emojis})).unwrap(),
            ),
            (
                &serde_json::to_vec(&json!({"files": {"x".repeat(MAX_HINT_BYTES + 1):"0.png"}}))
                    .unwrap(),
                b"{}",
            ),
            (b"{", b"{\xff}"),
            (&vec![b' '; MIB + 1], b"{}"),
        ];
        for &(pack, meta) in cases {
            let bytes = archive(&[("0.png", PNG), ("pack.json", pack), ("meta.json", meta)]);
            let (images, skipped) = unpack(&bytes, HashSet::new()).unwrap();
            assert_eq!((images[0].name.as_str(), skipped), ("0", 2));
        }
    }

    #[test]
    fn an_export_must_include_exactly_the_promised_set_of_valid_pictures() {
        assert!(matches!(Export::new(0), Err(Error::BadEmojiZip)));
        for count in [MAX_IMAGES + 1, usize::MAX] {
            assert!(matches!(Export::new(count), Err(Error::PackTooLarge)));
        }
        let mut short = Export::new(2).unwrap();
        short.push("wave", PNG).unwrap();
        assert!(matches!(short.finish(), Err(Error::BadEmojiZip)));
        let mut extra = Export::new(1).unwrap();
        extra.push("wave", PNG).unwrap();
        assert!(matches!(extra.push("extra", PNG), Err(Error::BadEmojiZip)));
        assert!(matches!(extra.finish(), Err(Error::BadEmojiZip)));
        let wall = include_bytes!("../../../../tests/fixtures/wall.png");
        let invalid: &[(&str, &[u8])] = &[
            ("...", PNG),
            ("pretend.png", b"not an image"),
            ("broken", &PNG[..32]),
            ("wide", wall),
        ];
        for &(name, data) in invalid {
            let mut export = Export::new(2).unwrap();
            export.push("wave", PNG).unwrap();
            assert!(matches!(export.push(name, data), Err(Error::BadEmojiZip)));
            assert!(matches!(
                export.push("replacement", PNG),
                Err(Error::BadEmojiZip)
            ));
            assert!(matches!(export.finish(), Err(Error::BadEmojiZip)));
        }
        let mut export = Export::new(1).unwrap();
        let large = export.push("large", &vec![0; MIB + 1]);
        assert!(matches!(large, Err(Error::PackTooLarge)));
    }

    #[test]
    fn the_export_budgets_are_shared_across_files_including_the_manifests() {
        let mut export = Export::new(2).unwrap();
        export.pixels_left = 64 * 48;
        export.push("one", PNG).unwrap();
        assert!(matches!(export.push("two", PNG), Err(Error::PackTooLarge)));
        let mut export = Export::new(2).unwrap();
        export.bytes_left = PNG.len() * 2 - 1;
        export.push("one", PNG).unwrap();
        assert!(matches!(export.push("two", PNG), Err(Error::PackTooLarge)));
        let mut export = Export::new(1).unwrap();
        export.bytes_left = PNG.len();
        export.push("one", PNG).unwrap();
        assert!(matches!(export.finish(), Err(Error::PackTooLarge)));
    }

    /// Stickers are 512 pixels on each side, and a pack from elsewhere has up to 200.
    #[test]
    fn a_large_pack_of_stickers_is_saved_and_read_again() {
        let mut sticker = Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(512, 512)
            .write_to(&mut sticker, ImageFormat::Png)
            .unwrap();
        let sticker = sticker.into_inner();
        let mut export = Export::new(200).unwrap();
        for n in 0..200 {
            export.push(&format!("sticker_{n}"), &sticker).unwrap();
        }
        let (images, skipped) = unpack(&export.finish().unwrap(), HashSet::new()).unwrap();
        assert_eq!((images.len(), skipped), (200, 0));
        let files = (0..200).map(|n| EmojiFile {
            name: format!("sticker_{n}.png"),
            bytes: sticker.clone(),
        });
        let (images, skipped) = selected_files(files.collect(), HashSet::new()).unwrap();
        assert_eq!((images.len(), skipped), (200, 0));
    }

    fn moving_gif(width: u32, frames: usize) -> Vec<u8> {
        let mut gif = Vec::new();
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut gif);
        for n in 0..frames {
            let colour = if n == 0 {
                [250, 0, 0, 255]
            } else {
                [0, 0, 250, 255]
            };
            let shown = image::RgbaImage::from_pixel(width, 24, image::Rgba(colour));
            encoder.encode_frame(image::Frame::new(shown)).unwrap();
        }
        drop(encoder);
        gif
    }

    fn padded(bytes: &[u8], length: usize) -> Vec<u8> {
        let mut bytes = bytes.to_vec();
        bytes.resize(length, 0);
        bytes
    }

    const MOVING_GIF: &[u8] = include_bytes!("../../../../tests/fixtures/metadata/comment.gif");
    const MOVING_WEBP: &[u8] = include_bytes!("../../../../tests/fixtures/metadata/moving.webp");
    const MOVING_PNG: &[u8] = include_bytes!("../../../../tests/fixtures/metadata/moving.png");

    /// As many pixels as one that moves may have, each as large as a PNG has them.
    fn vast_moving_png() -> Vec<u8> {
        let mut png = Cursor::new(Vec::new());
        image::DynamicImage::new_rgba16(2048, 2048)
            .write_to(&mut png, ImageFormat::Png)
            .unwrap();
        // (What says that it moves, after its first part.)
        let at = MOVING_PNG
            .windows(4)
            .position(|four| four == b"acTL")
            .unwrap();
        let mut png = png.into_inner();
        png.splice(33..33, MOVING_PNG[at - 4..at + 16].iter().copied());
        png
    }

    /// What the app itself lets a user put into a pack can be saved, and read again: also a
    /// picture that moves and is larger than an emoji that stands still may be.
    #[test]
    fn what_goes_into_a_pack_by_hand_is_saved_and_read_again() {
        let noise = image::RgbaImage::from_fn(600, 600, |x, y| {
            let n = Sha256::digest([x.to_le_bytes(), y.to_le_bytes()].concat());
            image::Rgba([n[0], n[1], n[2], n[3]])
        });
        let mut drawing = Cursor::new(Vec::new());
        noise.write_to(&mut drawing, ImageFormat::Png).unwrap();
        for (what, chosen) in [
            (
                "a GIF over 1 MiB",
                samples::enlarged(&moving_gif(64, 2), MIB + 1),
            ),
            (
                "a GIF of 4 MiB",
                samples::enlarged(&moving_gif(64, 2), 4 * MIB),
            ),
            (
                "a WebP of 4 MiB",
                samples::enlarged(&samples::webp(1, 3), 4 * MIB),
            ),
            (
                "a PNG of 4 MiB",
                samples::enlarged(&samples::png(1, 3), 4 * MIB),
            ),
            ("a GIF over 1024 pixels wide", moving_gif(1025, 2)),
            ("a GIF of 2048 pixels wide", moving_gif(2048, 2)),
            ("a PNG of 2048 pixels on each side", vast_moving_png()),
            ("a drawing that does not get smaller", drawing.into_inner()),
        ] {
            let size = chosen.len();
            let taken = by_hand::for_pack(&chosen).unwrap_or_else(|e| panic!("{what}: {e}"));
            // (What the samples say besides their picture is a few hundred bytes.)
            let as_large = taken.bytes.len() + 2048 > size;
            assert!(as_large || what.ends_with("smaller"), "{what}");
            let mut export = Export::new(2).unwrap();
            for name in ["wave", "still"] {
                let bytes = if name == "wave" { &taken.bytes } else { PNG };
                export
                    .push(name, bytes)
                    .unwrap_or_else(|e| panic!("{what}: {e}"));
            }
            let saved = export.finish().unwrap_or_else(|e| panic!("{what}: {e}"));
            let (from_zip, skipped) = unpack(&saved, HashSet::new()).unwrap();
            assert_eq!((from_zip.len(), skipped), (2, 0), "{what}");
            let files = vec![file("wave.gif", &taken.bytes), file("still.png", PNG)];
            let (from_files, skipped) = selected_files(files, HashSet::new()).unwrap();
            assert_eq!((from_files.len(), skipped), (2, 0), "{what}");
            for read in [&from_zip[0], &from_files[0]] {
                assert_eq!(read.name, "wave");
                assert!(read.bytes == taken.bytes, "{what}: not a byte changed");
                assert_eq!(
                    (read.mime, read.width, read.height),
                    (taken.mime, taken.width, taken.height),
                    "{what}"
                );
            }
        }
    }

    /// Nothing else is let in with them: one that stands still has the limits it had.
    #[test]
    fn only_one_that_moves_may_be_larger_and_no_larger_than_by_hand() {
        let mut wide = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(1025, 8)
            .write_to(&mut wide, ImageFormat::Png)
            .unwrap();
        for (what, bytes) in [
            ("a still PNG over 1 MiB", padded(PNG, MIB + 1)),
            ("a still PNG over 1024 pixels wide", wide.into_inner()),
            ("a GIF with one frame", moving_gif(1025, 1)),
            (
                "a GIF with one frame over 1 MiB",
                padded(&moving_gif(64, 1), MIB + 1),
            ),
            ("a GIF over 4 MiB", padded(MOVING_GIF, 4 * MIB + 1)),
            ("a WebP over 4 MiB", padded(MOVING_WEBP, 4 * MIB + 1)),
            ("a PNG over 4 MiB", padded(MOVING_PNG, 4 * MIB + 1)),
            ("a GIF over 2048 pixels wide", moving_gif(2049, 2)),
            (
                "a GIF over 1 MiB that breaks off",
                padded(&MOVING_GIF[..60], MIB + 1),
            ),
        ] {
            assert!(
                Export::new(1).unwrap().push("wave", &bytes).is_err(),
                "{what}"
            );
            let zipped = archive(&[("wave.gif", &bytes), ("cup.png", PNG)]);
            let (images, skipped) = unpack(&zipped, HashSet::new()).unwrap();
            assert_eq!((images.len(), skipped), (1, 1), "{what}");
            let files = vec![file("wave.gif", &bytes), file("cup.png", PNG)];
            let (images, skipped) = selected_files(files, HashSet::new()).unwrap();
            assert_eq!((images.len(), skipped), (1, 1), "{what}");
            // Nor is it one of those that are fetched one by one.
            assert!(one_picture(&bytes).is_err(), "{what}");
        }
        assert!(one_picture(&moving_gif(1025, 2)).is_err());
        assert!(one_picture(&padded(MOVING_GIF, MIB + 1)).is_err());
    }

    /// A small file that unfolds into much: what all of its pictures may be together is what
    /// it was, however large one of them may be.
    #[test]
    fn a_zip_of_large_pictures_that_move_keeps_to_what_a_zip_may_hold() {
        let large = padded(MOVING_GIF, 4 * MIB);
        let zip_of = |count: usize, bytes: &[u8]| {
            let names: Vec<String> = (0..count).map(|n| format!("p{n}.gif")).collect();
            let files: Vec<_> = names.iter().map(|name| (name.as_str(), bytes)).collect();
            archive(&files)
        };
        let six = zip_of(6, &large);
        assert!(six.len() < MIB, "{}", six.len());
        assert_eq!(unpack(&six, HashSet::new()).unwrap().0.len(), 6);
        let seven = zip_of(7, &large);
        assert!(matches!(
            unpack(&seven, HashSet::new()),
            Err(Error::BadEmojiZip)
        ));
        // What cannot be a picture that moves is not even unfolded: it is left out as before.
        let names: Vec<String> = (0..20).map(|n| format!("p{n}.bmp")).collect();
        let empty = vec![0; 3 * MIB];
        let mut files: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &*empty)).collect();
        files.push(("cup.png", PNG));
        let (images, skipped) = unpack(&archive(&files), HashSet::new()).unwrap();
        assert_eq!((images.len(), skipped), (1, 20));
        // Its pixels count like any other's, before it is read.
        let wide = moving_gif(2048, 2);
        assert!(picture(&wide, &mut (2048 * 24)).unwrap().is_some());
        assert!(picture(&wide, &mut (2048 * 24 - 1)).is_err());
    }

    /// What goes up of a file for a pack, by each way it can come into one, and what of it is
    /// saved in a ZIP.
    fn every_way(name: &str, bytes: &[u8]) -> Vec<(&'static str, Option<Vec<u8>>)> {
        let first = |read: Result<(Vec<Picture>, u32)>| read.unwrap().0.pop().map(|p| p.bytes);
        let saved = |bytes: &[u8]| {
            let mut export = Export::new(1).unwrap();
            export.push("wave", bytes).ok()?;
            let mut zip = ZipArchive::new(Cursor::new(export.finish().unwrap())).unwrap();
            let mut entry = Vec::new();
            zip.by_index(0).unwrap().read_to_end(&mut entry).unwrap();
            Some(entry)
        };
        vec![
            ("by hand", by_hand::for_pack(bytes).ok().map(|p| p.bytes)),
            (
                "as a file",
                first(selected_files(vec![file(name, bytes)], HashSet::new())),
            ),
            (
                "in a ZIP",
                first(unpack(&archive(&[(name, bytes)]), HashSet::new())),
            ),
            ("from a service", one_picture(bytes).ok().map(|p| p.bytes)),
            (
                "for a pack's name",
                by_hand::face(bytes).ok().map(|p| p.bytes),
            ),
            ("saved", saved(bytes)),
        ]
    }

    /// Whoever has the address of a picture in a pack can read all of its file: only the picture
    /// is in it, whichever way it came, and that is as it was, with all of its frames.
    #[test]
    fn nothing_a_file_says_besides_its_picture_goes_up() {
        for (name, bytes) in samples::all() {
            assert!(samples::says_more(&bytes), "{name}");
            let kind = image::guess_format(&bytes).unwrap();
            let frames = samples::frames(&bytes);
            assert_eq!(frames.len() > 1, name.starts_with("moving"), "{name}");
            for (way, up) in every_way(name, &bytes) {
                let up = up.unwrap_or_else(|| panic!("{name}, {way}: refused"));
                assert!(!samples::says_more(&up), "{name}, {way}");
                assert_eq!(image::guess_format(&up).unwrap(), kind, "{name}, {way}");
                assert!(samples::frames(&up) == frames, "{name}, {way}: the picture");
                if kind == ImageFormat::Gif {
                    let again = b"\x21\xFF\x0BNETSCAPE2.0\x03\x01\x03\0\0";
                    let has = up.windows(again.len()).any(|part| part == again);
                    assert!(has, "{name}, {way}: how often it plays");
                } else {
                    assert!(samples::has_profile(&up), "{name}, {way}: its colours");
                }
            }
        }
    }

    /// That a photo is to be turned stands among the camera's notes, and not every app reads
    /// those: it goes up as it is to be seen.
    #[test]
    fn one_that_is_to_be_turned_goes_up_as_it_is_to_be_seen() {
        for turn in 2..=8 {
            let turned = Orientation::from_exif(turn).unwrap();
            for (name, bytes) in [
                ("photo.jpg", samples::jpeg(turn)),
                ("drawing.png", samples::png(turn, 1)),
                ("said-late.png", samples::png_turned_at_its_end(turn)),
                ("still.webp", samples::webp(turn, 1)),
            ] {
                // (The decoder does not read what is said after the picture.)
                if name != "said-late.png" {
                    assert_eq!(samples::turn(&bytes), turned, "{name}");
                }
                let mut seen = image::load_from_memory(&bytes).unwrap();
                seen.apply_orientation(turned);
                let seen = seen.into_rgba8();
                for (way, up) in every_way(name, &bytes) {
                    let up = up.unwrap_or_else(|| panic!("{name}, {way}: refused"));
                    assert!(!samples::says_more(&up), "{name}, {way}");
                    let upright = samples::turn(&up) == Orientation::NoTransforms;
                    assert!(upright, "{name}, {turn}, {way}: its note");
                    let up = image::load_from_memory(&up).unwrap().into_rgba8();
                    assert_eq!(up.dimensions(), seen.dimensions(), "{name}, {turn}, {way}");
                    // (A photo is a little different each time that it is written.)
                    let apart = up
                        .iter()
                        .zip(seen.iter())
                        .map(|(a, b)| u32::from(a.abs_diff(*b)));
                    let apart = apart.sum::<u32>() / seen.iter().map(|_| 1).sum::<u32>();
                    let most = if name == "photo.jpg" { 4 } else { 0 };
                    assert!(apart <= most, "{name}, {turn}, {way}: {apart}");
                }
            }
        }
    }

    /// One that moves cannot be written anew: of its notes only that it is to be turned stays.
    #[test]
    fn one_that_moves_keeps_only_which_way_it_is_to_be_turned() {
        for (name, bytes) in [
            ("moving.png", samples::png(6, 3)),
            ("moving.webp", samples::webp(6, 3)),
        ] {
            for (way, up) in every_way(name, &bytes) {
                let up = up.unwrap_or_else(|| panic!("{name}, {way}: refused"));
                assert!(!samples::says_more(&up), "{name}, {way}");
                assert_eq!(samples::turn(&up), Orientation::Rotate90, "{name}, {way}");
                assert!(samples::frames(&up) == samples::frames(&bytes), "{name}");
            }
        }
    }

    /// What is not made as its kind is can hide anything: it is written anew where it stands
    /// still and can be read all the same, and goes nowhere otherwise.
    #[test]
    fn one_that_cannot_be_followed_never_goes_up_as_it_is() {
        let place = b"SECRET-PLACE";
        let within =
            |bytes: &[u8], at: usize, more: &[u8]| [&bytes[..at], more, &bytes[at..]].concat();
        let find = |bytes: &[u8], what: &[u8]| {
            let found = bytes.windows(what.len()).position(|part| part == what);
            found.unwrap()
        };
        let (photo, gif) = (samples::jpeg(1), samples::gif(3));
        let (png, webp) = (samples::png(1, 1), samples::webp(1, 1));
        let (moving_png, moving_webp) = (samples::png(1, 3), samples::webp(1, 3));
        let scan = find(&photo, &[0xFF, 0xDA]);
        let broken = [
            // Something between two parts of a photo, and a part of no kind there is.
            ("photo.jpg", within(&photo, scan, place), None),
            (
                "photo.jpg",
                within(&photo, scan, &[&[0xFF, 0xF0, 0, 14][..], place].concat()),
                None,
            ),
            // A part that must be understood, and breaking off within one.
            (
                "drawing.png",
                within(&png, 33, &samples::chunk(*b"MINE", place)),
                None,
            ),
            (
                "drawing.png",
                png[..find(&png, b"Title") + 9].to_vec(),
                None,
            ),
            (
                "moving.png",
                moving_png[..find(&moving_png, b"fdAT") + 60].to_vec(),
                Some(false),
            ),
            // A part that is said to be longer than all there is.
            (
                "still.webp",
                {
                    let mut webp = webp.clone();
                    let at = find(&webp, b"XMP ") + 4;
                    webp[at..at + 4].copy_from_slice(&[0xFF, 0xFF, 0xFF, 0x0F]);
                    webp
                },
                None,
            ),
            (
                "moving.webp",
                {
                    let mut webp = moving_webp.clone();
                    let at = find(&webp, b"junk") + 4;
                    webp[at] = 200;
                    webp
                },
                Some(false),
            ),
            // One that breaks off within its last frame.
            (
                "moving.gif",
                gif[..find(&gif, &[&[0x21, 0xFE, 12][..], place].concat()) - 9].to_vec(),
                Some(false),
            ),
        ];
        for (n, (name, bytes, goes)) in broken.into_iter().enumerate() {
            assert!(samples::says_more(&bytes), "{n} {name}");
            for (way, up) in every_way(name, &bytes) {
                eprintln!("{n} {name}, {way}: {}", up.as_ref().map_or(0, Vec::len));
                assert!(
                    up.as_ref().is_none_or(|up| !samples::says_more(up)),
                    "{n} {name}, {way}"
                );
                // (Beside a pack's name it need not move.)
                if let Some(goes) = goes
                    && way != "for a pack's name"
                {
                    assert_eq!(up.is_some(), goes, "{n} {name}, {way}");
                }
            }
        }
    }

    /// A file that breaks off anywhere, or in which any byte is another, stops nothing; and what
    /// there is of one that breaks off says no more than a whole one.
    #[test]
    fn no_broken_file_says_more_or_stops_the_app() {
        for (name, whole) in samples::all() {
            let kind = image::guess_format(&whole).unwrap();
            for length in 0..whole.len() {
                let up = Picture::new(kind, &whole[..length], 48, 32);
                let clean = up.is_none_or(|up| !samples::says_more(&up.bytes));
                assert!(clean, "{name}: {length}");
            }
            let mut other = whole;
            for at in 0..other.len() {
                for byte in [0, 0x7F, 0xFF] {
                    let was = std::mem::replace(&mut other[at], byte);
                    let _ = Picture::new(kind, &other, 48, 32);
                    other[at] = was;
                }
            }
        }
    }

    /// The files that the apps' own cleaning is tested with come out as clean here.
    #[test]
    fn the_apps_samples_come_out_as_they_do_in_the_apps() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/metadata");
        let read = |name: &str| std::fs::read(Path::new(folder).join(name)).unwrap();
        let expected: Value = serde_json::from_slice(&read("expected.json")).unwrap();
        let mut seen = 0;
        for (name, said) in expected.as_object().unwrap() {
            let kind = said["mime"].as_str().unwrap();
            // (What becomes of the damaged ones: `by_hand.rs`.)
            if !["image/png", "image/jpeg", "image/gif", "image/webp"].contains(&kind)
                || said["damaged"] == true
            {
                continue;
            }
            seen += 1;
            let bytes = read(name);
            for (way, up) in every_way(name, &bytes) {
                let up = up.unwrap_or_else(|| panic!("{name}, {way}: refused"));
                let words = |list: &str| said[list].as_array().unwrap().clone();
                let has = |word: &Value| {
                    let word: Vec<u8> = word
                        .as_str()
                        .unwrap()
                        .chars()
                        .map(|c| u8::try_from(c).unwrap())
                        .collect();
                    up.windows(word.len()).any(|part| part == word)
                };
                for gone in words("forbidden") {
                    assert!(!has(&gone), "{name}, {way}: {gone}");
                }
                // (A turned one is turned here, so that it needs no note.)
                for kept in words("kept") {
                    let note = kept == "Exif\0\0";
                    assert_eq!(has(&kept), !note, "{name}, {way}: {kept}");
                }
                let picture = &samples::frames(&up)[0].0;
                assert_eq!(
                    json!(picture.dimensions()),
                    json!([said["width"], said["height"]])
                );
                assert_eq!(json!(samples::frames(&up).len()), said["frames"], "{name}");
            }
        }
        assert_eq!(seen, 9);
    }

    #[test]
    fn a_file_must_be_a_real_image_in_a_visible_directory() {
        let bytes = archive(&[
            ("../away.png", PNG),
            ("/absolute.png", PNG),
            ("hidden/../away.png", PNG),
            (r"C:\system\hidden.png", PNG),
            ("__MACOSX/icon.png", PNG),
            ("emoji/.hidden.png", PNG),
            (".meta/image.png", PNG),
            ("fake.png", b"no"),
            ("broken.png", &PNG[..32]),
            ("too-big.png", &vec![0; MIB + 1]),
            ("left/my cat.png", PNG),
            ("right/MY_cat.png", PNG),
            ("./+1.png", PNG),
        ]);
        let (images, skipped) = unpack(&bytes, HashSet::new()).unwrap();
        assert_eq!(
            images.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            ["my_cat", "MY_cat_2", "plus_one"]
        );
        assert_eq!(skipped, 10);
    }

    #[test]
    fn a_number_fits_even_at_the_name_limit() {
        let mut used = HashSet::new();
        let name = "a".repeat(NAME_AT_MOST);
        assert_eq!(unique_name(name.clone(), &mut used), name);
        assert_eq!(
            unique_name(name, &mut used),
            format!("{}_2", "a".repeat(NAME_AT_MOST - 2))
        );
    }

    #[test]
    fn invalid_or_excessive_archives_are_rejected_as_a_whole() {
        assert!(unpack(b"not a zip", HashSet::new()).is_err());
        assert!(unpack(&vec![0; MAX_ARCHIVE + 1], HashSet::new()).is_err());
        assert!(picture(PNG, &mut 1).is_err());
        let names = (0..=MAX_ENTRIES)
            .map(|i| format!("{i}.png"))
            .collect::<Vec<_>>();
        let files = names
            .iter()
            .map(|n| (n.as_str(), &[][..]))
            .collect::<Vec<_>>();
        assert!(unpack(&archive(&files), HashSet::new()).is_err());
    }

    #[test]
    fn large_imports_split_on_count_and_serialised_size() {
        for length in [20, 350] {
            let uploaded = (0..351)
                .map(|i| {
                    (
                        format!("e{i}"),
                        json!({"url": format!("mxc://x/{}", "a".repeat(length))}),
                    )
                })
                .collect();
            let parts = packs("Animals", None, PackUse::Emoji, uploaded).unwrap();
            assert_eq!(parts.len(), if length == 20 { 2 } else { 3 });
            assert_eq!(parts[0]["pack"]["display_name"], "Animals");
            assert_eq!(parts[1]["pack"]["display_name"], "Animals (2)");
            assert_eq!(
                parts
                    .iter()
                    .map(|p| p["images"].as_object().unwrap().len())
                    .sum::<usize>(),
                351
            );
            for part in parts {
                assert!(part.to_string().len() < 60 * 1024);
                assert_eq!(part["pack"]["usage"], json!(["emoticon"]));
            }
        }
    }

    fn selected(name: &str, bytes: &[u8]) -> EmojiFile {
        EmojiFile {
            name: name.to_owned(),
            bytes: bytes.to_vec(),
        }
    }

    #[test]
    fn selected_files_agree_with_a_zip_of_the_same_pictures() {
        let files: &[(&str, &[u8])] = &[
            ("../away.png", PNG),
            ("/root.png", PNG),
            (r"C:\system\hidden.png", PNG),
            (".cache/icon.png", PNG),
            ("emoji/.hidden.png", PNG),
            ("__MACOSX/icon.png", PNG),
            ("broken.png", &PNG[..32]),
            ("left/my cat.png", PNG),
            ("right/MY_cat.png", PNG),
            ("./+1.png", PNG),
        ];
        let used = HashSet::from(["my_cat".to_owned()]);
        let (expected, omitted) = unpack(&archive(files), used.clone()).unwrap();
        let loose = files
            .iter()
            .map(|&(name, data)| selected(name, data))
            .collect();
        let (images, skipped) = selected_files(loose, used).unwrap();
        assert_eq!((skipped, omitted), (7, 7));
        assert_eq!(
            images.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            ["my_cat_2", "MY_cat_3", "plus_one"]
        );
        assert_eq!(images.len(), expected.len());
        for (image, entry) in images.iter().zip(expected) {
            assert_eq!(image.name, entry.name);
            assert_eq!(image.bytes, entry.bytes);
            assert_eq!(image.mime, entry.mime);
            assert_eq!((image.width, image.height), (entry.width, entry.height));
        }
    }

    #[test]
    fn selected_files_keep_duplicate_filenames_in_order_and_ignore_manifests() {
        let (original, _) = unpack(ZIP, HashSet::new()).unwrap();
        let gif = &original[1].bytes;
        let files = vec![
            selected("pack.json", br#"{"files":{"first":"Cat.png"}}"#),
            selected("Cat.png", PNG),
            selected("Cat.png", gif),
            selected("cat.gif", PNG),
            selected(
                "meta.json",
                br#"{"emojis":[{"fileName":"cat.gif","downloaded":true,"emoji":{"name":"last"}}]}"#,
            ),
        ];
        let used = HashSet::from(["cat".to_owned(), "cat_2".to_owned()]);
        let (images, skipped) = selected_files(files, used).unwrap();
        assert_eq!(skipped, 2);
        assert_eq!(
            images.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            ["Cat_3", "Cat_4", "cat_5"]
        );
        assert_eq!(images[0].bytes, PNG);
        assert_eq!(&images[1].bytes, gif);
        assert_eq!(images[1].mime, "image/gif");
        assert_eq!(images[2].bytes, PNG);
        assert_eq!(images[2].mime, "image/png");
    }

    #[test]
    fn selected_files_limit_the_selection_and_the_number_of_pictures_separately() {
        let (original, _) = unpack(ZIP, HashSet::new()).unwrap();
        let pictures = |count| {
            (0..count)
                .map(|n| selected(&format!("cat{n}.gif"), &original[1].bytes))
                .collect::<Vec<_>>()
        };
        assert!(selected_files(Vec::new(), HashSet::new()).is_err());
        let (one, skipped) = selected_files(pictures(1), HashSet::new()).unwrap();
        assert_eq!((one.len(), skipped), (1, 0));
        assert!(selected_files(pictures(MAX_IMAGES + 1), HashSet::new()).is_err());
        let invalid = selected("notes.txt", b"no picture");
        let mut files = pictures(MAX_IMAGES);
        files.resize(MAX_ENTRIES, invalid.clone());
        let (images, skipped) = selected_files(files, HashSet::new()).unwrap();
        assert_eq!(images.len(), MAX_IMAGES);
        assert_eq!(skipped, u32::try_from(MAX_ENTRIES - MAX_IMAGES).unwrap());
        let mut extra = vec![invalid; MAX_ENTRIES];
        extra.push(selected("cat.png", PNG));
        assert!(selected_files(extra, HashSet::new()).is_err());
    }

    #[test]
    fn selected_files_count_even_skipped_data_towards_the_byte_limit() {
        let files = |limit: usize| {
            let mut large = selected("cat.png", PNG);
            large.bytes.resize(MIB + 1, 0);
            let invalid = EmojiFile {
                name: ".ignored".to_owned(),
                bytes: vec![0; limit - large.bytes.len() - PNG.len()],
            };
            vec![large, selected("cat.png", PNG), invalid]
        };
        let (images, skipped) = selected_files(files(MAX_ARCHIVE), HashSet::new()).unwrap();
        assert_eq!((images.len(), skipped), (1, 2));
        assert_eq!(images[0].name, "cat");
        assert_eq!(images[0].bytes, PNG);
        assert!(selected_files(files(MAX_ARCHIVE + 1), HashSet::new()).is_err());
    }
}
