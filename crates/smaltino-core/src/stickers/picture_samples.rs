//! Small pictures of each kind, with all that a file can say besides its picture: for the tests.

use std::io::Cursor;

use image::{
    AnimationDecoder, Delay, DynamicImage, Frame, ImageDecoder, ImageEncoder, ImageFormat, Rgba,
    RgbaImage,
    codecs::{
        gif::{GifDecoder, GifEncoder, Repeat},
        jpeg::JpegEncoder,
        png::{PngDecoder, PngEncoder},
        webp::{WebPDecoder, WebPEncoder},
    },
    metadata::Orientation,
};

use super::picture::Picture;

/// Stands in every field of words, and beside the picture.
const MARK: &[u8; 12] = b"SECRET-PLACE";
/// Where it was taken, as a camera notes it: 52 degrees, 22 minutes, 12.34 seconds.
const PLACE: [u32; 6] = [52, 1, 22, 1, 1234, 100];
/// (Not a colour profile, but nothing here reads it.)
const PROFILE: &[u8] = b"the colours of this picture, which stay with it";

const WIDTH: u32 = 48;
const HEIGHT: u32 = 32;

fn place() -> Vec<u8> {
    PLACE.iter().flat_map(|n| n.to_le_bytes()).collect()
}

/// A picture of which no two corners are alike, `n` telling one from another.
fn drawn(n: u8) -> RgbaImage {
    RgbaImage::from_fn(WIDTH, HEIGHT, |x, y| {
        let [x, y] = [x, y].map(|n| u8::try_from(n).unwrap());
        Rgba([x * 5, y * 7, n * 80, if x < 24 { 255 } else { 128 }])
    })
}

/// A camera's notes (EXIF): words, which way it is to be turned, and the place.
pub(super) fn exif(turn: u8) -> Vec<u8> {
    let entry = |tag: u16, kind: u16, count: u32, value: u32| {
        let head = [tag.to_le_bytes(), kind.to_le_bytes()].concat();
        [
            head,
            count.to_le_bytes().to_vec(),
            value.to_le_bytes().to_vec(),
        ]
        .concat()
    };
    [
        b"II*\0\x08\0\0\0".to_vec(),
        b"\x03\0".to_vec(),
        entry(0x010E, 2, 13, 50),
        entry(0x0112, 3, 1, turn.into()),
        entry(0x8825, 4, 1, 64),
        vec![0; 4],
        MARK.to_vec(),
        b"\0\0".to_vec(),
        b"\x02\0".to_vec(),
        entry(1, 2, 2, u32::from(b'N')),
        entry(2, 5, 3, 94),
        vec![0; 4],
        place(),
    ]
    .concat()
}

/// Words of a program's own about the picture (XMP).
fn xmp() -> Vec<u8> {
    let place = String::from_utf8_lossy(MARK);
    format!("<x:xmpmeta xmlns:x='adobe:ns:meta/'>{place}</x:xmpmeta>").into_bytes()
}

/// The end of a video, say, or the rest of a picture that was cut.
fn after_the_end(mut file: Vec<u8>) -> Vec<u8> {
    let small_copy = file.clone();
    file.extend(MARK);
    file.extend(small_copy);
    file.extend(place());
    file
}

fn segment(marker: u8, said: &[&[u8]]) -> Vec<u8> {
    let said = said.concat();
    let length = u16::try_from(said.len() + 2).unwrap().to_be_bytes();
    [&[0xFF, marker][..], &length, &said].concat()
}

/// A photo that is to be turned so, with every note a JPEG can have.
pub(super) fn jpeg(turn: u8) -> Vec<u8> {
    let mut plain = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut plain, 90);
    encoder.set_icc_profile(PROFILE.to_vec()).unwrap();
    let picture = DynamicImage::from(drawn(1)).into_rgb8();
    picture.write_with_encoder(encoder).unwrap();
    // (After its beginning and what says which kind of JPEG it is.)
    assert_eq!(plain[2..4], [0xFF, 0xE0]);
    let first = 4 + usize::from(u16::from_be_bytes([plain[4], plain[5]]));
    let camera = exif(turn);
    let with_notes = [
        &[0xFF, 0xD8][..],
        // With a small copy of its own: four pixels by one.
        &segment(0xE0, &[b"JFIF\0\x01\x02\0\0\x01\0\x01\x04\x01", MARK]),
        &segment(0xE0, &[b"JFXX\0\x10", MARK]),
        &segment(0xE1, &[b"Exif\0\0", &camera]),
        &segment(0xE1, &[b"http://ns.adobe.com/xap/1.0/\0", &xmp()]),
        &segment(0xE2, &[b"MPF\0", MARK]),
        &segment(0xEB, &[b"JP\0\0", MARK]),
        &segment(0xED, &[b"Photoshop 3.0\x008BIM", MARK]),
        &segment(0xFE, &[MARK]),
        &plain[first..],
    ];
    after_the_end(with_notes.concat())
}

