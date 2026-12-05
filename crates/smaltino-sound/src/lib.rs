//! Voice messages recorded on Apple's devices.
//!
//! A voice message in Matrix is Opus in an Ogg file: that is what the other apps record, and
//! what smaltino records in a browser and on Android. An iPhone encodes Opus itself, and
//! well, but writes it into a file of its own kind (Core Audio Format, `.caf`), not into
//! an Ogg file. So this takes the packets out of the one and puts them into the other, as
//! RFC 7845 says Opus sits in Ogg. Nothing is decoded or encoded here: the codec is the
//! device's own, coming in and going out, and this is no more than the wrapping.
//!
//! (Playing needs nothing from here: iOS reads Opus in an Ogg file itself, from 18.4 on.)
//!
//! The file read here is one the app recorded a moment ago, not someone else's. It is read
//! with care all the same: a file that is cut short or is another kind is an error, never
//! a panic.

use ogg::{PacketWriteEndInfo, PacketWriter};

/// The rate Opus counts in, whatever was recorded: 48 kHz.
const RATE: u64 = 48_000;
/// A second of packets to a page, as other encoders write them.
const PACKETS_A_PAGE: usize = 50;
/// No recording is longer than a day: a file that says so is not telling the truth, and its
/// numbers are not to be reckoned with.
const LONGEST: u64 = 24 * 60 * 60 * RATE;

/// Why a recording could not be made into a voice message.
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// Not a Core Audio file with Opus in it.
    NotOpus(&'static str),
    /// Cut short, or saying one thing and holding another.
    Broken(&'static str),
    /// Nothing was recorded.
    Nothing,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotOpus(why) => write!(f, "not a recording in Opus: {why}"),
            Self::Broken(why) => write!(f, "the recording is broken: {why}"),
            Self::Nothing => write!(f, "nothing was recorded"),
        }
    }
}

impl std::error::Error for Error {}

/// A voice message, ready to send.
#[derive(Debug)]
pub struct Voice {
    /// Opus in an Ogg file: `audio/ogg`.
    pub ogg: Vec<u8>,
    /// How long it lasts, in milliseconds.
    pub millis: u64,
}

/// Reads through a file, piece by piece, without ever reading past its end.
struct Reader<'a> {
    left: &'a [u8],
}

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8], Error> {
        if length > self.left.len() {
            return Err(Error::Broken("it ends too soon"));
        }
        let (taken, left) = self.left.split_at(length);
        self.left = left;
        Ok(taken)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        let mut array = [0; N];
        array.copy_from_slice(self.take(N)?);
        Ok(array)
    }

    fn u32(&mut self) -> Result<u32, Error> {
        Ok(u32::from_be_bytes(self.array()?))
    }

    fn i32(&mut self) -> Result<i32, Error> {
        Ok(i32::from_be_bytes(self.array()?))
    }

    fn i64(&mut self) -> Result<i64, Error> {
        Ok(i64::from_be_bytes(self.array()?))
    }

    fn f64(&mut self) -> Result<f64, Error> {
        Ok(f64::from_be_bytes(self.array()?))
    }

    /// A number as the packet table writes one: seven bits to a byte, the highest first, the
    /// eighth bit saying that more follow.
    fn varying(&mut self) -> Result<usize, Error> {
        let mut number: usize = 0;
        for _ in 0..5 {
            let [byte] = self.array()?;
            number = (number << 7) | usize::from(byte & 0x7f);
            if byte & 0x80 == 0 {
                return Ok(number);
            }
        }
        Err(Error::Broken("a packet of no possible size"))
    }
}

/// What the file says of itself (its `desc` chunk).
struct Described {
    rate: u32,
    channels: u8,
    /// Samples to a packet, at `rate`; 0 where the packets differ, and the table says.
    frames_a_packet: u32,
}

/// What the file says of its packets (its `pakt` chunk).
struct Table<'a> {
    packets: usize,
    /// Samples that are the sound, and those before it that are the encoder warming up.
    valid: u64,
    priming: u64,
    sizes: Reader<'a>,
}

