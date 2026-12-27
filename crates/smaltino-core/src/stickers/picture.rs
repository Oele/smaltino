//! A picture as it goes up for a pack or with a message: the picture, and nothing else that its
//! file says.
//!
//! Nothing in a pack is encrypted, and whoever has the address of a picture in it can read all
//! of its file; one in a message is read by all who are in the conversation. A photo's file says
//! where it was taken, when and by which camera (EXIF), what programs wrote beside it (XMP,
//! IPTC, comments), and often holds a small copy of what it was before it was cut. All of that is
//! left out in one place ([`clean`]). Whatever is uploaded for a pack or saved with one is a
//! [`Picture`], and those are made of what that leaves.
//!
//! Nothing of the picture is written anew for it: the parts of the file that are needed to draw
//! it stay as they are, and the others go, by what the formats' own specifications say of them:
//! JPEG (ITU T.81, JFIF, Exif 2.32), PNG (third edition), `GIF89a` and WebP's container. What is
//! not made as they say cannot be followed, and nothing is left of it here: `by_hand.rs` writes
//! it anew, or refuses it.
//!
//! The apps do the same to the other kinds of files that go in a message: sounds, videos and
//! photos in HEIC, say (the web's `metadata.ts`, Android's and iOS's `MediaMetadata`).

use image::{ImageFormat, metadata::Orientation};

/// A picture that can go up for a pack. (Its kind stands apart, so that none is made elsewhere.)
pub(super) struct Picture {
    pub(super) name: String,
    pub(super) mime: &'static str,
    pub(super) bytes: Vec<u8>,
    pub(super) width: u32,
    pub(super) height: u32,
    format: ImageFormat,
}

impl Picture {
    /// The picture in a file, by itself. None where the file cannot be followed, and for one
    /// that stands still and is to be turned: that is said among what goes, and one that moves
    /// alone, which cannot be written anew, keeps it.
    pub(super) fn new(format: ImageFormat, file: &[u8], width: u32, height: u32) -> Option<Self> {
        let clean = clean(format, file)?;
        if clean.to_turn {
            return None;
        }
        Some(Self {
            name: String::new(),
            mime: format.to_mime_type(),
            bytes: clean.bytes,
            width,
            height,
            format,
        })
    }

    pub(super) fn format(&self) -> ImageFormat {
        self.format
    }
}

/// A file without what it says besides its picture.
pub(super) struct Clean {
    pub(super) bytes: Vec<u8>,
    /// The picture stands still and is to be turned, which is all that is left of what its
    /// camera noted.
    to_turn: bool,
}

/// What is left of a file, its picture as it was. None where it cannot be followed.
pub(super) fn clean(format: ImageFormat, file: &[u8]) -> Option<Clean> {
    match format {
        ImageFormat::Jpeg => jpeg(file),
        ImageFormat::Png => png(file),
        ImageFormat::Gif => gif(file).map(|bytes| Clean {
            bytes,
            to_turn: false,
        }),
        ImageFormat::WebP => webp(file),
        _ => None,
    }
}

/// Which way a camera's notes (EXIF) say that the picture is to be turned, if it is.
pub(super) fn turned(notes: &[u8]) -> Option<Orientation> {
    let notes = notes.strip_prefix(b"Exif\0\0").unwrap_or(notes);
    Orientation::from_exif_chunk(notes).filter(|turn| *turn != Orientation::NoTransforms)
}

/// A camera's notes that say only which way the picture is to be turned.
fn only_turned(turn: Orientation) -> [u8; 26] {
    let mut notes = *b"MM\0\x2A\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x01\0\0\0\0\0\0";
    notes[19] = turn.to_exif();
    notes
}

