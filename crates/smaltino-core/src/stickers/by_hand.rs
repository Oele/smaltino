//! A picture that a user puts into a pack by hand, or has stand for one. What goes up is made
//! of it here, so that it is the same from every app: everyone in the pack's room fetches it
//! whole, and not every app can show every kind.
//!
//! Within what one emoji of an import may be (`emoji_zip.rs`) it goes as it is, but for what
//! else its file says (`picture.rs`). A larger one that stands still is made smaller; one that
//! moves is never made to stand still, and has a limit of its own, which holds for the ZIP of a
//! pack too. What is none of PNG, JPEG, GIF and WebP is refused.

use std::io::Cursor;

use image::{
    DynamicImage, ImageDecoder, ImageEncoder, ImageError, ImageFormat, ImageReader, ImageResult,
    Limits,
    codecs::{
        jpeg::JpegEncoder,
        png::{PngDecoder, PngEncoder},
        webp::WebPDecoder,
    },
    metadata::Orientation,
};

use super::{
    emoji_zip::{MAX_ARCHIVE, MAX_MEMORY, MAX_SIDE, MIB, size_of_one},
    picture::{Picture, blocks_end, colours, png_turned, turned},
};
use crate::{Error, Result};

/// The longer side of a picture that is made smaller, in pixels.
const SIDE: u32 = 512;
/// The quality of a JPEG that is made here, as of one that an app makes for a message.
const QUALITY: u8 = 88;

/// How large one may be to be made smaller.
const MAX_STILL_SIDE: u32 = 10_000;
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

/// Why a picture is not taken into a pack ([`Error::PictureRefused`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotTaken {
    /// None of the kinds that every app can show.
    Kind,
    /// One of them, and it cannot be read.
    Unread,
    TooLarge,
    /// It moves, and is over the limit for that.
    MovesTooLarge,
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

fn prepared(bytes: &[u8], keep_moving: bool) -> std::result::Result<Picture, NotTaken> {
    let Ok(format @ (ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif | ImageFormat::WebP)) =
        image::guess_format(bytes)
    else {
        return Err(NotTaken::Kind);
    };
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
        let made = made_smaller(bytes, format, side)?;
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
    let file = Cursor::new(bytes);
    match format {
        ImageFormat::Png => PngDecoder::with_limits(file, limits(u32::MAX, MAX_MEMORY))
            .is_ok_and(|png| png.is_apng().unwrap_or(false)),
        ImageFormat::WebP => WebPDecoder::new(file).is_ok_and(|webp| webp.has_animation()),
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

/// The picture upright and at most `side` pixels on its longer side: a PNG where it can have
/// clear parts, and a JPEG otherwise, without any of the camera's notes.
fn made_smaller(bytes: &[u8], format: ImageFormat, side: u32) -> ImageResult<Picture> {
    let mut room = limits(MAX_STILL_SIDE, MAX_STILL_MEMORY);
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
    let mut picture = DynamicImage::from_decoder(decoder)?;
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
        let jpeg = JpegEncoder::new_with_quality(&mut made, QUALITY);
        write(jpeg, &picture, profile)?;
        ImageFormat::Jpeg
    };
    // (What is written here can be followed.)
    Picture::new(format, &made, width, height).ok_or_else(|| {
        ImageError::IoError(std::io::Error::other("a picture that was just written"))
    })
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
            let refusal = for_pack(&padded(&large, MAX_MOVING + 1));
            assert_eq!(refused(refusal), NotTaken::MovesTooLarge, "{mime}");
            // Beside a pack's name it need not move.
            let still = face(&large).unwrap();
            let format = image::guess_format(&still.bytes).unwrap();
            assert!(!moves(&still.bytes, format), "{mime}");
            assert_eq!((still.width, still.height), (48, 32));
        }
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