fn described(mut chunk: Reader<'_>) -> Result<Described, Error> {
    let rate = chunk.f64()?;
    let format = chunk.array::<4>()?;
    let _flags = chunk.u32()?;
    let _bytes_a_packet = chunk.u32()?;
    let frames_a_packet = chunk.u32()?;
    let channels = chunk.u32()?;
    if &format != b"opus" {
        return Err(Error::NotOpus("it holds another kind of sound"));
    }
    // The rates Opus knows, which divide 48 kHz evenly.
    if ![8000.0, 12000.0, 16000.0, 24000.0, 48000.0].contains(&rate) {
        return Err(Error::NotOpus("a rate Opus does not have"));
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let rate = rate as u32;
    let channels = match channels {
        1 => 1,
        2 => 2,
        _ => return Err(Error::NotOpus("more channels than two")),
    };
    Ok(Described {
        rate,
        channels,
        frames_a_packet,
    })
}

fn table(mut chunk: Reader<'_>) -> Result<Table<'_>, Error> {
    let packets = chunk.i64()?;
    let valid = chunk.i64()?;
    let priming = chunk.i32()?;
    let _remainder = chunk.i32()?;
    let (Ok(packets), Ok(valid), Ok(priming)) = (
        usize::try_from(packets),
        u64::try_from(valid),
        u64::try_from(priming),
    ) else {
        return Err(Error::Broken("a count below nothing"));
    };
    if valid > LONGEST || priming > LONGEST {
        return Err(Error::Broken("longer than a recording can be"));
    }
    Ok(Table {
        packets,
        valid,
        priming,
        sizes: chunk,
    })
}

/// Something for a new stream to be told from another by: any number will do.
fn serial() -> u32 {
    use std::hash::{BuildHasher, Hasher};
    #[allow(clippy::cast_possible_truncation)]
    let any = std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish() as u32;
    any
}

/// Makes a voice message of a recording as an Apple device writes it: Opus in a Core Audio
/// file. The packets go over as they are.
pub fn voice_of_caf(caf: &[u8]) -> Result<Voice, Error> {
    let mut file = Reader { left: caf };
    if file.take(4).ok() != Some(b"caff") {
        return Err(Error::NotOpus("not a Core Audio file"));
    }
    let _version_and_flags = file.take(4)?;
    // The chunks, in whatever order they come: a recorder writes the table of packets
    // after the sound, a converter before it.
    let (mut describes, mut tabled, mut sound) = (None, None, None);
    while !file.left.is_empty() {
        let kind = file.array::<4>()?;
        let size = file.i64()?;
        // A size of -1 is "to the end of the file", which only the sound may have.
        let size = match usize::try_from(size) {
            Ok(size) => size,
            Err(_) if size == -1 && &kind == b"data" => file.left.len(),
            Err(_) => return Err(Error::Broken("a chunk of no possible size")),
        };
        let chunk = Reader {
            left: file.take(size)?,
        };
        match &kind {
            b"desc" => describes = Some(described(chunk)?),
            b"pakt" => tabled = Some(table(chunk)?),
            b"data" => sound = Some(chunk),
            _ => {}
        }
    }
    let describes = describes.ok_or(Error::NotOpus("it does not say what it holds"))?;
    let mut tabled = tabled.ok_or(Error::Broken("it has no table of its packets"))?;
    let mut sound = sound.ok_or(Error::Broken("it has no sound in it"))?;
    // (The sound begins with a count of edits, which is of no use here.)
    sound.u32()?;
    if tabled.packets == 0 || tabled.valid == 0 {
        return Err(Error::Nothing);
    }
    // More packets than bytes cannot be: no file says so honestly.
    if tabled.packets > sound.left.len() {
        return Err(Error::Broken("more packets than it can hold"));
    }

    // Opus counts in samples of 48 kHz, whatever went in.
    let to_48k = RATE / u64::from(describes.rate);
    let pre_skip = tabled.priming * to_48k;
    let ends = pre_skip + tabled.valid * to_48k;

    let mut head = Vec::with_capacity(19);
    head.extend_from_slice(b"OpusHead");
    head.push(1);
    head.push(describes.channels);
    head.extend_from_slice(
        &u16::try_from(pre_skip)
            .map_err(|_| Error::Broken("a warming up longer than a second"))?
            .to_le_bytes(),
    );
    head.extend_from_slice(&describes.rate.to_le_bytes());
    head.extend_from_slice(&0i16.to_le_bytes());
    head.push(0);
    let mut tags = Vec::new();
    tags.extend_from_slice(b"OpusTags");
    tags.extend_from_slice(&8u32.to_le_bytes());
    tags.extend_from_slice(b"smaltino");
    tags.extend_from_slice(&0u32.to_le_bytes());

    let stream = serial();
    let mut ogg = Vec::new();
    let written = (|| {
        let mut writer = PacketWriter::new(&mut ogg);
        writer.write_packet(head, stream, PacketWriteEndInfo::EndPage, 0)?;
        writer.write_packet(tags, stream, PacketWriteEndInfo::EndPage, 0)?;
        let mut so_far: u64 = 0;
        for index in 0..tabled.packets {
            let size = tabled.sizes.varying()?;
            // Where the packets differ in length, the table says each one's samples too.
            let frames = if describes.frames_a_packet == 0 {
                tabled.sizes.varying()? as u64
            } else {
                u64::from(describes.frames_a_packet)
            };
            let packet = sound.take(size)?;
            if packet.is_empty() {
                return Err(Error::Broken("a packet with nothing in it"));
            }
            so_far = so_far.saturating_add(frames.saturating_mul(to_48k));
            if so_far > 2 * LONGEST {
                return Err(Error::Broken("longer than a recording can be"));
            }
            let last = index + 1 == tabled.packets;
            // A page says how many samples there are up to its end; the last one, where
            // the sound ends, which is before the end of its last packet.
            let (end, position) = if last {
                (PacketWriteEndInfo::EndStream, ends.min(so_far))
            } else if (index + 1) % PACKETS_A_PAGE == 0 {
                (PacketWriteEndInfo::EndPage, so_far)
            } else {
                (PacketWriteEndInfo::NormalPacket, so_far)
            };
            writer
                .write_packet(packet, stream, end, position)
                .map_err(|_| Error::Broken("it could not be written out"))?;
        }
        Ok(())
    })();
    written?;
    Ok(Voice {
        ogg,
        millis: tabled.valid * 1000 / u64::from(describes.rate),
    })
}

impl From<std::io::Error> for Error {
    fn from(_: std::io::Error) -> Self {
        // Written into memory, which does not fail; said for the type's sake.
        Self::Broken("it could not be written out")
    }
}
