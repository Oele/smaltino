// Writes an MP4 file: the tracks of a video made smaller (H.264 pictures, AAC or Opus sound),
// with everything that says where the samples are (`moov`) before the samples themselves
// (`mdat`), so that a player can begin before the whole file has come.
//
// Only what such a file needs: one sample description per track, no fragments. The samples
// are held until the end; they are what was encoded, a few megabytes a minute at 720p.

/** One encoded sample: its bytes, how long it lasts and, for pictures, whether it begins anew. */
export interface Sample {
  data: Uint8Array;
  /** In the track's timescale. */
  duration: number;
  /** How much later than it is decoded the sample is shown, in the track's timescale. */
  shownLater?: number;
  key: boolean;
}

export interface Track {
  kind: "video" | "audio";
  /** Units of time in a second, for this track's durations. */
  timescale: number;
  /** The sample description (`avc1`, `mp4a`, `Opus`), a box of its own. */
  entry: Uint8Array;
  samples: Sample[];
  /** How long after the file's start the track's first sample is shown, in microseconds. */
  delay: number;
  /**
   * Where in the track's own time it begins to be shown, in its timescale: later than its
   * first sample is decoded where pictures are shown out of the order they are decoded in.
   */
  start?: number;
  /** A video's size, in pixels. */
  width?: number;
  height?: number;
}

/** The timescale of the movie as a whole: milliseconds. */
const MOVIE_TIMESCALE = 1000;
/** How much of a track goes into one run of samples before the other track's turn, in seconds. */
const CHUNK_SECONDS = 0.5;

/** The whole file, as a Blob of its parts (the samples are not copied once more). */
export function writeMp4(tracks: Track[]): Blob {
  const chunks = interleave(tracks);
  const ftyp = box("ftyp", ascii("isom"), u32(0x200), ascii("isom"), ascii("iso2"), ascii("avc1"), ascii("mp41"));
  const mdatSize = chunks.reduce((sum, chunk) => sum + chunk.bytes, 0);
  const large = mdatSize + 8 > 0xffffffff;
  const mdatHeader = large ? concat(u32(1), ascii("mdat"), u64(mdatSize + 16)) : concat(u32(mdatSize + 8), ascii("mdat"));
  // The offsets depend on how large `moov` is, which does not depend on the offsets.
  const wide = large || ftyp.length + mdatSize > 0xfffff000;
  const moovSize = moov(tracks, chunks, 0, wide).length;
  const base = ftyp.length + moovSize + mdatHeader.length;
  const parts: BlobPart[] = [ftyp, moov(tracks, chunks, base, wide), mdatHeader];
  for (const chunk of chunks) {
    const samples = tracks[chunk.track]!.samples;
    for (let i = chunk.first; i < chunk.first + chunk.count; i += 1) parts.push(samples[i]!.data as Uint8Array<ArrayBuffer>);
  }
  return new Blob(parts, { type: "video/mp4" });
}

interface Chunk {
  track: number;
  first: number;
  count: number;
  /** Where its samples begin among the samples of the file, in bytes from the first. */
  offset: number;
  bytes: number;
}

/** The samples in runs of about half a second, one track's and then the other's, by time. */
function interleave(tracks: Track[]): Chunk[] {
  const next = tracks.map(() => 0);
  const time = tracks.map((track) => track.delay / 1e6);
  const chunks: Chunk[] = [];
  let offset = 0;
  for (;;) {
    let track = -1;
    for (const [index, one] of tracks.entries()) {
      if (next[index]! < one.samples.length && (track < 0 || time[index]! < time[track]!)) track = index;
    }
    if (track < 0) return chunks;
    const { samples, timescale } = tracks[track]!;
    const until = time[track]! + CHUNK_SECONDS;
    const chunk: Chunk = { track, first: next[track]!, count: 0, offset, bytes: 0 };
    while (next[track]! < samples.length && (chunk.count === 0 || time[track]! < until)) {
      const sample = samples[next[track]!]!;
      chunk.count += 1;
      chunk.bytes += sample.data.length;
      time[track] = time[track]! + sample.duration / timescale;
      next[track] = next[track]! + 1;
    }
    offset += chunk.bytes;
    chunks.push(chunk);
  }
}

function moov(tracks: Track[], chunks: Chunk[], base: number, wide: boolean): Uint8Array<ArrayBuffer> {
  const lengths = tracks.map((track) => Math.round(track.delay / 1000) + Math.round((total(track) / track.timescale) * MOVIE_TIMESCALE));
  const mvhd = fullBox(
    "mvhd",
    0,
    0,
    u32(0),
    u32(0),
    u32(MOVIE_TIMESCALE),
    u32(Math.max(0, ...lengths)),
    u32(0x00010000),
    u16(0x0100),
    zeros(10),
    matrix(),
    zeros(24),
    u32(tracks.length + 1),
  );
  return box("moov", mvhd, ...tracks.map((track, index) => trak(track, index, chunks, base, wide)));
}