fn crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
            (crc >> 1) ^ if crc & 1 == 1 { 0xEDB8_8320 } else { 0 }
        })
    })
}

pub(super) fn chunk(kind: [u8; 4], said: &[u8]) -> Vec<u8> {
    let named = [&kind, said].concat();
    let length = u32::try_from(said.len()).unwrap().to_be_bytes();
    [&length[..], &named, &crc(&named).to_be_bytes()].concat()
}

/// The chunks of a PNG: their kinds and what they hold.
pub(super) fn chunks(png: &[u8]) -> Vec<([u8; 4], Vec<u8>)> {
    let mut at = 8;
    let mut found = Vec::new();
    while at < png.len() {
        let length = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
        let kind = png[at + 4..at + 8].try_into().unwrap();
        found.push((kind, png[at + 8..at + 8 + length].to_vec()));
        at += 12 + length;
    }
    found
}

fn plain_png(n: u8) -> Vec<([u8; 4], Vec<u8>)> {
    let mut plain = Vec::new();
    let mut encoder = PngEncoder::new(&mut plain);
    encoder.set_icc_profile(PROFILE.to_vec()).unwrap();
    drawn(n).write_with_encoder(encoder).unwrap();
    chunks(&plain)
}

/// A PNG that is to be turned so, with every note one can have; with more than one frame it moves.
pub(super) fn png(turn: u8, frames: u8) -> Vec<u8> {
    let mut whole = b"\x89PNG\r\n\x1A\n".to_vec();
    let mut put = |kind: &[u8; 4], said: &[&[u8]]| whole.extend(chunk(*kind, &said.concat()));
    let mut order = 0_u32;
    // How long it is shown (a tenth of a second more each), and where.
    let mut shown = |n: u8| {
        let head = [order, WIDTH, HEIGHT, 0, 0].map(u32::to_be_bytes).concat();
        order += 1;
        [&head[..], &[0, n + 1, 0, 10, 0, 0]].concat()
    };
    for (kind, said) in plain_png(0) {
        match &kind {
            b"IHDR" => {
                put(b"IHDR", &[&said]);
                put(b"pHYs", &[&[0, 0, 11, 19, 0, 0, 11, 19, 1]]);
                put(b"tEXt", &[b"Author\0", MARK]);
                put(b"zTXt", &[b"Comment\0\0", MARK]);
                put(b"iTXt", &[b"XML:com.adobe.xmp\0\0\0\0\0", &xmp()]);
                put(b"eXIf", &[&exif(turn)]);
                put(b"tIME", &[&[7, 209, 2, 3, 4, 5, 6]]);
                put(b"sPLT", &[MARK, b"\0\x08"]);
                put(b"caBX", &[MARK]);
                if frames > 1 {
                    put(b"acTL", &[&[0, 0, 0, frames, 0, 0, 0, 0]]);
                }
            }
            b"IDAT" => {
                if frames > 1 {
                    put(b"fcTL", &[&shown(0)]);
                }
                put(b"IDAT", &[&said]);
            }
            b"IEND" => {}
            other => put(other, &[&said]),
        }
    }
    for n in 1..frames {
        put(b"fcTL", &[&shown(n)]);
        for (kind, said) in plain_png(n) {
            if &kind == b"IDAT" {
                let after = u32::from_be_bytes(shown(n)[..4].try_into().unwrap());
                put(b"fdAT", &[&after.to_be_bytes(), &said]);
            }
        }
    }
    put(b"tEXt", &[b"Title\0", MARK]);
    put(b"IEND", &[]);
    after_the_end(whole)
}

/// A PNG that says after its picture that it is to be turned so.
pub(super) fn png_turned_at_its_end(turn: u8) -> Vec<u8> {
    let mut parts = plain_png(0);
    parts.insert(parts.len() - 1, (*b"eXIf", exif(turn)));
    let parts = parts.iter().flat_map(|(kind, said)| chunk(*kind, said));
    [&b"\x89PNG\r\n\x1A\n"[..], &parts.collect::<Vec<u8>>()].concat()
}

fn part(kind: [u8; 4], said: &[u8]) -> Vec<u8> {
    let length = u32::try_from(said.len()).unwrap().to_le_bytes();
    [&kind[..], &length, said, &vec![0; said.len() % 2]].concat()
}

fn riff(parts: &[Vec<u8>]) -> Vec<u8> {
    part(*b"RIFF", &[b"WEBP", &parts.concat()[..]].concat())
}