/// A JPEG without what cameras and programs say in it (the APP segments, but those of its
/// colours and of its kind), without comments, and without what follows its end: the rest of an
/// MPF file, a video, a map of its lights.
fn jpeg(file: &[u8]) -> Option<Clean> {
    if !file.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut kept = file[..2].to_vec();
    let mut at = 2;
    let (mut drawn, mut to_turn) = (false, false);
    // (One that breaks off in the middle of its picture is shown as far as it goes.)
    while !(drawn && at == file.len()) {
        if *file.get(at)? != 0xFF {
            return None;
        }
        // Any number of these can stand before a part.
        while *file.get(at + 1)? == 0xFF {
            at += 1;
        }
        let marker = file[at + 1];
        if marker == 0xD9 {
            break;
        }
        // These hold nothing, and mean nothing here.
        if matches!(marker, 0x01 | 0xD0..=0xD7) {
            at += 2;
            continue;
        }
        let length = file.get(at + 2..)?.first_chunk()?;
        let end = at + 2 + usize::from(u16::from_be_bytes(*length));
        let said = file.get(at + 4..end)?;
        match marker {
            // Of the kind of JPEG not the small copy that can be in it.
            0xE0 if said.starts_with(b"JFIF\0") && said.len() >= 14 => {
                kept.extend([0xFF, marker, 0, 16]);
                kept.extend(&said[..12]);
                kept.extend([0, 0]);
            }
            0xE1 if !to_turn => {
                if let Some(turn) = turned(said) {
                    kept.extend([0xFF, marker, 0, 34]);
                    kept.extend(b"Exif\0\0");
                    kept.extend(only_turned(turn));
                    to_turn = true;
                }
            }
            0xE2 if said.starts_with(b"ICC_PROFILE\0") => kept.extend(&file[at..end]),
            // (How its colours are written.)
            0xEE if said.starts_with(b"Adobe") && said.len() >= 12 => {
                kept.extend([0xFF, marker, 0, 14]);
                kept.extend(&said[..12]);
            }
            0xE0..=0xEF | 0xFE => {}
            0xC0..=0xCF | 0xDA..=0xDF => kept.extend(&file[at..end]),
            _ => return None,
        }
        at = end;
        if marker == 0xDA {
            let end = scan_end(file, at);
            kept.extend(&file[at..end]);
            at = end;
            drawn = true;
        }
    }
    kept.extend([0xFF, 0xD9]);
    drawn.then_some(Clean {
        bytes: kept,
        to_turn,
    })
}

/// Where the next part of a JPEG begins after the coded picture that begins at `at`. In that a
/// 0xFF is followed by a zero, or by what tells its stretches apart.
fn scan_end(file: &[u8], mut at: usize) -> usize {
    while let Some(next) = file[at..].iter().position(|byte| *byte == 0xFF) {
        let marker = at + next;
        let Some(after) = file[marker..].iter().position(|byte| *byte != 0xFF) else {
            break;
        };
        if !matches!(file[marker + after], 0 | 0xD0..=0xD7) {
            return marker;
        }
        at = marker + after + 1;
    }
    file.len()
}

/// What a PNG is drawn with: its picture, its colours, its size on paper, and its frames.
const DRAWN: [&[u8; 4]; 17] = [
    b"IHDR", b"PLTE", b"IDAT", b"tRNS", b"gAMA", b"cHRM", b"sRGB", b"iCCP", b"cICP", b"mDCv",
    b"cLLi", b"sBIT", b"bKGD", b"pHYs", b"acTL", b"fcTL", b"fdAT",
];

/// A PNG without its words, its times and its camera's notes, and without what follows its end:
/// what an editor left of the picture before it was cut, say.
fn png(file: &[u8]) -> Option<Clean> {
    const HEAD: usize = 8 + 25;
    if !file.starts_with(b"\x89PNG\r\n\x1A\n") || file.get(12..16)? != b"IHDR" {
        return None;
    }
    let mut kept = file[..8].to_vec();
    let (mut moves, mut turn) = (false, None);
    for part in png_parts(file) {
        let (kind, chunk) = part?;
        match kind {
            b"eXIf" => turn = turned(&chunk[8..chunk.len() - 4]),
            _ if DRAWN.contains(&kind) => {
                moves |= kind == b"acTL";
                kept.extend(chunk);
            }
            // One that has to be understood to draw it, and that nobody knows.
            [b'A'..=b'Z', ..] => return None,
            _ => {}
        }
    }
    if let Some(turn) = turn {
        kept.splice(HEAD..HEAD, png_chunk(*b"eXIf", &only_turned(turn)));
    }
    kept.extend(png_chunk(*b"IEND", &[]));
    Some(Clean {
        bytes: kept,
        to_turn: turn.is_some() && !moves,
    })
}

