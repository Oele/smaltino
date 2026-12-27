//! A picture that a user puts into a pack by hand, has stand for one, or sends with a message.
//! What goes is made of it here, so that it is the same from every app.
//!
//! Everyone in a pack's room fetches its pictures whole, and not every app can show every kind.
//!
//! Within what one emoji of an import may be (`emoji_zip.rs`) it goes as it is, but for what
//! else its file says (`picture.rs`). A larger one that stands still is made smaller; one that
//! moves is never made to stand still, and has a limit of its own, which holds for the ZIP of a
//! pack too. What is none of PNG, JPEG, GIF and WebP is refused.
//!
//! In a message a picture goes as it is, however large, but for what else its file says
//! ([`picture_for_message`]). Where that cannot be told from the picture, as the file is not
//! made as its kind should be, what can be seen of it is written anew, or it does not go.

use std::io::Cursor;

use image::{
    ColorType, DynamicImage, ImageDecoder, ImageEncoder, ImageError, ImageFormat, ImageReader,
    ImageResult, Limits,
    codecs::{jpeg::JpegEncoder, png::PngEncoder, webp::WebPDecoder},
    metadata::Orientation,
};
use serde::Serialize;

use super::{
    emoji_zip::{MAX_ARCHIVE, MAX_SIDE, MIB, size_of_one},
    picture::{Picture, blocks_end, clean, colours, png_moves, png_turned, turned, whole_frames},
};
use crate::{Error, Result};

/// The longer side of a picture that is made smaller, in pixels.
const SIDE: u32 = 512;
/// The quality of a JPEG that is made here, as of one that an app makes for a message: smaller,
/// or at its own size.
const QUALITY: u8 = 88;
const FULL_QUALITY: u8 = 92;

/// How large one may be to be made smaller.
const MAX_STILL_SIDE: u32 = 10_000;
/// (And to be written anew at its own size: a photo of 48 megapixels takes 140 MiB. A JPEG has at
/// most 65,535 pixels on a side.)
const MAX_STILL_MEMORY: u64 = 160 * MIB as u64;

/// How large one that moves may be. (Those of Giphy's that go with a message are a megabyte or
/// two. An app draws every frame of it at its whole size.)
pub(super) const MAX_MOVING: usize = 4 * MIB;
pub(super) const MAX_MOVING_SIDE: u32 = 2048;
/// For reading one frame of it: twice what the largest takes (a PNG has up to eight bytes for
/// each pixel).
pub(super) const MAX_MOVING_MEMORY: u64 = 64 * MIB as u64;

/// A colour profile goes along with a picture made smaller, unless it is larger than this.
const MAX_PROFILE: usize = 64 * 1024;

/// Why a picture is not taken into a pack, or does not go with a message
/// ([`Error::PictureRefused`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotTaken {
    /// None of the kinds that every app can show.
    Kind,
    /// One of them, and it cannot be read.
    Unread,
    TooLarge,
    /// It moves, and is over the limit for that.
    MovesTooLarge,
    /// For a message: its file is not made as it should be, so that what else it says cannot be
    /// left out, and the picture cannot be written anew either.
    Damaged,
}

impl Error {
    /// A refusal of a picture, said of the file it was chosen as, where that has a name the user
    /// knows: with its ending, and not as it was to be called in the pack. Of one from a library
    /// that gives no names, it says "This picture". Any other error stays as it is.
    #[must_use]
    pub fn of_file(self, file: Option<String>) -> Self {
        match self {
            Self::PictureRefused(_, why) => {
                Self::PictureRefused(file.filter(|name| !name.trim().is_empty()), why)
            }
            other => other,
        }
    }
}

/// What goes up of a picture for a pack.
pub(super) fn for_pack(bytes: &[u8]) -> Result<Picture> {
    prepared(bytes, true).map_err(|why| Error::PictureRefused(None, why))
}

/// What goes up of a picture that is to stand for a pack: small beside the pack's name, where a
/// larger one that moves may as well stand still.
pub(super) fn face(bytes: &[u8]) -> Result<Picture> {
    prepared(bytes, false).map_err(|why| Error::PictureRefused(None, why))
}

/// What goes of a picture in a message ([`picture_for_message`]).
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PictureForMessage {
    /// None of PNG, JPEG, GIF and WebP: what else its file says is the app's to leave out.
    Other,
    /// The picture as it was, and nothing else that its file said. One that is to be turned
    /// says so still.
    AsItWas {
        #[serde(with = "serde_bytes")]
        #[cfg_attr(feature = "ts", ts(type = "Uint8Array"))]
        bytes: Vec<u8>,
    },
    /// Its file was not made as it should be: what can be seen of it, upright, in a new one.
    Anew {
        #[serde(with = "serde_bytes")]
        #[cfg_attr(feature = "ts", ts(type = "Uint8Array"))]
        bytes: Vec<u8>,
        /// `image/jpeg`, or `image/png` where it can have clear parts.
        mime: String,
        /// In pixels, as those of the picture it was made of.
        width: u32,
        height: u32,
    },
}