/// The coded picture of a WebP that is nothing else, without its head.
fn plain_webp(n: u8) -> Vec<u8> {
    let mut plain = Vec::new();
    let encoder = WebPEncoder::new_lossless(&mut plain);
    drawn(n).write_with_encoder(encoder).unwrap();
    assert_eq!(&plain[12..16], b"VP8L");
    let length = u32::from_le_bytes(plain[16..20].try_into().unwrap()) as usize;
    plain[20..20 + length].to_vec()
}

/// A WebP that is to be turned so, with every note one can have; with more than one frame it moves.
pub(super) fn webp(turn: u8, frames: u8) -> Vec<u8> {
    let size: Vec<u8> = [WIDTH - 1, HEIGHT - 1]
        .iter()
        .flat_map(|side| side.to_le_bytes()[..3].to_vec())
        .collect();
    let moves = if frames > 1 { 0x02 } else { 0 };
    let mut parts = vec![
        part(*b"VP8X", &[&[0x3C | moves, 0, 0, 0][..], &size].concat()),
        part(*b"ICCP", PROFILE),
    ];
    if frames > 1 {
        parts.push(part(*b"ANIM", &[0, 0, 0, 0, 0, 0]));
        for n in 0..frames {
            let frame = [
                &[0; 6][..],
                &size,
                &(u32::from(n + 1) * 100).to_le_bytes()[..3],
                &[0x02],
                &part(*b"VP8L", &plain_webp(n)),
                &part(*b"junk", MARK),
            ];
            parts.push(part(*b"ANMF", &frame.concat()));
        }
    } else {
        parts.push(part(*b"VP8L", &plain_webp(0)));
    }
    parts.push(part(*b"EXIF", &exif(turn)));
    parts.push(part(*b"XMP ", &xmp()));
    parts.push(part(*b"odd ", &MARK[..11]));
    after_the_end(riff(&parts))
}

/// The same moving picture in a file of `length` bytes: with more in its last frame than is
/// needed to draw that.
pub(super) fn enlarged(file: &[u8], length: usize) -> Vec<u8> {
    // Without what follows its end, and what else is not needed.
    let kind = image::guess_format(file).unwrap();
    let picture = Picture::new(kind, file, WIDTH, HEIGHT).unwrap();
    let mut file = picture.bytes;
    let more = length - file.len();
    match kind {
        // In blocks before those of the last frame: codes that say to begin anew, eight of which
        // take as many bytes as one has bits.
        ImageFormat::Gif => {
            let frame = file
                .windows(3)
                .rposition(|at| at == [0x21, 0xF9, 4])
                .unwrap()
                + 8;
            let pixels = frame + 11 + super::picture::colours(file[frame + 9]);
            let width = usize::from(file[pixels - 1]) + 1;
            let codes = (0..8).fold(0_u128, |all, n| all | 1 << (n * width + width - 1));
            let codes = &codes.to_le_bytes()[..width];
            // (Each block takes a byte more: so many of them that it comes out even.)
            let sets = |count: usize| (more - count) / width;
            let count = (1..more)
                .filter(|count| (more - count).is_multiple_of(width))
                .find(|count| (*count..=count * (255 / width)).contains(&sets(*count)))
                .unwrap();
            let mut blocks = Vec::new();
            for n in 0..count {
                let here = sets(count) / count + usize::from(n < sets(count) % count);
                blocks.push(u8::try_from(here * width).unwrap());
                blocks.extend(codes.repeat(here));
            }
            file.splice(pixels..pixels, blocks);
        }
        ImageFormat::Png => {
            let mut parts = chunks(&file);
            let (_, last) = parts.iter_mut().rfind(|(kind, _)| kind == b"fdAT").unwrap();
            last.resize(last.len() + more, 7);
            let parts = parts.iter().flat_map(|(kind, said)| chunk(*kind, said));
            file = [file[..8].to_vec(), parts.collect()].concat();
        }
        ImageFormat::WebP => {
            // The last frame, and in it the picture that it ends with.
            let start =
                |file: &[u8], kind: &[u8]| file.windows(4).rposition(|part| part == kind).unwrap();
            let (frame, coded) = (start(&file, b"ANMF"), start(&file, b"VP8L"));
            // (Its length was odd or even, and stays so; one that fills up is a zero.)
            assert_eq!(more % 2, 0);
            file.resize(length - 1, 7);
            file.push(0);
            for at in [0, frame, coded] {
                let said = u32::from_le_bytes(file[at + 4..at + 8].try_into().unwrap());
                let said = said + u32::try_from(more).unwrap();
                file[at + 4..at + 8].copy_from_slice(&said.to_le_bytes());
            }
        }
        _ => unreachable!("{kind:?}"),
    }
    assert_eq!(file.len(), length);
    file
}