/// The parts of a PNG up to its end, with the kind of each; none where it cannot be followed
/// further. (One that ends without saying so is whole all the same.)
fn png_parts(file: &[u8]) -> impl Iterator<Item = Option<(&[u8; 4], &[u8])>> {
    let mut at = Some(8);
    std::iter::from_fn(move || {
        let from = at.take().filter(|from| *from < file.len())?;
        let part = || {
            let length = u32::from_be_bytes(*file.get(from..)?.first_chunk()?);
            let length = usize::try_from(length).ok()?.checked_add(12)?;
            let chunk = file.get(from..from.checked_add(length)?)?;
            Some((chunk[4..].first_chunk()?, chunk))
        };
        let part = part();
        if let Some((kind, chunk)) = part {
            if kind == b"IEND" {
                return None;
            }
            at = Some(from + chunk.len());
        }
        Some(part)
    })
}

/// Which way a PNG is to be turned, wherever in it that is said.
pub(super) fn png_turned(file: &[u8]) -> Option<Orientation> {
    png_parts(file)
        .flatten()
        .filter(|(kind, _)| *kind == b"eXIf")
        .find_map(|(_, chunk)| turned(&chunk[8..chunk.len() - 4]))
}

/// Whether a PNG says before its picture that it moves, however its file goes on after that.
pub(super) fn png_moves(file: &[u8]) -> bool {
    png_parts(file)
        .map_while(|part| part.map(|(kind, _)| kind))
        .take_while(|kind| *kind != b"IDAT")
        .any(|kind| kind == b"acTL")
}

/// (A few bytes: the check at its end is reckoned without a table.)
fn png_chunk(kind: [u8; 4], said: &[u8]) -> Vec<u8> {
    let named = [&kind, said].concat();
    let check = !named.iter().fold(u32::MAX, |check, byte| {
        (0..8).fold(check ^ u32::from(*byte), |check, _| {
            (check >> 1) ^ if check & 1 == 1 { 0xEDB8_8320 } else { 0 }
        })
    });
    let mut chunk = vec![0, 0, 0, u8::try_from(said.len()).unwrap_or_default()];
    chunk.extend(named);
    chunk.extend(check.to_be_bytes());
    chunk
}

/// How long the list of colours is that follows in a GIF, as the byte before it says.
pub(super) fn colours(said: u8) -> usize {
    if said & 0x80 == 0 { 0 } else { 6 << (said & 7) }
}

/// Where the blocks end that begin at `at` in a GIF, each after its length, up to an empty one.
pub(super) fn blocks_end(gif: &[u8], mut at: usize) -> Option<usize> {
    loop {
        let length = usize::from(*gif.get(at)?);
        at += 1 + length;
        if length == 0 {
            return Some(at);
        }
    }
}

/// Keeps the frame of a GIF that begins at `at` and what it is drawn with, and says where it ends.
fn frame(file: &[u8], at: usize, kept: &mut Vec<u8>) -> Option<usize> {
    let table = at + 10..at + 10 + colours(*file.get(at + 9)?);
    let written = table.end + 1;
    let end = blocks_end(file, written)?;
    let bits = file[table.end];
    let side = |at: usize| usize::from(u16::from_le_bytes([file[at], file[at + 1]]));
    let coded = blocks(&file[written..end]).concat();
    let needed = pixels_end(&coded, bits, side(at + 5) * side(at + 7))?;
    kept.extend(&file[at..table.start]);
    // Colours that no code stands for are read by nobody either.
    let named = table.len().min(3 << bits);
    kept.extend(&file[table.start..][..named]);
    kept.resize(kept.len() + table.len() - named, 0);
    if needed == coded.len() {
        kept.extend(&file[table.end..end]);
    } else {
        // Something else comes after them, in blocks that look like theirs.
        kept.push(bits);
        for block in coded[..needed].chunks(255) {
            kept.push(u8::try_from(block.len()).unwrap_or_default());
            kept.extend(block);
        }
        kept.push(0);
    }
    Some(end)
}