/// What goes of a picture in a message, or as someone's or a room's own: all of the picture,
/// and nothing else that its `file` says. Refused where the two cannot be told apart
/// ([`NotTaken::Damaged`]), in words that name the file by its `name`: that is never sent as it
/// is. A picture is not made smaller here, nor refused for its size, unless it is to be written
/// anew and is too large to be read for it. Takes as long as that takes: up to some seconds.
pub fn picture_for_message(file: &[u8], name: Option<String>) -> Result<PictureForMessage> {
    // (Something after the first two bytes of a JPEG does not keep an app from showing it.)
    let format = match image::guess_format(file) {
        _ if file.starts_with(&[0xFF, 0xD8]) => ImageFormat::Jpeg,
        Ok(format @ (ImageFormat::Png | ImageFormat::Gif | ImageFormat::WebP)) => format,
        _ => return Ok(PictureForMessage::Other),
    };
    let whole = clean(format, file).or_else(|| {
        // A GIF that breaks off goes up to there.
        let frames = (format == ImageFormat::Gif).then(|| whole_frames(file));
        clean(format, frames.flatten()?)
    });
    if let Some(whole) = whole {
        return Ok(PictureForMessage::AsItWas { bytes: whole.bytes });
    }
    let how = Anew {
        side: u32::MAX,
        quality: FULL_QUALITY,
        read: limits(u16::MAX.into(), MAX_STILL_MEMORY),
        as_far_as_it_goes: true,
    };
    let made = if moves(file, format) {
        None
    } else {
        made_anew(file, format, how).ok()
    };
    let Some(made) = made else {
        return Err(Error::PictureRefused(None, NotTaken::Damaged).of_file(name));
    };
    Ok(PictureForMessage::Anew {
        bytes: made.bytes,
        mime: made.mime.to_owned(),
        width: made.width,
        height: made.height,
    })
}

fn prepared(bytes: &[u8], keep_moving: bool) -> std::result::Result<Picture, NotTaken> {
    let Ok(format @ (ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif | ImageFormat::WebP)) =
        image::guess_format(bytes)
    else {
        return Err(NotTaken::Kind);
    };
    // How large it may be goes for what is left of its file.
    let left = (bytes.len() <= MAX_ARCHIVE).then(|| clean(format, bytes));
    let left = left.flatten().map(|left| left.bytes);
    let bytes = left.as_deref().unwrap_or(bytes);
    let within = size_of_one(bytes);
    if let Some((width, height)) = within
        && let Some(picture) = as_seen(format, bytes, width, height)
    {
        return Ok(picture);
    }
    if keep_moving && moves(bytes, format) {
        let limits = limits(MAX_MOVING_SIDE, MAX_MOVING_MEMORY);
        if bytes.len() > MAX_MOVING {
            return Err(NotTaken::MovesTooLarge);
        }
        let first = reader(bytes, format, limits)
            .decode()
            .map_err(|e| match why(&e) {
                NotTaken::TooLarge => NotTaken::MovesTooLarge,
                why => why,
            })?;
        let (width, height) = (first.width(), first.height());
        return Picture::new(format, bytes, width, height).ok_or(NotTaken::Unread);
    }
    if bytes.len() > MAX_ARCHIVE {
        return Err(NotTaken::TooLarge);
    }
    written_anew(bytes, format, SIDE).map_err(|e| why(&e))
}

/// The picture of a file that is within what goes as it is, to be seen everywhere as it is meant,
/// and without what else its file says ([`Picture`]). One that stands still is written anew, at
/// its own size, where it is to be turned, as not every app reads that note, and where its file
/// is not made as it should be. One that moves cannot be: none, if its file cannot be followed.
pub(super) fn as_seen(
    format: ImageFormat,
    bytes: &[u8],
    width: u32,
    height: u32,
) -> Option<Picture> {
    let moves = moves(bytes, format);
    if (moves || turn_of(bytes, format).is_none())
        && let Some(picture) = Picture::new(format, bytes, width, height)
    {
        return Some(picture);
    }
    if moves {
        return None;
    }
    written_anew(bytes, format, MAX_SIDE).ok()
}

/// A picture at most `side` pixels on its longer side, and small enough for a pack.
fn written_anew(bytes: &[u8], format: ImageFormat, mut side: u32) -> ImageResult<Picture> {
    loop {
        let how = Anew {
            side,
            quality: QUALITY,
            read: limits(MAX_STILL_SIDE, MAX_STILL_MEMORY),
            as_far_as_it_goes: false,
        };
        let made = made_anew(bytes, format, how)?;
        // (More only where no two pixels of a PNG are alike.)
        if made.bytes.len() <= MIB || side < SIDE {
            return Ok(made);
        }
        side /= 2;
    }
}

fn why(error: &ImageError) -> NotTaken {
    match error {
        ImageError::Limits(_) => NotTaken::TooLarge,
        _ => NotTaken::Unread,
    }
}

pub(super) fn limits(side: u32, memory: u64) -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(side);
    limits.max_image_height = Some(side);
    limits.max_alloc = Some(memory);
    limits
}

pub(super) fn reader(
    bytes: &[u8],
    format: ImageFormat,
    limits: Limits,
) -> ImageReader<Cursor<&[u8]>> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    reader
}

/// Which way the camera's note says that it is to be turned or mirrored, if it does.
fn turn_of(bytes: &[u8], format: ImageFormat) -> Option<Orientation> {
    if format == ImageFormat::Png {
        // (Read by the decoder only where it comes before the picture.)
        return png_turned(bytes);
    }
    let decoder = ImageReader::with_format(Cursor::new(bytes), format).into_decoder();
    turned(&decoder.ok()?.exif_metadata().ok()??)
}

/// Whether it has more than one frame. No frame is read for it.
pub(super) fn moves(bytes: &[u8], format: ImageFormat) -> bool {
    match format {
        ImageFormat::Png => png_moves(bytes),
        ImageFormat::WebP => {
            WebPDecoder::new(Cursor::new(bytes)).is_ok_and(|webp| webp.has_animation())
        }
        ImageFormat::Gif => has_two_frames(bytes).unwrap_or(false),
        _ => false,
    }
}

