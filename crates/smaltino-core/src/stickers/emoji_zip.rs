//! Import a ZIP of custom emoji, e.g. from Slack. Nothing is extracted to disk.
//! Keep the uploaded bytes intact (in particular, preserve animation).
use std::{
    collections::HashSet,
    io::{Cursor, Read},
    path::Path,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use futures_util::{StreamExt, TryStreamExt, stream};
use image::{ImageFormat, ImageReader, Limits};
use matrix_sdk::{RoomState, ruma::TransactionId};
use serde::Serialize;
use serde_json::{Map, Value, json};
use zip::ZipArchive;

use super::{EMOTICON, NAME_AT_MOST, PACK, pack_name};
use crate::{App, Error, Result};

const MIB: usize = 1024 * 1024;
const MAX_ARCHIVE: usize = 16 * MIB;
const MAX_ENTRIES: usize = 2048;
const MAX_IMAGES: usize = 1000;
const MAX_SIDE: u32 = 1024;

/// A picture shown before importing. Its name is how it will be written in the room.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct EmojiZipImage {
    pub name: String,
    pub mime: String,
    pub base64: String,
}

/// The usable pictures in archive order and how many files were left out.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct EmojiZipPreview {
    pub images: Vec<EmojiZipImage>,
    pub skipped: u32,
}

struct Picture {
    name: String,
    mime: &'static str,
    bytes: Vec<u8>,
    width: u32,
    height: u32,
}

fn unique_name(base: String, used: &mut HashSet<String>) -> String {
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

fn picture(bytes: &[u8], pixels_left: &mut u64) -> Result<Option<(&'static str, u32, u32)>> {
    let Ok(format @ (ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif | ImageFormat::WebP)) =
        image::guess_format(bytes)
    else {
        return Ok(None);
    };
    let reader = || ImageReader::with_format(Cursor::new(bytes), format);
    let Ok((width @ 1..=MAX_SIDE, height @ 1..=MAX_SIDE)) = reader().into_dimensions() else {
        return Ok(None);
    };
    *pixels_left = pixels_left
        .checked_sub(u64::from(width) * u64::from(height))
        .ok_or(Error::BadEmojiZip)?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(16 * MIB as u64);
    let mut decoder = reader();
    decoder.limits(limits);
    if decoder.decode().is_err() {
        return Ok(None);
    }
    Ok(Some((format.to_mime_type(), width, height)))
}

fn unpack(bytes: &[u8], mut used: HashSet<String>) -> Result<(Vec<Picture>, u32)> {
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
    let mut pixels_left = 24 * MIB as u64;
    for index in 0..zip.len() {
        let raw = zip.by_index_raw(index).map_err(|_| Error::BadEmojiZip)?;
        if raw.is_dir() {
            continue;
        }
        files += 1;
        if !raw.is_file() || raw.encrypted() || raw.size() > MIB as u64 {
            continue;
        }
        let Some(base) = raw.name().ok().and_then(|path| shortcode(&path)) else {
            continue;
        };
        let size = raw.size();
        drop(raw);
        let Ok(file) = zip.by_index(index) else {
            continue;
        };
        // Account even for bad files, and never rely on the uncompressed size in a ZIP header.
        let mut data = Vec::new();
        let result = file.take(size + 1).read_to_end(&mut data);
        bytes_left = bytes_left
            .checked_sub(data.len())
            .ok_or(Error::BadEmojiZip)?;
        if result.is_err() || data.len() as u64 != size {
            continue;
        }
        let Some((mime, width, height)) = picture(&data, &mut pixels_left)? else {
            continue;
        };
        if images.len() == MAX_IMAGES {
            return Err(Error::BadEmojiZip);
        }
        images.push(Picture {
            name: unique_name(base, &mut used),
            mime,
            bytes: data,
            width,
            height,
        });
    }
    let skipped = files - images.len();
    Ok((
        images,
        u32::try_from(skipped).map_err(|_| Error::BadEmojiZip)?,
    ))
}

// Leave room for the pack name, the homeserver's event envelope and signatures.
fn packs(title: &str, uploaded: Vec<(String, Value)>) -> Result<Vec<Value>> {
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
        result.push(json!({"pack":{"display_name":name, "usage":[EMOTICON]}, "images":images}));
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
    async fn read_emoji_zip(&self, room_id: &str, bytes: &[u8]) -> Result<(Vec<Picture>, u32)> {
        let room = self.room(room_id)?;
        if room.state() != RoomState::Joined {
            return Err(Error::CannotAddEmoji);
        }
        let (packs, may_change) = self.packs().with_permissions(room_id, EMOTICON).await?;
        if !may_change {
            return Err(Error::CannotAddEmoji);
        }
        let used = packs
            .into_iter()
            .flat_map(|pack| pack.images)
            .map(|image| image.name.to_ascii_lowercase())
            .collect();
        unpack(bytes, used)
    }

    /// Check names against the room and the user's other packs without uploading anything.
    pub async fn preview_emoji_zip(&self, room_id: &str, bytes: &[u8]) -> Result<EmojiZipPreview> {
        let (pictures, skipped) = self.read_emoji_zip(room_id, bytes).await?;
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
        let title = title.trim();
        if title.is_empty() || title.chars().count() > 80 || names.is_empty() {
            return Err(Error::EmojiPreviewChanged);
        }
        let (pictures, _) = self.read_emoji_zip(room_id, bytes).await?;
        if !pictures.iter().map(|p| &p.name).eq(names) {
            return Err(Error::EmojiPreviewChanged);
        }
        let uploaded = stream::iter(pictures)
            .map(|p| async move {
                let size = p.bytes.len();
                let url = self.upload_for_pack(p.mime, p.bytes).await?;
                let value = json!({"url":url, "info": {
                    "mimetype":p.mime, "w":p.width, "h":p.height, "size":size,
                }});
                Ok::<_, Error>((p.name, value))
            })
            .buffered(4)
            .try_collect::<Vec<_>>()
            .await?;
        let room = self.room(room_id)?;
        for content in packs(title, uploaded)? {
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
    use super::*;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    const ZIP: &[u8] = include_bytes!("../../../../tests/fixtures/emoji.zip");
    const PNG: &[u8] = include_bytes!("../../../../tests/fixtures/picture.png");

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
            let parts = packs("Animals", uploaded).unwrap();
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
}