/// What the blocks of a GIF hold, that stand there one after another up to an empty one.
fn blocks(mut gif: &[u8]) -> Vec<&[u8]> {
    let mut found = Vec::new();
    while let Some((length @ 1.., after)) = gif.split_first() {
        let (block, after) = after.split_at(after.len().min(usize::from(*length)));
        found.push(block);
        gif = after;
    }
    found
}

/// How many bytes of a GIF's frame are read to draw it: up to the code that says that it ends,
/// or the one after its last pixel. What follows is read by nobody, whatever it is. The codes
/// (LZW) are only counted: each new one stands for one pixel more than the one before it did.
/// None where they would be of a size that there is not: these are not a frame's pixels.
fn pixels_end(coded: &[u8], bits: u8, pixels: usize) -> Option<usize> {
    const MOST: usize = 1 << 12;
    if !(1..=8).contains(&bits) {
        return None;
    }
    let clear = 1_usize << bits;
    let mut long = [1_u16; MOST];
    let (mut width, mut next, mut before) = (bits + 1, clear + 2, None);
    let (mut held, mut has) = (0_usize, 0);
    let mut drawn = 0;
    for (n, byte) in coded.iter().enumerate() {
        held |= usize::from(*byte) << has;
        has += 8;
        while has >= width {
            let code = held & ((1 << width) - 1);
            held >>= width;
            has -= width;
            if code == clear {
                (width, next, before) = (bits + 1, clear + 2, None);
                continue;
            }
            // (One that stands for nothing yet is where whoever shows it stops.)
            let known = code < next || (code == next && before.is_some());
            if code == clear + 1 || drawn >= pixels || !known {
                return Some(n + 1);
            }
            if let Some(before) = before
                && next < MOST
            {
                long[next] = long[before] + 1;
                next += 1;
                if next == 1 << width && width < 12 {
                    width += 1;
                }
            }
            drawn += usize::from(long[code]);
            before = Some(code);
        }
    }
    Some(coded.len())
}

/// A GIF without its words and what programs wrote in it, but how often it plays and its
/// colours, and without what follows its end. All of its frames stay, with their times.
fn gif(file: &[u8]) -> Option<Vec<u8>> {
    let mut at = 13 + colours(*file.get(10)?);
    let mut kept = file.get(..at)?.to_vec();
    let mut drawn = false;
    loop {
        let start = at;
        match file.get(at) {
            // A frame: where it stands, its own colours, and how its pixels are written.
            Some(0x2C) => {
                at = frame(file, start, &mut kept)?;
                drawn = true;
            }
            Some(0x21) => {
                at = blocks_end(file, at + 2)?;
                let said = &file[start..at];
                match (said[1], &said[2..]) {
                    // How long the frame after it is shown, and which of its colours is clear.
                    (0xF9, [4, .., 0]) if said.len() == 8 => kept.extend(said),
                    (0xF9, _) => return None,
                    (0xFF, [11, name @ ..]) if name.starts_with(b"ICCRGBG1012") => {
                        kept.extend(said);
                    }
                    (0xFF, [11, name @ ..])
                        if name.starts_with(b"NETSCAPE2.0") || name.starts_with(b"ANIMEXTS1.0") =>
                    {
                        if let [3, 1, low, high, ..] = name[11..] {
                            kept.extend(&said[..14]);
                            kept.extend([3, 1, low, high, 0]);
                        }
                    }
                    _ => {}
                }
            }
            // Its end: what says so, or nothing at all, or something else. There, whoever
            // shows it stops too.
            _ => break,
        }
    }
    kept.push(0x3B);
    drawn.then_some(kept)
}