/// Whether a second frame begins in a GIF, by the blocks it is made of; none where it breaks
/// off before that, or is not made as one.
fn has_two_frames(gif: &[u8]) -> Option<bool> {
    let mut at = 13 + colours(*gif.get(10)?);
    let mut one = false;
    loop {
        match gif.get(at)? {
            // A frame: where it stands, its own colours, and how its pixels are written.
            0x2C if !one => {
                one = true;
                at += 11 + colours(*gif.get(at + 9)?);
            }
            0x2C => return Some(true),
            // Something said of the frames: how long one is shown, or a comment.
            0x21 => at += 2,
            _ => return Some(false),
        }
        at = blocks_end(gif, at)?;
    }
}

/// How a picture is written anew.
struct Anew {
    /// The most pixels it is to have on its longer side.
    side: u32,
    /// That of a JPEG.
    quality: u8,
    /// How large it may be to be read.
    read: Limits,
    /// Whether what there is of a file that breaks off will do.
    as_far_as_it_goes: bool,
}

/// The picture upright and no larger than it is to be: a PNG where it can have clear parts, and
/// a JPEG otherwise, without any of the camera's notes.
fn made_anew(bytes: &[u8], format: ImageFormat, how: Anew) -> ImageResult<Picture> {
    let (side, mut room) = (how.side, how.read);
    let mut decoder = reader(bytes, format, room.clone()).into_decoder()?;
    room.reserve(decoder.total_bytes())?;
    let turn = turn_of(bytes, format);
    // (An iPhone's photos have colours of their own: taken for those of any other picture, they
    // are paler. One for other colours than red, green and blue is of no use here.)
    let profile = decoder
        .icc_profile()
        .ok()
        .flatten()
        .filter(|profile| profile.len() <= MAX_PROFILE && profile.get(16..20) == Some(b"RGB "));
    let mut picture = if how.as_far_as_it_goes {
        DynamicImage::from_decoder(AsFarAsItGoes(decoder, format))?
    } else {
        DynamicImage::from_decoder(decoder)?
    };
    let clear = picture.color().has_alpha();
    picture = if clear {
        picture.into_rgba8().into()
    } else {
        picture.into_rgb8().into()
    };
    if picture.width().max(picture.height()) > side {
        weigh_by_alpha(&mut picture);
        picture = picture.thumbnail(side, side);
        unweigh(&mut picture);
    }
    if let Some(turn) = turn {
        picture.apply_orientation(turn);
    }
    let (width, height) = (picture.width(), picture.height());
    let mut made = Vec::new();
    let format = if clear {
        write(PngEncoder::new(&mut made), &picture, profile)?;
        ImageFormat::Png
    } else {
        let jpeg = JpegEncoder::new_with_quality(&mut made, how.quality);
        write(jpeg, &picture, profile)?;
        ImageFormat::Jpeg
    };
    // (What is written here can be followed.)
    Picture::new(format, &made, width, height).ok_or_else(|| {
        ImageError::IoError(std::io::Error::other("a picture that was just written"))
    })
}

/// Reads a PNG or a GIF that breaks off as far as it goes, line by line, as whoever shows it
/// does: the rest is black, or clear. (A JPEG is always read so, and a WebP cannot be.)
struct AsFarAsItGoes<D>(D, ImageFormat);

impl<D: ImageDecoder> ImageDecoder for AsFarAsItGoes<D> {
    fn dimensions(&self) -> (u32, u32) {
        self.0.dimensions()
    }

    fn color_type(&self) -> ColorType {
        self.0.color_type()
    }

    fn read_image(self, pixels: &mut [u8]) -> ImageResult<()> {
        let colour = self.0.color_type();
        // (Colours of two bytes are only put in order once all is read.)
        let in_lines = matches!(self.1, ImageFormat::Png | ImageFormat::Gif)
            && colour.bytes_per_pixel() == colour.channel_count();
        match self.0.read_image(pixels) {
            Err(_) if in_lines && pixels.iter().any(|byte| *byte != 0) => Ok(()),
            read => read,
        }
    }

    fn read_image_boxed(self: Box<Self>, pixels: &mut [u8]) -> ImageResult<()> {
        (*self).read_image(pixels)
    }
}

fn write(
    mut encoder: impl ImageEncoder,
    picture: &DynamicImage,
    profile: Option<Vec<u8>>,
) -> ImageResult<()> {
    if let Some(profile) = profile {
        // (Without it the picture is as good as its colours were before.)
        let _ = encoder.set_icc_profile(profile);
    }
    picture.write_with_encoder(encoder)
}

/// Has each pixel count for as much as it can be seen, before several are made one: a clear
/// one has a colour too, mostly black, which would stand around what is drawn as a dark edge.
fn weigh_by_alpha(picture: &mut DynamicImage) {
    if let DynamicImage::ImageRgba8(picture) = picture {
        for pixel in picture.pixels_mut() {
            let alpha = u16::from(pixel.0[3]);
            for colour in &mut pixel.0[..3] {
                *colour = part(u16::from(*colour) * alpha + 127, 255);
            }
        }
    }
}

fn unweigh(picture: &mut DynamicImage) {
    if let DynamicImage::ImageRgba8(picture) = picture {
        for pixel in picture.pixels_mut() {
            let alpha = u16::from(pixel.0[3]);
            for colour in &mut pixel.0[..3] {
                *colour = part(u16::from(*colour) * 255 + alpha / 2, alpha.max(1));
            }
        }
    }
}

fn part(of: u16, by: u16) -> u8 {
    u8::try_from(of / by).unwrap_or(u8::MAX)
}

#[cfg(test)]
mod tests {
    use image::{Delay, Frame, Rgb, Rgba, RgbaImage, codecs::gif::GifEncoder};