function total(track: Track): number {
  return track.samples.reduce((sum, sample) => sum + sample.duration, 0);
}

function trak(track: Track, index: number, chunks: Chunk[], base: number, wide: boolean): Uint8Array {
  const video = track.kind === "video";
  const length = total(track);
  const shownFor = Math.round((length / track.timescale) * MOVIE_TIMESCALE);
  const delay = Math.round(track.delay / 1000);
  const tkhd = fullBox(
    "tkhd",
    0,
    3,
    u32(0),
    u32(0),
    u32(index + 1),
    u32(0),
    u32(delay + shownFor),
    zeros(8),
    u16(0),
    u16(0),
    u16(video ? 0 : 0x0100),
    u16(0),
    matrix(),
    u32((track.width ?? 0) * 0x10000),
    u32((track.height ?? 0) * 0x10000),
  );
  // A track that begins later than the file does waits by an empty edit first; one whose
  // first picture is shown later than it is decoded is shown from that picture on.
  const start = track.start ?? 0;
  const edits = [
    ...(delay > 0 ? [concat(u32(delay), i32(-1), u32(0x00010000))] : []),
    concat(u32(shownFor), i32(start), u32(0x00010000)),
  ];
  const edts = delay > 0 || start > 0 ? box("edts", fullBox("elst", 0, 0, u32(edits.length), ...edits)) : new Uint8Array();
  const mdhd = fullBox("mdhd", 0, 0, u32(0), u32(0), u32(track.timescale), u32(length), u16(0x55c4), u16(0));
  const hdlr = fullBox("hdlr", 0, 0, u32(0), ascii(video ? "vide" : "soun"), zeros(12), ascii(video ? "VideoHandler\0" : "SoundHandler\0"));
  const header = video ? fullBox("vmhd", 0, 1, zeros(8)) : fullBox("smhd", 0, 0, zeros(4));
  const dinf = box("dinf", fullBox("dref", 0, 0, u32(1), fullBox("url ", 0, 1)));
  const minf = box("minf", header, dinf, stbl(track, index, chunks, base, wide));
  return box("trak", tkhd, edts, box("mdia", mdhd, hdlr, minf));
}

function stbl(track: Track, index: number, chunks: Chunk[], base: number, wide: boolean): Uint8Array {
  const { samples } = track;
  const stsd = fullBox("stsd", 0, 0, u32(1), track.entry);
  // Durations and how much later samples are shown, each as runs of equal values.
  const stts = fullBox("stts", 0, 0, runs(samples.map((sample) => sample.duration)));
  const later = samples.map((sample) => sample.shownLater ?? 0);
  const ctts = later.some((value) => value !== 0) ? fullBox("ctts", 0, 0, runs(later)) : new Uint8Array();
  const keys = samples.flatMap((sample, i) => (sample.key ? [i + 1] : []));
  const stss = track.kind === "video" && keys.length < samples.length ? fullBox("stss", 0, 0, u32(keys.length), ...keys.map(u32)) : new Uint8Array();
  const own = chunks.filter((chunk) => chunk.track === index);
  const stscRuns: [number, number][] = [];
  for (const [i, chunk] of own.entries()) {
    if (stscRuns.at(-1)?.[1] !== chunk.count) stscRuns.push([i + 1, chunk.count]);
  }
  const stsc = fullBox("stsc", 0, 0, u32(stscRuns.length), ...stscRuns.map(([first, count]) => concat(u32(first), u32(count), u32(1))));
  const stsz = fullBox("stsz", 0, 0, u32(0), u32(samples.length), ...samples.map((sample) => u32(sample.data.length)));
  const stco = wide
    ? fullBox("co64", 0, 0, u32(own.length), ...own.map((chunk) => u64(base + chunk.offset)))
    : fullBox("stco", 0, 0, u32(own.length), ...own.map((chunk) => u32(base + chunk.offset)));
  return box("stbl", stsd, stts, ctts, stss, stsc, stsz, stco);
}

/** A table of runs of equal values: how many entries, then each run's length and value. */
function runs(values: number[]): Uint8Array {
  const found: [number, number][] = [];
  for (const value of values) {
    const last = found.at(-1);
    if (last && last[1] === value) last[0] += 1;
    else found.push([1, value]);
  }
  return concat(u32(found.length), ...found.map(([count, value]) => concat(u32(count), u32(value))));
}

