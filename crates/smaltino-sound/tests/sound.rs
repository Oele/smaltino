//! A recording as an Apple device writes it, made into a voice message: the same packets,
//! in an Ogg file that says where the sound begins and ends. And what is no such recording,
//! refused without harm.

use std::io::Cursor;

use smaltino_sound::{Error, voice_of_caf};

/// A second of a tone, encoded by Apple's own encoder (afconvert, macOS 27) at 32 kbit/s:
/// 51 packets of 20 ms, 312 samples of warming up, 48000 of sound.
const TONE: &[u8] = include_bytes!("../../../tests/fixtures/tone.caf");

/// The packets of an Ogg file, each with the count its page gives and whether it ends the
/// stream.
fn packets(ogg: &[u8]) -> Vec<(Vec<u8>, u64, bool)> {
    let mut reader = ogg::PacketReader::new(Cursor::new(ogg));
    let mut found = Vec::new();
    while let Some(packet) = reader.read_packet().unwrap() {
        let (position, last) = (packet.absgp_page(), packet.last_in_stream());
        found.push((packet.data, position, last));
    }
    found
}

/// The packets of the recording itself, read by other means than the code under test:
/// the sizes are single bytes in this file, 75 - 24 of them, and the sound is its last chunk.
fn recorded() -> Vec<Vec<u8>> {
    let table = TONE.windows(4).position(|kind| kind == b"pakt").unwrap() + 12 + 24;
    let sizes = &TONE[table..table + 51];
    assert!(sizes.iter().all(|size| *size < 0x80));
    let mut sound = &TONE[TONE.windows(4).position(|kind| kind == b"data").unwrap() + 12 + 4..];
    sizes
        .iter()
        .map(|size| {
            let (packet, rest) = sound.split_at(usize::from(*size));
            sound = rest;
            packet.to_vec()
        })
        .collect()
}

#[test]
fn a_recording_becomes_an_ogg_file_of_the_same_packets() {
    let message = voice_of_caf(TONE).unwrap();
    assert_eq!(message.millis, 1000);
    let packets = packets(&message.ogg);
    // What it is: Opus, one channel, 312 samples to skip, recorded at 48 kHz, as loud as it is.
    let head = &packets[0].0;
    assert_eq!(&head[..8], b"OpusHead");
    assert_eq!((head[8], head[9], head[18]), (1, 1, 0));
    assert_eq!(u16::from_le_bytes([head[10], head[11]]), 312);
    assert_eq!(
        u32::from_le_bytes([head[12], head[13], head[14], head[15]]),
        48_000
    );
    assert_eq!(i16::from_le_bytes([head[16], head[17]]), 0);
    assert!(packets[1].0.starts_with(b"OpusTags"));
    assert_eq!((packets[0].1, packets[1].1), (0, 0));
    // The packets, as they were recorded.
    let sound: Vec<&Vec<u8>> = packets[2..].iter().map(|packet| &packet.0).collect();
    assert_eq!(sound, recorded().iter().collect::<Vec<_>>());
    // A page of a second, and the rest: the first counts its 50 packets of 960 samples,
    // the last says where the sound ends, 648 samples before the end of its packet.
    assert_eq!(packets[2 + 49].1, 48_000);
    let last = packets.last().unwrap();
    assert_eq!((last.1, last.2), (312 + 48_000, true));
    assert!(packets[..packets.len() - 1].iter().all(|packet| !packet.2));
}

#[test]
fn two_voice_messages_are_two_streams() {
    let serial = |ogg: &[u8]| u32::from_le_bytes([ogg[14], ogg[15], ogg[16], ogg[17]]);
    let (one, other) = (voice_of_caf(TONE).unwrap(), voice_of_caf(TONE).unwrap());
    assert_ne!(serial(&one.ogg), serial(&other.ogg));
}

#[test]
fn what_is_no_recording_in_opus_is_refused() {
    assert!(matches!(voice_of_caf(b""), Err(Error::NotOpus(_))));
    assert!(matches!(
        voice_of_caf(b"RIFF....WAVEfmt "),
        Err(Error::NotOpus(_))
    ));
    // A Core Audio file of plain samples: the same file, saying "lpcm".
    let mut plain = TONE.to_vec();
    let at = plain.windows(4).position(|kind| kind == b"opus").unwrap();
    plain[at..at + 4].copy_from_slice(b"lpcm");
    assert!(matches!(voice_of_caf(&plain), Err(Error::NotOpus(_))));
    // One with no packets in it: stopped as soon as it began.
    let mut none = TONE.to_vec();
    let at = none.windows(4).position(|kind| kind == b"pakt").unwrap() + 12;
    none[at..at + 8].copy_from_slice(&0i64.to_be_bytes());
    assert_eq!(voice_of_caf(&none).unwrap_err(), Error::Nothing);
}

#[test]
fn a_recording_cut_short_or_spoilt_does_no_harm() {
    // Cut off anywhere: an error, never a panic, never a voice message of half a file.
    for length in 0..TONE.len() {
        assert!(voice_of_caf(&TONE[..length]).is_err(), "cut at {length}");
    }
    // And with a byte of it turned over, anywhere: an error or a voice message, no panic.
    for at in 0..TONE.len() {
        let mut spoilt = TONE.to_vec();
        spoilt[at] ^= 0xff;
        let _ = voice_of_caf(&spoilt);
    }
}