    use super::*;
    use crate::stickers::picture_samples as samples;

    const PNG: &[u8] = include_bytes!("../../../../tests/fixtures/picture.png");
    /// (Each of these 64 by 48.)
    const PHOTO: &[u8] = include_bytes!("../../../../tests/fixtures/metadata/exif.jpg");
    const TURNED: &[u8] = include_bytes!("../../../../tests/fixtures/metadata/turned.jpg");
    const STILL_WEBP: &[u8] = include_bytes!("../../../../tests/fixtures/metadata/still.webp");
    const MOVING_GIF: &[u8] = include_bytes!("../../../../tests/fixtures/metadata/comment.gif");
    const MOVING_WEBP: &[u8] = include_bytes!("../../../../tests/fixtures/metadata/moving.webp");
    const MOVING_PNG: &[u8] = include_bytes!("../../../../tests/fixtures/metadata/moving.png");
    const HEIC: &[u8] = include_bytes!("../../../../tests/fixtures/metadata/photo.heic");
    const AVIF: &[u8] = include_bytes!("../../../../tests/fixtures/metadata/photo.avif");
    const BMP: &[u8] = include_bytes!("../../../../tests/fixtures/metadata/linked.bmp");

    fn written(image: impl Into<DynamicImage>, format: ImageFormat) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        image.into().write_to(&mut bytes, format).unwrap();
        bytes.into_inner()
    }

    /// As large as is asked, and the same picture.
    fn padded(bytes: &[u8], length: usize) -> Vec<u8> {
        let mut bytes = bytes.to_vec();
        bytes.resize(length, 0);
        bytes
    }

    fn refused(picture: Result<Picture>) -> NotTaken {
        match picture.map(|picture| picture.bytes.len()) {
            Err(Error::PictureRefused(_, why)) => why,
            other => panic!("{other:?}"),
        }
    }

    /// Red on its left half and blue on the other, with a colour profile, and a camera's note
    /// that says to turn it a quarter to the right.
    fn turned_photo(profile: &[u8]) -> Vec<u8> {
        let photo = image::RgbImage::from_fn(3000, 2000, |x, _| {
            Rgb(if x < 1500 { [250, 0, 0] } else { [0, 0, 250] })
        });
        let mut jpeg = Vec::new();
        let mut encoder = JpegEncoder::new(&mut jpeg);
        encoder.set_icc_profile(profile.to_vec()).unwrap();
        encoder.encode_image(&photo).unwrap();
        let note = b"\xFF\xE1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        [&jpeg[..2], note, &jpeg[2..]].concat()
    }

    #[test]
    fn a_picture_that_may_be_an_emoji_goes_as_it_is() {
        for (bytes, mime) in [
            (PNG, "image/png"),
            (PHOTO, "image/jpeg"),
            (STILL_WEBP, "image/webp"),
            (MOVING_GIF, "image/gif"),
            (MOVING_WEBP, "image/webp"),
            (MOVING_PNG, "image/png"),
        ] {
            for picture in [for_pack(bytes).unwrap(), face(bytes).unwrap()] {
                assert_eq!(
                    (picture.mime, picture.width, picture.height),
                    (mime, 64, 48)
                );
                // Without what its file says besides it, if it says anything ([`Picture`]).
                let as_it_was = samples::frames(&picture.bytes) == samples::frames(bytes);
                assert!(as_it_was, "{mime}");
                let clean = for_pack(&picture.bytes).unwrap();
                assert!(clean.bytes == picture.bytes, "{mime}: not a byte changed");
                assert_eq!(picture.bytes == bytes, bytes == PNG, "{mime}");
            }
        }
    }

    #[test]
    fn a_photo_is_made_smaller_upright_and_keeps_its_colours() {
        let mut profile = vec![7; 500];
        profile[16..20].copy_from_slice(b"RGB ");
        let photo = turned_photo(&profile);
        for picture in [for_pack(&photo).unwrap(), face(&photo).unwrap()] {
            assert_eq!(
                (picture.mime, picture.width, picture.height),
                ("image/jpeg", 341, 512)
            );
            assert!(picture.bytes.len() < 100_000, "{}", picture.bytes.len());
            // Within what an emoji may be: it can be saved as a ZIP, and imported again.
            assert_eq!(size_of_one(&picture.bytes), Some((341, 512)));
            assert_eq!(turn_of(&picture.bytes, ImageFormat::Jpeg), None);
            let small = image::load_from_memory(&picture.bytes).unwrap().into_rgb8();
            let (top, foot) = (small.get_pixel(170, 60).0, small.get_pixel(170, 450).0);
            assert!(top[0] > 200 && top[2] < 50, "{top:?}");
            assert!(foot[2] > 200 && foot[0] < 50, "{foot:?}");
            let mut read =
                image::codecs::jpeg::JpegDecoder::new(Cursor::new(&picture.bytes)).unwrap();
            assert_eq!(read.icc_profile().unwrap().as_deref(), Some(&profile[..]));
        }
        // One for other colours does not go with those it was made of.
        profile[16..20].copy_from_slice(b"CMYK");
        let picture = for_pack(&turned_photo(&profile)).unwrap();
        let mut read = image::codecs::jpeg::JpegDecoder::new(Cursor::new(&picture.bytes)).unwrap();
        assert_eq!(read.icc_profile().unwrap(), None);
    }

    /// Not every app reads that note: a small one is put upright too, at its own size.
    #[test]
    fn a_small_photo_that_is_to_be_turned_is_turned() {
        let picture = for_pack(TURNED).unwrap();
        assert_eq!(
            (picture.mime, picture.width, picture.height),
            ("image/jpeg", 48, 64)
        );
        assert_eq!(turn_of(&picture.bytes, ImageFormat::Jpeg), None);
    }

    #[test]
    fn what_is_clear_stays_clear_without_an_edge_of_another_colour() {
        let drawing = RgbaImage::from_fn(1500, 1500, |x, _| {
            Rgba(if x < 751 {
                [0, 250, 0, 0]
            } else {
                [240, 60, 20, 255]
            })
        });
        for format in [ImageFormat::Png, ImageFormat::WebP] {
            let picture = for_pack(&written(drawing.clone(), format)).unwrap();
            assert_eq!(
                (picture.mime, picture.width, picture.height),
                ("image/png", 512, 512)
            );
            let small = image::load_from_memory(&picture.bytes)
                .unwrap()
                .into_rgba8();
            assert_eq!(small.get_pixel(9, 9).0[3], 0);
            assert_eq!(small.get_pixel(500, 9).0, [240, 60, 20, 255]);
            let edge: Vec<_> = small
                .pixels()
                .filter(|pixel| (1..255).contains(&pixel.0[3]))
                .collect();
            assert_ne!(edge.len(), 0);
            for pixel in edge {
                let off = [240, 60, 20]
                    .iter()
                    .zip(pixel.0)
                    .map(|(c, is)| is.abs_diff(*c));
                assert!(off.max() < Some(4), "{pixel:?}");
            }
        }
    }

    /// (A small picture in a large file: it is not blown up.)
    #[test]
    fn a_small_picture_in_a_large_file_keeps_its_size() {
        let picture = for_pack(&padded(PNG, 2 * MIB)).unwrap();
        assert_eq!((picture.width, picture.height), (64, 48));
        assert!(picture.bytes.len() < MIB);
    }

    #[test]
    fn one_that_moves_goes_as_it_is_or_not_at_all() {
        for (bytes, mime) in [
            (samples::gif(3), "image/gif"),
            (samples::webp(1, 3), "image/webp"),
            (samples::png(1, 3), "image/png"),
        ] {
            let large = samples::enlarged(&bytes, MAX_MOVING);
            let picture = for_pack(&large).unwrap();
            assert_eq!(
                (picture.mime, picture.width, picture.height),
                (mime, 48, 32)
            );
            assert!(picture.bytes == large, "{mime}: not a byte changed");
            let more = samples::enlarged(&bytes, MAX_MOVING + 2);
            let refusal = for_pack(&more);
            assert_eq!(refused(refusal), NotTaken::MovesTooLarge, "{mime}");
            // Beside a pack's name it need not move.
            let still = face(&large).unwrap();
            let format = image::guess_format(&still.bytes).unwrap();
            assert!(!moves(&still.bytes, format), "{mime}");
            assert_eq!((still.width, still.height), (48, 32));
        }
        // What does not go up does not count.
        let noted = padded(MOVING_GIF, MAX_MOVING + 1);
        assert!(for_pack(&noted).unwrap().bytes == for_pack(MOVING_GIF).unwrap().bytes);
        // A small file with vast frames, and one with frames that are only large.
        let gif = |side: u32, frames: usize| {
            let mut gif = Vec::new();
            let mut encoder = GifEncoder::new(&mut gif);
            for n in 0..frames {
                let colour = if n == 0 {
                    [250, 0, 0, 255]
                } else {
                    [0, 0, 250, 255]
                };
                let shown = RgbaImage::from_pixel(side, 24, Rgba(colour));
                let frame = Frame::from_parts(shown, 0, 0, Delay::from_numer_denom_ms(80, 1));
                encoder.encode_frame(frame).unwrap();
            }
            drop(encoder);
            gif
        };
        assert_eq!(refused(for_pack(&gif(2049, 2))), NotTaken::MovesTooLarge);
        let large = gif(2048, 2);
        assert!(for_pack(&large).unwrap().bytes == large);
        // A GIF that does not move is a picture like any other.
        let still = for_pack(&gif(2049, 1)).unwrap();
        assert_eq!((still.mime, still.width), ("image/png", SIDE));
    }

    #[test]
    fn what_other_apps_cannot_show_or_nobody_can_read_is_refused() {
        let svg: &[u8] = b"<svg xmlns='http://www.w3.org/2000/svg'/>";
        for other in [svg, HEIC, AVIF, BMP, b"%PDF-1.7", b""] {
            assert_eq!(refused(for_pack(other)), NotTaken::Kind);
            assert_eq!(refused(face(other)), NotTaken::Kind);
        }
        for broken in [&PNG[..PNG.len() / 2], &PHOTO[..40], &MOVING_GIF[..20]] {
            assert_eq!(refused(for_pack(broken)), NotTaken::Unread);
        }
        // A small file that says it is vast is not unfolded.
        let vast = written(DynamicImage::new_luma8(10_001, 8), ImageFormat::Png);
        for large in [vast, padded(PNG, MAX_ARCHIVE + 1)] {
            assert_eq!(refused(for_pack(&large)), NotTaken::TooLarge);
        }
    }

    /// What goes of a file in a message, where it goes as it was.
    fn as_it_was(file: &[u8]) -> Vec<u8> {
        match picture_for_message(file, None) {
            Ok(PictureForMessage::AsItWas { bytes }) => bytes,
            other => panic!("{other:?}"),
        }
    }

    /// The same, where its file is written anew.
    fn anew(file: &[u8]) -> (String, DynamicImage) {
        let Ok(PictureForMessage::Anew {
            bytes,
            mime,
            width,
            height,
        }) = picture_for_message(file, None)
        else {
            panic!("not written anew");
        };
        assert!(!samples::says_more(&bytes));
        // (It can be followed now.)
        assert!(as_it_was(&bytes) == bytes);
        let read = image::load_from_memory(&bytes).unwrap();
        assert_eq!((read.width(), read.height()), (width, height));
        (mime, read)
    }

    /// How far two pictures are apart at most, in any colour of any pixel.
    fn apart(one: &DynamicImage, other: &DynamicImage) -> u8 {
        let (one, other) = (one.to_rgb8(), other.to_rgb8());
        assert_eq!(one.dimensions(), other.dimensions());
        let both = one.as_raw().iter().zip(other.as_raw());
        both.map(|(a, b)| a.abs_diff(*b)).max().unwrap()
    }

    /// A photo whose colours change slowly, with a camera's notes that say to turn it so; and
    /// `between` two of its parts, after those.
    fn photo(turn: u8, between: &[u8]) -> Vec<u8> {
        let photo = image::RgbImage::from_fn(600, 400, |x, y| {
            Rgb([x * 255 / 600, y * 255 / 400, 90].map(|c| u8::try_from(c).unwrap()))
        });
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, 95)
            .encode_image(&photo)
            .unwrap();
        let notes = [&b"Exif\0\0"[..], &samples::exif(turn)].concat();
        let length = u16::try_from(notes.len() + 2).unwrap().to_be_bytes();
        // (After its beginning and what says which kind of JPEG it is.)
        let (head, rest) = jpeg.split_at(4 + usize::from(jpeg[5]));
        [head, &[0xFF, 0xE1], &length, &notes, between, rest].concat()
    }

    fn damaged(file: &[u8]) {
        let refusal = picture_for_message(file, Some("cup.gif".to_owned()));
        let said = match refusal {
            Err(e @ Error::PictureRefused(_, NotTaken::Damaged)) => e.to_string(),
            other => panic!("{other:?}"),
        };
        assert!(said.starts_with("cup.gif can't be sent: "), "{said}");
    }

    #[test]
    fn in_a_message_a_picture_goes_as_it_is_without_what_its_file_says_besides_it() {
        for (name, file) in samples::all() {
            let sent = as_it_was(&file);
            assert!(
                samples::says_more(&file) && !samples::says_more(&sent),
                "{name}"
            );
            assert_eq!(
                image::guess_format(&sent).unwrap(),
                image::guess_format(&file).unwrap()
            );
            assert!(samples::frames(&sent) == samples::frames(&file), "{name}");
            assert!(
                name.ends_with("gif") || samples::has_profile(&sent),
                "{name}"
            );
            assert!(as_it_was(&sent) == sent, "{name}: not a byte changed");
        }
        // However large: neither is it read for it, nor made smaller.
        let vast = written(DynamicImage::new_luma8(10_001, 8), ImageFormat::Png);
        assert!(as_it_was(&vast) == vast);
        for moving in [samples::gif(3), samples::webp(1, 3), samples::png(1, 3)] {
            let large = samples::enlarged(&moving, 2 * MAX_MOVING);
            assert!(as_it_was(&large) == large);
        }
    }

    /// Nothing is read for that: who shows it reads the note.
    #[test]
    fn in_a_message_a_picture_that_is_to_be_turned_says_so_and_no_more() {
        let files = [
            samples::jpeg(6),
            samples::png(6, 1),
            samples::png(6, 3),
            samples::png_turned_at_its_end(6),
            samples::webp(6, 1),
        ];
        for (n, file) in files.iter().enumerate() {
            let sent = as_it_was(file);
            assert!(
                samples::says_more(file) && !samples::says_more(&sent),
                "{n}"
            );
            assert_eq!(samples::turn(&sent), Orientation::Rotate90, "{n}");
            assert!(samples::frames(&sent) == samples::frames(file), "{n}");
        }
    }

    #[test]
    fn a_photo_whose_file_is_not_made_as_it_should_be_is_written_anew() {
        let whole = image::load_from_memory(&photo(1, b"")).unwrap();
        for (what, between) in [
            ("bytes that belong to nothing", &b"stray"[..]),
            ("a part that nobody knows", b"\xFF\xF5\0\x0ESECRET-PLACE"),
            ("a second beginning", b"\xFF\xD8\0\x04.."),
        ] {
            let file = photo(1, between);
            assert!(samples::says_more(&file));
            let (mime, sent) = anew(&file);
            assert_eq!(mime, "image/jpeg", "{what}");
            assert!(
                apart(&sent, &whole) < 12,
                "{what}: {}",
                apart(&sent, &whole)
            );
            // Upright, as nothing in it is noted any more.
            let (_, turned) = anew(&photo(6, between));
            assert!(apart(&turned, &whole.rotate90()) < 12, "{what}, turned");
        }
        // The same where the first part does not follow at once.
        let file = photo(1, b"");
        let (_, sent) = anew(&[&file[..2], b"stray", &file[2..]].concat());
        assert!(apart(&sent, &whole) < 12);
        // What holds nothing does no harm: the photo is not coded once more for it.
        for nothing in [b"\xFF\x01", b"\xFF\xD3"] {
            assert!(as_it_was(&photo(1, nothing)) == as_it_was(&photo(1, b"")));
        }
        // Its colours stay with it.
        let file = samples::jpeg(1);
        let length = usize::from(u16::from_be_bytes([file[4], file[5]]));
        let stray = [&file[..4 + length], b"stray", &file[4 + length..]].concat();
        let Ok(PictureForMessage::Anew { bytes, .. }) = picture_for_message(&stray, None) else {
            panic!("not written anew");
        };
        assert!(!samples::says_more(&bytes));
    }

    #[test]
    fn a_picture_that_breaks_off_goes_as_far_as_it_goes() {
        // A photo: what there is of it is not coded again.
        let file = photo(1, b"");
        let sent = as_it_was(&file[..file.len() / 2]);
        assert!(!samples::says_more(&sent) && sent.ends_with(&[0xFF, 0xD9]));
        assert_eq!(image::load_from_memory(&sent).unwrap().width(), 600);

        let shade = |x: u32, y: u32| [x, y, x * y].map(|c| u8::try_from(c % 250 + 1).unwrap());
        let opaque = image::RgbImage::from_fn(300, 200, |x, y| Rgb(shade(x / 4, y / 4)));
        let clear = RgbaImage::from_fn(300, 200, |x, y| {
            let [r, g, b] = shade(x, y);
            Rgba([r, g, b, if x < 100 { 60 } else { 255 }])
        });
        let noted = |png: Vec<u8>| {
            let note = samples::chunk(*b"tEXt", b"Author\0SECRET-PLACE");
            [&png[..33], &note, &png[33..]].concat()
        };
        // In what follows the picture: all of it is there, and stays as it was.
        let file = noted(written(clear.clone(), ImageFormat::Png));
        assert!(samples::says_more(&file));
        for cut in [1, 11, 13, 20] {
            let (mime, sent) = anew(&file[..file.len() - cut]);
            assert_eq!(mime, "image/png", "{cut}");
            assert!(sent.to_rgba8() == clear, "{cut}");
        }
        let (_, half) = anew(&file[..file.len() / 2]);
        let half = half.to_rgba8();
        assert_eq!(half.get_pixel(299, 60), clear.get_pixel(299, 60));
        assert_eq!(half.get_pixel(299, 199).0, [0; 4]);
        // Nothing in it is clear: a photo, say.
        let file = noted(written(opaque.clone(), ImageFormat::Png));
        let (mime, sent) = anew(&file[..file.len() - 20]);
        assert_eq!(mime, "image/jpeg");
        assert!(apart(&sent, &opaque.into()) < 60);

        // A GIF that moves keeps its whole frames, and one that does not what there is of it.
        let whole = samples::gif(3);
        let frames = samples::frames(&whole);
        // (Without the copy of all of it that follows its end.)
        let whole = &whole[..whole.len() / 2];
        let last = whole
            .windows(3)
            .rposition(|at| at == [0x21, 0xF9, 4])
            .unwrap()
            + 60;
        let sent = as_it_was(&whole[..last]);
        assert!(samples::says_more(&whole[..last]) && !samples::says_more(&sent));
        assert_eq!(samples::frames(&sent).len(), 2);
        assert!(frames.starts_with(&samples::frames(&sent)));
        let one = written(clear.clone(), ImageFormat::Gif);
        let (mime, sent) = anew(&one[..one.len() * 3 / 4]);
        assert_eq!(mime, "image/png");
        let shown = image::load_from_memory(&one).unwrap().into_rgba8();
        let sent = sent.into_rgba8();
        assert_eq!(sent.get_pixel(299, 40), shown.get_pixel(299, 40));
        assert_eq!(sent.get_pixel(299, 199).0, [0; 4]);
    }

    /// What stands in the blocks of a GIF's pixels after the last of those, and in its list of
    /// colours after the last that a pixel can have, is seen by nobody.
    #[test]
    fn nothing_goes_along_behind_the_pixels_of_a_gif() {
        let gif = as_it_was(&samples::gif(3));
        let shown = samples::frames(&gif);
        let last = gif
            .windows(3)
            .rposition(|at| at == [0x21, 0xF9, 4])
            .unwrap()
            + 8;
        let mut behind = gif.clone();
        let end = behind.len() - 2;
        behind.splice(end..end, *b"\x0CSECRET-PLACE");
        // (Its own colours are 256 now, of which only the first can be named.)
        let had = colours(gif[last + 9]);
        behind[last + 9] |= 7;
        let more = b"SECRET-PLACE".repeat(64);
        behind.splice(last + 10 + had..last + 10 + had, more[had..].to_vec());
        let same = |file: &[u8]| samples::frames(file) == shown;
        assert!(same(&behind));
        let sent = as_it_was(&behind);
        assert!(samples::says_more(&behind) && !samples::says_more(&sent));
        assert!(same(&sent));
    }

    #[test]
    fn what_moves_and_cannot_be_followed_is_not_sent() {
        for file in [samples::png(1, 3), samples::webp(1, 3)] {
            for cut in [file.len() / 4, file.len() / 3] {
                damaged(&file[..cut]);
            }
        }
        // How long a frame is shown, in a block of another size.
        let mut gif = as_it_was(&samples::gif(3));
        let at = gif.windows(3).position(|at| at == [0x21, 0xF9, 4]).unwrap();
        gif.splice(at + 2..at + 3, [5, 0]);
        damaged(&gif);
    }

    #[test]
    fn a_damaged_picture_that_cannot_be_written_anew_is_not_sent() {
        // Neither where nothing can be seen of it.
        let still = samples::webp(1, 1);
        for broken in [
            &PHOTO[..40],
            &PNG[..40],
            &MOVING_GIF[..20],
            &still[..still.len() / 3],
        ] {
            damaged(broken);
        }
        // Nor where it is, or says it is, too large to be read for it.
        let at = |file: &[u8]| file.windows(2).position(|at| at == [0xFF, 0xC0]).unwrap();
        let mut vast = photo(1, b"stray");
        let size = at(&vast) + 5;
        vast[size..size + 4].copy_from_slice(&[0xF0; 4]);
        damaged(&vast);
        // The same one goes where nothing is to be written.
        let mut vast = photo(1, b"");
        vast[size - 5..size - 1].copy_from_slice(&[0xF0; 4]);
        assert!(!samples::says_more(&as_it_was(&vast)));
    }

    #[test]
    fn the_app_looks_after_other_kinds_of_files() {
        for other in [HEIC, AVIF, BMP, b"<svg/>", b"%PDF-1.7", b""] {
            let left = picture_for_message(other, None).unwrap();
            assert_eq!(left, PictureForMessage::Other);
        }
    }

    /// The samples that the tests of the three apps send and strip (`tests/fixtures/metadata`).
    #[test]
    fn the_apps_samples_go_as_their_list_says() {
        let folder =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/metadata");
        let read = |name: &str| std::fs::read(folder.join(name)).unwrap();
        let expected: serde_json::Value = serde_json::from_slice(&read("expected.json")).unwrap();
        let mut seen = [0; 4];
        for (name, said) in expected.as_object().unwrap() {
            let file = read(name);
            let has = |bytes: &[u8], word: &serde_json::Value| {
                let word = word.as_str().unwrap().chars();
                let word: Vec<u8> = word.map(|c| u8::try_from(c).unwrap()).collect();
                bytes.windows(word.len()).any(|part| part == word)
            };
            let (way, sent) = match picture_for_message(&file, None) {
                Ok(PictureForMessage::Other) => {
                    seen[0] += 1;
                    let kind = said["mime"].as_str().unwrap();
                    assert!(
                        !["image/png", "image/jpeg", "image/gif", "image/webp"].contains(&kind)
                    );
                    continue;
                }
                Ok(PictureForMessage::AsItWas { bytes }) => {
                    if said["damaged"] != true {
                        assert!(samples::frames(&bytes) == samples::frames(&file), "{name}");
                    }
                    (1, bytes)
                }
                Ok(PictureForMessage::Anew { bytes, mime, .. }) => {
                    assert_eq!(said["anew"], mime.as_str(), "{name}");
                    (2, bytes)
                }
                Err(_) => {
                    assert_eq!(said["refused"], true, "{name}");
                    seen[3] += 1;
                    continue;
                }
            };
            seen[way] += 1;
            assert_eq!(way == 2, said["anew"].is_string(), "{name}");
            for gone in said["forbidden"].as_array().unwrap() {
                assert!(!has(&sent, gone), "{name}: {gone}");
            }
            for kept in said["kept"].as_array().unwrap() {
                assert!(has(&sent, kept), "{name}: {kept}");
            }
            let frames = samples::frames(&sent);
            assert_eq!(said["frames"], frames.len(), "{name}");
            assert_eq!(
                samples::turn(&sent) == Orientation::Rotate90,
                said["orientation"] == 6,
                "{name}"
            );
            let mut picture = DynamicImage::from(frames[0].0.clone());
            picture.apply_orientation(samples::turn(&sent));
            let sides = [picture.width(), picture.height()].map(|side| Some(side.into()));
            let size = [said["width"].as_u64(), said["height"].as_u64()];
            assert_eq!(sides, size, "{name}");
        }
        assert_eq!(
            seen,
            [14, 10, 4, 1],
            "other files, as they were, anew, refused"
        );
    }

    /// Whatever breaks off or is wrong in a file: what goes says no more than its picture.
    #[test]
    fn no_damaged_file_says_more_in_a_message() {
        let says_more = |file: &[u8]| match picture_for_message(file, None) {
            Ok(PictureForMessage::AsItWas { bytes } | PictureForMessage::Anew { bytes, .. }) => {
                samples::says_more(&bytes)
            }
            Ok(PictureForMessage::Other) => samples::says_more(file),
            Err(_) => false,
        };
        let mut wrong = Vec::new();
        for (name, whole) in samples::all() {
            for length in (0..whole.len()).step_by(7) {
                if says_more(&whole[..length]) {
                    wrong.push(format!("{name}: {length}"));
                }
            }
            let mut other = whole;
            // (From what says which kind of file it is on.)
            for at in 12..other.len() {
                for byte in [0, 0x7F, 0xFF] {
                    let was = std::mem::replace(&mut other[at], byte);
                    if says_more(&other) {
                        wrong.push(format!("{name}: {byte} at {at}"));
                    }
                    other[at] = was;
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    /// The user is told of the file they chose, as they know it.
    #[test]
    fn a_refusal_names_the_file_with_its_ending_and_makes_up_no_name() {
        let refusal = || for_pack(b"<svg/>").err().unwrap();
        let said = |file: Option<&str>| refusal().of_file(file.map(str::to_owned)).to_string();
        assert!(said(Some("cup.svg")).starts_with("cup.svg cannot be shown by every app."));
        for unnamed in [None, Some(""), Some(" ")] {
            assert!(said(unnamed).starts_with("This picture cannot be shown by every app."));
        }
        let of_a_pack = face(b"<svg/>").err().unwrap().to_string();
        assert!(
            of_a_pack.starts_with("This picture cannot be shown"),
            "{of_a_pack}"
        );
        // Whatever is wrong with it.
        for why in [
            NotTaken::Damaged,
            NotTaken::Unread,
            NotTaken::TooLarge,
            NotTaken::MovesTooLarge,
        ] {
            let refusal = Error::PictureRefused(None, why);
            assert!(refusal.to_string().starts_with("This picture "));
            let named = refusal.of_file(Some("cup.gif".to_owned())).to_string();
            assert!(named.starts_with("cup.gif "), "{named}");
        }
        // Another error is not the picture's.
        let other = Error::NoSuchPack.of_file(Some("cup.svg".to_owned()));
        assert_eq!(other.to_string(), Error::NoSuchPack.to_string());
    }
}