/** The description of H.264 pictures, around the encoder's own (`avcC`). */
export function avc1(width: number, height: number, avcC: Uint8Array): Uint8Array {
  return box(
    "avc1",
    zeros(6),
    u16(1),
    zeros(16),
    u16(width),
    u16(height),
    u32(0x00480000),
    u32(0x00480000),
    u32(0),
    u16(1),
    zeros(32),
    u16(0x0018),
    u16(0xffff),
    box("avcC", avcC),
  );
}

/** The description of AAC sound, around the decoder's configuration it starts from (AudioSpecificConfig). */
export function mp4a(sampleRate: number, channels: number, config: Uint8Array, bitrate: number): Uint8Array {
  const decoderConfig = descriptor(4, concat(u8(0x40), u8((5 << 2) | 1), zeros(3), u32(bitrate), u32(bitrate), descriptor(5, config)));
  const esds = fullBox("esds", 0, 0, descriptor(3, concat(u16(0), u8(0), decoderConfig, descriptor(6, u8(2)))));
  return box("mp4a", ...audioEntry(sampleRate, channels), esds);
}

/**
 * The description of Opus sound (as "Opus in ISOBMFF" has it), from the head of an Ogg Opus
 * stream that the encoder gives (`OpusHead`, its numbers little-endian; here big-endian).
 */
export function opus(channels: number, opusHead: Uint8Array | undefined): Uint8Array {
  const head = opusHead && opusHead.length >= 19 ? new DataView(opusHead.buffer, opusHead.byteOffset, opusHead.byteLength) : undefined;
  const preSkip = head ? head.getUint16(10, true) : 312;
  const inputRate = head ? head.getUint32(12, true) : 48000;
  const gain = head ? head.getInt16(16, true) : 0;
  const family = head ? head.getUint8(18) : 0;
  const mapping = family !== 0 && opusHead ? opusHead.subarray(19, 21 + channels) : new Uint8Array();
  const dOps = box("dOps", u8(0), u8(channels), u16(preSkip), u32(inputRate), u16(gain & 0xffff), u8(family), mapping);
  return box("Opus", ...audioEntry(48000, channels), dOps);
}

function audioEntry(sampleRate: number, channels: number): Uint8Array[] {
  return [zeros(6), u16(1), zeros(8), u16(channels), u16(16), u16(0), u16(0), u32(sampleRate <= 0xffff ? sampleRate * 0x10000 : 0)];
}

/** An MPEG-4 descriptor: its tag, its length (in as many bytes as it takes) and its contents. */
function descriptor(tag: number, contents: Uint8Array): Uint8Array<ArrayBuffer> {
  const length: number[] = [];
  let rest = contents.length;
  do {
    length.unshift(rest & 0x7f);
    rest >>= 7;
  } while (rest > 0);
  for (let i = 0; i < length.length - 1; i += 1) length[i]! |= 0x80;
  return concat(u8(tag), new Uint8Array(length), contents);
}

/** The identity matrix: a track shown as it is. */
function matrix(): Uint8Array<ArrayBuffer> {
  return concat(u32(0x00010000), u32(0), u32(0), u32(0), u32(0x00010000), u32(0), u32(0), u32(0), u32(0x40000000));
}

function box(type: string, ...contents: Uint8Array[]): Uint8Array<ArrayBuffer> {
  const body = concat(...contents);
  return concat(u32(body.length + 8), ascii(type), body);
}

function fullBox(type: string, version: number, flags: number, ...contents: Uint8Array[]): Uint8Array<ArrayBuffer> {
  return box(type, u32((version << 24) | flags), ...contents);
}

function concat(...parts: Uint8Array[]): Uint8Array<ArrayBuffer> {
  const out = new Uint8Array(parts.reduce((sum, part) => sum + part.length, 0));
  let at = 0;
  for (const part of parts) {
    out.set(part, at);
    at += part.length;
  }
  return out;
}

function ascii(text: string): Uint8Array<ArrayBuffer> {
  return Uint8Array.from(text, (c) => c.charCodeAt(0));
}

function zeros(n: number): Uint8Array<ArrayBuffer> {
  return new Uint8Array(n);
}

function u8(value: number): Uint8Array<ArrayBuffer> {
  return Uint8Array.of(value);
}

function u16(value: number): Uint8Array<ArrayBuffer> {
  const out = new Uint8Array(2);
  new DataView(out.buffer).setUint16(0, value);
  return out;
}

function u32(value: number): Uint8Array<ArrayBuffer> {
  const out = new Uint8Array(4);
  new DataView(out.buffer).setUint32(0, value >>> 0);
  return out;
}

function i32(value: number): Uint8Array<ArrayBuffer> {
  const out = new Uint8Array(4);
  new DataView(out.buffer).setInt32(0, value);
  return out;
}

function u64(value: number): Uint8Array<ArrayBuffer> {
  const out = new Uint8Array(8);
  new DataView(out.buffer).setBigUint64(0, BigInt(value));
  return out;
}