/// A GIF up to the end of its last whole frame. None where it has none.
pub(super) fn whole_frames(file: &[u8]) -> Option<&[u8]> {
    let mut at = 13 + colours(*file.get(10)?);
    let mut whole = None;
    loop {
        let frame = match file.get(at) {
            Some(0x2C) => true,
            Some(0x21) => false,
            _ => break,
        };
        let blocks = if frame {
            file.get(at + 9).map(|said| at + 11 + colours(*said))
        } else {
            Some(at + 2)
        };
        let Some(end) = blocks.and_then(|blocks| blocks_end(file, blocks)) else {
            break;
        };
        at = end;
        if frame {
            whole = Some(at);
        }
    }
    file.get(..whole?)
}

/// A WebP without its camera's notes, what programs wrote in it, and what follows its end.
fn webp(file: &[u8]) -> Option<Clean> {
    const CLEAR: u8 = 0x10;
    const MOVES: u8 = 0x02;
    if !file.starts_with(b"RIFF") || file.get(8..12)? != b"WEBP" {
        return None;
    }
    // (Some that write it say here how long the file is, and not what follows.)
    let length = u32::from_le_bytes(*file[4..].first_chunk()?);
    let end = usize::try_from(length).ok()?.saturating_add(8);
    let parts = riff_parts(file.get(12..end.min(file.len()))?)?;
    let mut kept = b"RIFF\0\0\0\0WEBP".to_vec();
    let mut to_turn = false;
    match parts.split_first()? {
        // Without a head there is a picture, and nothing else.
        ((kind @ (b"VP8 " | b"VP8L"), said), _) => riff_part(&mut kept, **kind, said),
        ((b"VP8X", head), parts) if head.len() == 10 => {
            let mut has = head[0] & (CLEAR | MOVES);
            riff_part(&mut kept, *b"VP8X", &[&[0; 4], &head[4..]].concat());
            let (mut turn, mut drawn) = (None, false);
            for (kind, said) in parts {
                match *kind {
                    b"ICCP" => {
                        has |= 0x20;
                        riff_part(&mut kept, **kind, said);
                    }
                    b"ANIM" | b"ALPH" => riff_part(&mut kept, **kind, said),
                    b"VP8 " | b"VP8L" => {
                        drawn = true;
                        riff_part(&mut kept, **kind, said);
                    }
                    // A frame: where and for how long it is shown, and then parts of its own.
                    b"ANMF" => {
                        let (shown, inside) = said.split_at_checked(16)?;
                        let mut frame = shown.to_vec();
                        for (kind, said) in riff_parts(inside)? {
                            if matches!(kind, b"ALPH" | b"VP8 " | b"VP8L") {
                                riff_part(&mut frame, *kind, said);
                            }
                        }
                        drawn = true;
                        riff_part(&mut kept, **kind, &frame);
                    }
                    b"EXIF" => turn = turned(said),
                    _ => {}
                }
            }
            if !drawn {
                return None;
            }
            if let Some(turn) = turn {
                to_turn = has & MOVES == 0;
                has |= 0x08;
                riff_part(&mut kept, *b"EXIF", &only_turned(turn));
            }
            kept[20] = has;
        }
        _ => return None,
    }
    let length = u32::try_from(kept.len() - 8).ok()?;
    kept[4..8].copy_from_slice(&length.to_le_bytes());
    Some(Clean {
        bytes: kept,
        to_turn,
    })
}

/// The parts of a WebP, or of one of its frames: their kinds, and what they hold.
fn riff_parts(mut inside: &[u8]) -> Option<Vec<(&[u8; 4], &[u8])>> {
    let mut parts = Vec::new();
    while inside.len() >= 8 {
        let (kind, after) = inside.split_first_chunk()?;
        let (length, after) = after.split_first_chunk()?;
        let length = usize::try_from(u32::from_le_bytes(*length)).ok()?;
        let (said, after) = after.split_at_checked(length)?;
        parts.push((kind, said));
        // (After an odd number of bytes comes one more, which some leave out at the end.)
        inside = after.get(length % 2..).unwrap_or_default();
    }
    Some(parts)
}

fn riff_part(file: &mut Vec<u8>, kind: [u8; 4], said: &[u8]) {
    file.extend(kind);
    file.extend(u32::try_from(said.len()).unwrap_or_default().to_le_bytes());
    file.extend(said);
    if said.len() % 2 == 1 {
        file.push(0);
    }
}