/// A GIF with every note one can have.
pub(super) fn gif(frames: u8) -> Vec<u8> {
    let mut plain = Vec::new();
    let mut encoder = GifEncoder::new(&mut plain);
    encoder.set_repeat(Repeat::Finite(3)).unwrap();
    for n in 0..frames {
        // (Of few colours, so that none is lost.)
        let mut picture = drawn(n);
        for pixel in picture.pixels_mut() {
            pixel.0 = [pixel.0[0] & 0xC0, pixel.0[1] & 0xC0, pixel.0[2], 255];
        }
        let shown = Delay::from_numer_denom_ms(u32::from(n + 1) * 100, 1);
        let frame = Frame::from_parts(picture, 0, 0, shown);
        encoder.encode_frame(frame).unwrap();
    }
    drop(encoder);
    let blocks = |said: &[u8]| -> Vec<u8> {
        let mut blocks = Vec::new();
        for part in said.chunks(255) {
            blocks.push(u8::try_from(part.len()).unwrap());
            blocks.extend(part);
        }
        blocks.push(0);
        blocks
    };
    let colours = if plain[10] & 0x80 == 0 {
        0
    } else {
        6 << (plain[10] & 7)
    };
    let (head, rest) = plain.split_at(13 + colours);
    let (frames, end) = rest.split_at(rest.len() - 1);
    assert_eq!(end, [0x3B]);
    let whole = [
        head,
        &[0x21, 0xFE],
        &blocks(&[&MARK[..], &[7; 300]].concat()),
        &[0x21, 0xFF, 11],
        b"XMP DataXMP",
        &blocks(&xmp()),
        &[0x21, 0xFF, 11],
        b"MGK8BIM0000",
        &blocks(MARK),
        frames,
        &[0x21, 0xFE],
        &blocks(MARK),
        end,
    ];
    after_the_end(whole.concat())
}

/// All of them that stand upright, by the name of a file: the still ones and those that move.
pub(super) fn all() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("photo.jpg", jpeg(1)),
        ("drawing.png", png(1, 1)),
        ("still.webp", webp(1, 1)),
        ("still.gif", gif(1)),
        ("moving.png", png(1, 3)),
        ("moving.webp", webp(1, 3)),
        ("moving.gif", gif(3)),
    ]
}

/// Whether a file says anything of what the samples say besides their picture.
pub(super) fn says_more(file: &[u8]) -> bool {
    let has = |what: &[u8]| file.windows(what.len()).any(|part| part == what);
    has(MARK) || has(&MARK[..11]) || has(&place()) || has(b"xmpmeta")
}

/// Every frame of a picture: its pixels, and for how long it is shown (in milliseconds).
pub(super) fn frames(file: &[u8]) -> Vec<(RgbaImage, u32)> {
    let read = Cursor::new(file);
    let frames = match image::guess_format(file).unwrap() {
        ImageFormat::Gif => GifDecoder::new(read).unwrap().into_frames(),
        ImageFormat::WebP => {
            let webp = WebPDecoder::new(read).unwrap();
            if !webp.has_animation() {
                return vec![(image::load_from_memory(file).unwrap().into_rgba8(), 0)];
            }
            webp.into_frames()
        }
        ImageFormat::Png
            if PngDecoder::new(Cursor::new(file))
                .unwrap()
                .is_apng()
                .unwrap() =>
        {
            PngDecoder::new(read).unwrap().apng().unwrap().into_frames()
        }
        _ => return vec![(image::load_from_memory(file).unwrap().into_rgba8(), 0)],
    };
    frames
        .map(|frame| {
            let frame = frame.unwrap();
            let (shown, of) = frame.delay().numer_denom_ms();
            (frame.into_buffer(), shown / of)
        })
        .collect()
}

fn decoder(file: &[u8]) -> Box<dyn ImageDecoder + '_> {
    let read = Cursor::new(file);
    match image::guess_format(file).unwrap() {
        ImageFormat::Png => Box::new(PngDecoder::new(read).unwrap()),
        ImageFormat::Jpeg => Box::new(image::codecs::jpeg::JpegDecoder::new(read).unwrap()),
        ImageFormat::WebP => Box::new(WebPDecoder::new(read).unwrap()),
        _ => Box::new(GifDecoder::new(read).unwrap()),
    }
}

/// The colour profile that goes with it.
pub(super) fn has_profile(file: &[u8]) -> bool {
    decoder(file).icc_profile().unwrap().as_deref() == Some(PROFILE)
}

/// Which way its file says that it is to be turned.
pub(super) fn turn(file: &[u8]) -> Orientation {
    decoder(file).orientation().unwrap()
}
