// What a picture, a sound or a video says about where, when and by whom it was made, taken
// out of it before it is sent: the camera's notes (EXIF, with the place among them), XMP and
// IPTC, comments, tags of sounds, and the place and dates of videos, with their tracks of
// timed metadata (where it was, moment by moment). Losslessly: the parts that hold such notes
// are dropped, or blanked where the file must keep its length (MP4 and its kin, Matroska),
// and nothing of the picture or the sound is coded again, so that quality, frames, timing and
// transparency stay as they were.
//
// The same on Android (ui/MediaMetadata.kt) and iOS (MediaPrivacy/MediaMetadata.swift); the
// sample files in tests/fixtures/metadata are stripped by the tests of all three.
//
// Written from the formats' own specifications: JPEG (ITU T.81, JFIF, Exif 2.32), PNG (third
// edition), GIF89a, WebP's RIFF container, BMP, ISO/IEC 14496-12 (MP4, MOV, M4A, HEIF, AVIF;
// timed metadata, movie fragments) with the QuickTime File Format (boxed timed metadata) and
// 23008-12 (HEIF items), RIFF WAVE, Ogg (RFC 3533) with Opus (RFC 7845) and Vorbis I,
// ID3v2/ID3v1/APEv2, FLAC (RFC 9639) and Matroska/EBML (RFC 8794, RFC 9559).

/** Seen in every text field of the samples; not used here, for the tests. */
export const SAMPLE_MARK = "PRIVATE-MARKER";

/**
 * `bytes` without their private metadata, if they are a kind of file this knows; as they are
 * otherwise, and where they are not as their kind says they should be. May change `bytes`
 * themselves (the kinds that keep their length) and give them back.
 *
 * A JPEG, PNG or WebP picture whose orientation note says it is to be turned keeps that note
 * alone, so that it is still shown upright; the apps put such a photo upright before this,
 * where they can.
 */
export function withoutMetadata(bytes: Uint8Array): Uint8Array {
  try {
    return stripped(bytes) ?? bytes;
  } catch {
    // Something read beyond the end: not what its first bytes said it was.
    return bytes;
  }
}

/** The orientation a JPEG, PNG or WebP picture's EXIF note gives (1 to 8), or 1 for none. */
export function orientationOf(bytes: Uint8Array): number {
  try {
    const exif = isJpeg(bytes) ? jpegExif(bytes) : isPng(bytes) ? pngExif(bytes) : isRiff(bytes, "WEBP") ? webpExif(bytes) : undefined;
    return exif ? tiffOrientation(tiffOf(exif)) : 1;
  } catch {
    return 1;
  }
}

function stripped(b: Uint8Array): Uint8Array | undefined {
  if (isJpeg(b)) return jpeg(b);
  if (isPng(b)) return png(b);
  if (ascii(b, 0, 6) === "GIF87a" || ascii(b, 0, 6) === "GIF89a") return gif(b);
  if (isRiff(b, "WEBP")) return webp(b);
  if (isRiff(b, "WAVE")) return wave(b);
  if (ascii(b, 0, 4) === "OggS") return ogg(b);
  if (ascii(b, 0, 4) === "fLaC") return flac(b);
  if (ascii(b, 0, 3) === "ID3") return id3(b);
  if (b.length > 4 && b[0] === 0x1a && b[1] === 0x45 && b[2] === 0xdf && b[3] === 0xa3) return matroska(b);
  if (isBmff(b)) return bmff(b);
  if (isBmp(b)) return bmp(b);
  if (isMpegAudio(b)) return withoutTail(b);
  return undefined;
}

// ---- Reading and writing -------------------------------------------------------------------

function ascii(b: Uint8Array, at: number, length: number): string {
  let s = "";
  for (let i = at; i < at + length && i < b.length; i++) s += String.fromCharCode(b[i]!);
  return s;
}

function u16be(b: Uint8Array, at: number): number {
  return (byte(b, at) << 8) | byte(b, at + 1);
}

function u32be(b: Uint8Array, at: number): number {
  return ((byte(b, at) << 24) | (byte(b, at + 1) << 16) | (byte(b, at + 2) << 8) | byte(b, at + 3)) >>> 0;
}

function u16le(b: Uint8Array, at: number): number {
  return byte(b, at) | (byte(b, at + 1) << 8);
}

function u32le(b: Uint8Array, at: number): number {
  return (byte(b, at) | (byte(b, at + 1) << 8) | (byte(b, at + 2) << 16) | (byte(b, at + 3) << 24)) >>> 0;
}

/** A big-endian number of `size` bytes (0 to 8), as far as a number holds it exactly. */
function uintbe(b: Uint8Array, at: number, size: number): number {
  let n = 0;
  for (let i = 0; i < size; i++) n = n * 256 + byte(b, at + i);
  return n;
}

/** The byte at `at`; throws beyond the end (withoutMetadata then gives the bytes as they were). */
function byte(b: Uint8Array, at: number): number {
  const value = b[at];
  if (value === undefined) throw new RangeError("beyond the end");
  return value;
}

function putU32le(b: Uint8Array, at: number, n: number): void {
  b[at] = n & 0xff;
  b[at + 1] = (n >>> 8) & 0xff;
  b[at + 2] = (n >>> 16) & 0xff;
  b[at + 3] = (n >>> 24) & 0xff;
}

function putU32be(b: Uint8Array, at: number, n: number): void {
  b[at] = (n >>> 24) & 0xff;
  b[at + 1] = (n >>> 16) & 0xff;
  b[at + 2] = (n >>> 8) & 0xff;
  b[at + 3] = n & 0xff;
}

function zero(b: Uint8Array, from: number, to: number): void {
  b.fill(0, Math.max(0, from), Math.min(b.length, to));
}

/** Pieces of a file being made again, joined at the end. */
class Out {
  private parts: Uint8Array[] = [];
  length = 0;
  add(part: Uint8Array): void {
    this.parts.push(part);
    this.length += part.length;
  }
  bytes(): Uint8Array {
    const all = new Uint8Array(this.length);
    let at = 0;
    for (const part of this.parts) {
      all.set(part, at);
      at += part.length;
    }
    return all;
  }
}

function latin1(s: string): Uint8Array {
  return Uint8Array.from(s, (c) => c.charCodeAt(0));
}

// ---- EXIF orientation ------------------------------------------------------------------------

/** The orientation in a TIFF structure's first directory (as EXIF is), or 1. */
function tiffOrientation(tiff: Uint8Array): number {
  const little = ascii(tiff, 0, 2) === "II";
  if (!little && ascii(tiff, 0, 2) !== "MM") return 1;
  const u16 = (at: number) => (little ? u16le(tiff, at) : u16be(tiff, at));
  const u32 = (at: number) => (little ? u32le(tiff, at) : u32be(tiff, at));
  if (u16(2) !== 42) return 1;
  const directory = u32(4);
  const entries = u16(directory);
  for (let i = 0; i < entries; i++) {
    const entry = directory + 2 + i * 12;
    if (u16(entry) === 0x0112 && u16(entry + 2) === 3) {
      const value = u16(entry + 8);
      return value >= 1 && value <= 8 ? value : 1;
    }
  }
  return 1;
}

/** A TIFF structure that says only the orientation, as EXIF: all that is kept of a turned picture's notes. */
function orientationTiff(orientation: number): Uint8Array {
  // "MM", 42, the first directory at 8; one entry: 0x0112, SHORT, one, the value; no next.
  return Uint8Array.of(0x4d, 0x4d, 0, 42, 0, 0, 0, 8, 0, 1, 0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, orientation, 0, 0, 0, 0, 0, 0);
}

/** The TIFF in an EXIF block that may start with "Exif\0\0". */
function tiffOf(exif: Uint8Array): Uint8Array {
  return ascii(exif, 0, 4) === "Exif" && exif[4] === 0 ? exif.subarray(6) : exif;
}

// ---- JPEG ------------------------------------------------------------------------------------

function isJpeg(b: Uint8Array): boolean {
  return b.length > 3 && b[0] === 0xff && b[1] === 0xd8 && b[2] === 0xff;
}

/** The segments of a JPEG up to its first scan: marker, start and end of each (with its marker). */
function* jpegSegments(b: Uint8Array): Generator<{ marker: number; start: number; end: number }> {
  let i = 2;
  while (i + 3 < b.length) {
    if (b[i] !== 0xff) return;
    while (b[i + 1] === 0xff) i++;
    const marker = byte(b, i + 1);
    if (marker === 0xd9 || marker === 0xda) return;
    if ((marker >= 0xd0 && marker <= 0xd7) || marker === 0x01) {
      i += 2;
      continue;
    }
    const end = i + 2 + u16be(b, i + 2);
    yield { marker, start: i, end };
    i = end;
  }
}

function jpegExif(b: Uint8Array): Uint8Array | undefined {
  for (const { marker, start, end } of jpegSegments(b)) {
    if (marker === 0xe1 && ascii(b, start + 4, 4) === "Exif") return b.subarray(start + 10, end);
  }
  return undefined;
}

/**
 * A JPEG without its APP segments other than JFIF, the colour profile and Adobe's (which
 * says how its colours are coded), without comments, and without what follows its end (the
 * other pictures of an MPF file: depth, a gain map, a camera maker's own data).
 */
function jpeg(b: Uint8Array): Uint8Array | undefined {
  const out = new Out();
  out.add(b.subarray(0, 2));
  let i = 2;
  for (;;) {
    if (i >= b.length) break;
    if (b[i] !== 0xff) return undefined;
    while (b[i + 1] === 0xff) i++;
    const marker = byte(b, i + 1);
    if (marker === 0xd9) {
      out.add(b.subarray(i, i + 2));
      break;
    }
    if ((marker >= 0xd0 && marker <= 0xd7) || marker === 0x01) {
      out.add(b.subarray(i, i + 2));
      i += 2;
      continue;
    }
    const end = i + 2 + u16be(b, i + 2);
    if (end > b.length) return undefined;
    const payload = i + 4;
    if (marker === 0xe1) {
      // EXIF (with the place, the camera, the times, a small copy), XMP: all of it, but a
      // turned picture's orientation.
      if (ascii(b, payload, 4) === "Exif") {
        const orientation = tiffOrientation(b.subarray(payload + 6, end));
        if (orientation !== 1) {
          const tiff = orientationTiff(orientation);
          const segment = new Uint8Array(4 + 6 + tiff.length);
          segment.set([0xff, 0xe1, 0, 2 + 6 + tiff.length]);
          segment.set(latin1("Exif\0\0"), 4);
          segment.set(tiff, 10);
          out.add(segment);
        }
      }
    } else if (
      (marker === 0xe0 && ascii(b, payload, 5) === "JFIF\0") ||
      (marker === 0xe2 && ascii(b, payload, 12) === "ICC_PROFILE\0") ||
      (marker === 0xee && ascii(b, payload, 5) === "Adobe") ||
      ((marker < 0xe0 || marker > 0xef) && marker !== 0xfe)
    ) {
      out.add(b.subarray(i, end));
    }
    i = end;
    if (marker === 0xda) {
      // The coded picture, to the next marker: 0xff 0x00 is a 0xff of the picture, and the
      // restart markers are part of it.
      const from = i;
      while (i < b.length) {
        if (b[i] !== 0xff) {
          i++;
          continue;
        }
        let next = i + 1;
        while (b[next] === 0xff) next++;
        if (next >= b.length) {
          i = b.length;
          break;
        }
        const after = b[next]!;
        if (after === 0 || (after >= 0xd0 && after <= 0xd7)) {
          i = next + 1;
          continue;
        }
        break;
      }
      out.add(b.subarray(from, i));
    }
  }
  return out.bytes();
}

// ---- PNG -------------------------------------------------------------------------------------

function isPng(b: Uint8Array): boolean {
  return b.length > 8 && ascii(b, 1, 3) === "PNG" && b[0] === 0x89 && b[4] === 0x0d && b[5] === 0x0a && b[6] === 0x1a && b[7] === 0x0a;
}

/** The chunks a PNG keeps besides its critical ones: how it is drawn, its colours, its frames. */
const PNG_KEPT = new Set(["tRNS", "gAMA", "cHRM", "sRGB", "iCCP", "cICP", "mDCv", "cLLi", "sBIT", "bKGD", "hIST", "sPLT", "pHYs", "acTL", "fcTL", "fdAT"]);

function pngExif(b: Uint8Array): Uint8Array | undefined {
  for (let i = 8; i + 12 <= b.length; ) {
    const length = u32be(b, i);
    if (ascii(b, i + 4, 4) === "eXIf") return b.subarray(i + 8, i + 8 + length);
    i += 12 + length;
  }
  return undefined;
}

/** A PNG without its words (tEXt, zTXt, iTXt), EXIF, time and other notes. */
function png(b: Uint8Array): Uint8Array | undefined {
  const out = new Out();
  out.add(b.subarray(0, 8));
  let i = 8;
  while (i + 12 <= b.length) {
    const length = u32be(b, i);
    const kind = ascii(b, i + 4, 4);
    const end = i + 12 + length;
    if (end > b.length) return undefined;
    const critical = (b[i + 4]! & 0x20) === 0;
    if (critical || PNG_KEPT.has(kind)) {
      out.add(b.subarray(i, end));
    } else if (kind === "eXIf") {
      const orientation = tiffOrientation(tiffOf(b.subarray(i + 8, i + 8 + length)));
      if (orientation !== 1) out.add(pngChunk("eXIf", orientationTiff(orientation)));
    }
    i = end;
    if (kind === "IEND") break;
  }
  return out.bytes();
}

function pngChunk(kind: string, data: Uint8Array): Uint8Array {
  const chunk = new Uint8Array(12 + data.length);
  putU32be(chunk, 0, data.length);
  chunk.set(latin1(kind), 4);
  chunk.set(data, 8);
  putU32be(chunk, 8 + data.length, crc32(chunk.subarray(4, 8 + data.length)));
  return chunk;
}

let CRC32: Uint32Array | undefined;

/** The CRC of PNG (and zlib). */
function crc32(data: Uint8Array): number {
  if (!CRC32) {
    CRC32 = new Uint32Array(256);
    for (let n = 0; n < 256; n++) {
      let c = n;
      for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
      CRC32[n] = c >>> 0;
    }
  }
  let crc = 0xffffffff;
  for (const value of data) crc = CRC32[(crc ^ value) & 0xff]! ^ (crc >>> 8);
  return (crc ^ 0xffffffff) >>> 0;
}

// ---- GIF -------------------------------------------------------------------------------------

/** After `at`, the end of a run of sub-blocks (past its empty one). */
function subBlocksEnd(b: Uint8Array, at: number): number {
  let i = at;
  for (;;) {
    const size = byte(b, i);
    i += 1 + size;
    if (size === 0) return i;
  }
}

/**
 * A GIF without its comments and its application blocks (XMP, a program's own), but the one
 * that says how often it plays (NETSCAPE2.0, or ANIMEXTS1.0, which says the same); every
 * frame, with its timing, as it was.
 */
function gif(b: Uint8Array): Uint8Array | undefined {
  const out = new Out();
  const packed = byte(b, 10);
  let i = 13 + (packed & 0x80 ? 3 << ((packed & 7) + 1) : 0);
  out.add(b.subarray(0, i));
  for (;;) {
    // (Some programs leave out the trailer at the end.)
    const kind = i < b.length ? byte(b, i) : 0x3b;
    if (kind === 0x3b) {
      out.add(i < b.length ? b.subarray(i, i + 1) : Uint8Array.of(0x3b));
      break;
    }
    if (kind === 0x2c) {
      const local = byte(b, i + 9);
      const data = i + 10 + (local & 0x80 ? 3 << ((local & 7) + 1) : 0);
      const end = subBlocksEnd(b, data + 1);
      out.add(b.subarray(i, end));
      i = end;
    } else if (kind === 0x21) {
      const label = byte(b, i + 1);
      const end = subBlocksEnd(b, i + 2);
      const loop = label === 0xff && byte(b, i + 2) === 11 && ["NETSCAPE2.0", "ANIMEXTS1.0"].includes(ascii(b, i + 3, 11));
      // A frame's timing and what is drawn: kept; comments and other applications' blocks not.
      if (label === 0xf9 || label === 0x01 || loop) out.add(b.subarray(i, end));
      i = end;
    } else {
      return undefined;
    }
  }
  return out.bytes();
}

// ---- RIFF: WebP and WAVE ---------------------------------------------------------------------

function isRiff(b: Uint8Array, form: string): boolean {
  return b.length >= 12 && ascii(b, 0, 4) === "RIFF" && ascii(b, 8, 4) === form;
}

/** The chunks of a RIFF file: their kind, where they start and end (padding included). */
function* riffChunks(b: Uint8Array): Generator<{ kind: string; start: number; size: number; end: number }> {
  // (A file written as it was recorded may say 0, or more than there is.)
  const said = 8 + u32le(b, 4);
  const last = said < 12 ? b.length : Math.min(b.length, said);
  let i = 12;
  while (i + 8 <= last) {
    const size = u32le(b, i + 4);
    const end = Math.min(last, i + 8 + size + (size & 1));
    yield { kind: ascii(b, i, 4), start: i, size, end };
    i = end;
  }
}

function riff(form: string, chunks: Uint8Array[]): Uint8Array {
  const length = chunks.reduce((sum, chunk) => sum + chunk.length, 12);
  const out = new Uint8Array(length);
  out.set(latin1("RIFF"), 0);
  putU32le(out, 4, length - 8);
  out.set(latin1(form), 8);
  let at = 12;
  for (const chunk of chunks) {
    out.set(chunk, at);
    at += chunk.length;
  }
  return out;
}

function riffChunk(kind: string, data: Uint8Array): Uint8Array {
  const chunk = new Uint8Array(8 + data.length + (data.length & 1));
  chunk.set(latin1(kind), 0);
  putU32le(chunk, 4, data.length);
  chunk.set(data, 8);
  return chunk;
}

function webpExif(b: Uint8Array): Uint8Array | undefined {
  for (const chunk of riffChunks(b)) {
    if (chunk.kind === "EXIF") return tiffOf(b.subarray(chunk.start + 8, chunk.start + 8 + chunk.size));
  }
  return undefined;
}

/** A WebP picture without its EXIF and XMP; its frames (ANIM, ANMF), transparency and colour profile kept. */
function webp(b: Uint8Array): Uint8Array | undefined {
  const kept: Uint8Array[] = [];
  let header: Uint8Array | undefined;
  let orientation = 1;
  for (const chunk of riffChunks(b)) {
    if (chunk.kind === "VP8X") {
      header = b.slice(chunk.start, chunk.end);
      kept.push(header);
    } else if (["VP8 ", "VP8L", "ICCP", "ANIM", "ANMF", "ALPH"].includes(chunk.kind)) {
      kept.push(b.subarray(chunk.start, chunk.end));
    } else if (chunk.kind === "EXIF") {
      orientation = tiffOrientation(tiffOf(b.subarray(chunk.start + 8, chunk.start + 8 + chunk.size)));
    }
  }
  // Without a picture found, it is not what this knows: as it is.
  if (!kept.some((chunk) => ["VP8 ", "VP8L", "ANMF"].includes(ascii(chunk, 0, 4)))) return undefined;
  if (orientation !== 1) kept.push(riffChunk("EXIF", orientationTiff(orientation)));
  if (header) {
    // Its flags: no XMP, and EXIF only for the orientation kept.
    header[8] = (header[8]! & ~0x0c) | (orientation !== 1 ? 0x08 : 0);
  }
  return riff("WEBP", kept);
}

/** The chunks a WAVE file keeps: its sound, how it is coded, and where its cues and loops are. */
const WAVE_KEPT = new Set(["fmt ", "fact", "data", "cue ", "plst", "smpl", "inst"]);

/** A WAVE file without its LIST (INFO: name, artist, date, program; labels), ID3, bext, iXML and XMP chunks. */
function wave(b: Uint8Array): Uint8Array | undefined {
  const kept: Uint8Array[] = [];
  for (const chunk of riffChunks(b)) {
    if (WAVE_KEPT.has(chunk.kind)) kept.push(b.subarray(chunk.start, chunk.end));
  }
  if (!kept.some((chunk) => ascii(chunk, 0, 4) === "data")) return undefined;
  return riff("WAVE", kept);
}

// ---- BMP -------------------------------------------------------------------------------------

function isBmp(b: Uint8Array): boolean {
  return b.length > 30 && b[0] === 0x42 && b[1] === 0x4d && [12, 40, 52, 56, 64, 108, 124].includes(u32le(b, 14));
}

/**
 * A BMP holds no notes, but its fifth version can name a colour profile by a path to a file,
 * which may hold the user's name: such a picture is said to be sRGB instead (as a linked
 * profile is not read by anything that shows a BMP) and the path blanked.
 */
function bmp(b: Uint8Array): Uint8Array | undefined {
  if (u32le(b, 14) < 124 || ascii(b, 14 + 56, 4) !== "KNIL") return undefined;
  b.set(latin1("BGRs"), 14 + 56);
  const at = 14 + u32le(b, 14 + 112);
  zero(b, at, at + u32le(b, 14 + 116));
  putU32le(b, 14 + 112, 0);
  putU32le(b, 14 + 116, 0);
  return b;
}

// ---- ISO base media: MP4, MOV, M4A, 3GP, HEIF, AVIF --------------------------------------------

const BMFF_FIRST = new Set(["ftyp", "moov", "mdat", "free", "skip", "wide", "pnot"]);

function isBmff(b: Uint8Array): boolean {
  return b.length >= 12 && BMFF_FIRST.has(ascii(b, 4, 4));
}

const XMP_UUID = [0xbe, 0x7a, 0xcf, 0xcb, 0x97, 0xa9, 0x42, 0xe8, 0x9c, 0x71, 0x99, 0x94, 0x91, 0xe3, 0xaf, 0xac];

/** The boxes between `from` and `to`: kind, start, where their contents start, end. */
function* boxes(b: Uint8Array, from: number, to: number): Generator<{ kind: string; start: number; body: number; end: number }> {
  let i = from;
  while (i + 8 <= to) {
    let size = u32be(b, i);
    let body = i + 8;
    if (size === 1) {
      size = uintbe(b, i + 8, 8);
      body = i + 16;
    } else if (size === 0) {
      size = to - i;
    }
    if (size < body - i || i + size > to) return;
    yield { kind: ascii(b, i + 4, 4), start: i, body, end: i + size };
    i += size;
  }
}

/** A box made a `free` one, its contents blanked: what it held is gone, and nothing moves. */
function blank(b: Uint8Array, box: { start: number; body: number; end: number }): void {
  b.set(latin1("free"), box.start + 4);
  zero(b, box.body, box.end);
}

/**
 * MP4 and its kin without their notes: the user data (udta: place, title, artist, the
 * program; iTunes's tags), QuickTime's metadata (meta: place, the device, its software,
 * when), XMP, and the times the movie, its tracks and their media were made and changed;
 * the samples of its tracks of timed metadata (the place, moment by moment); in a HEIF or
 * AVIF picture, its EXIF and XMP items. In place: their boxes become `free` ones of the
 * same length, and samples zeros, so that every offset into the file holds.
 */
function bmff(b: Uint8Array): Uint8Array {
  bmffWalk(b, 0, b.length);
  timedMetadata(b);
  return b;
}

function bmffWalk(b: Uint8Array, from: number, to: number): void {
  for (const box of boxes(b, from, to)) {
    switch (box.kind) {
      case "moov":
      case "trak":
      case "mdia":
      case "minf":
      case "moof":
      case "traf":
        bmffWalk(b, box.body, box.end);
        break;
      case "mvhd":
      case "tkhd":
      case "mdhd": {
        // When it was made and last changed: 32 bits each, or 64 in version 1.
        const wide = b[box.body] === 1;
        zero(b, box.body + 4, box.body + 4 + (wide ? 16 : 8));
        break;
      }
      case "udta":
        blank(b, box);
        break;
      case "meta":
        if (handlerOf(b, box) === "pict") heifItems(b, box);
        else blank(b, box);
        break;
      case "uuid":
        if (XMP_UUID.every((value, index) => b[box.body + index] === value)) blank(b, box);
        break;
      case "free":
      case "skip":
        // What a program left there.
        zero(b, box.body, box.end);
        break;
    }
  }
}

/** Where a `meta` box's children start: after its version and flags (ISO), or at once (QuickTime). */
function metaChildren(b: Uint8Array, meta: { body: number }): number {
  return ascii(b, meta.body + 4, 4) === "hdlr" ? meta.body : meta.body + 4;
}

function handlerOf(b: Uint8Array, meta: { body: number; end: number }): string | undefined {
  for (const box of boxes(b, metaChildren(b, meta), meta.end)) {
    if (box.kind === "hdlr") return ascii(b, box.body + 8, 4);
  }
  return undefined;
}

/** XMP that says nothing. */
const EMPTY_XMP = latin1('<x:xmpmeta xmlns:x="adobe:ns:meta/"/>');

/**
 * The EXIF and XMP items of a HEIF (HEIC, AVIF) picture, blanked where they are kept: EXIF
 * with zeros, XMP with an empty packet and spaces.
 */
function heifItems(b: Uint8Array, meta: { body: number; end: number }): void {
  const notes = new Map<number, number>();
  let iloc: { body: number; end: number } | undefined;
  let idat: { body: number; end: number } | undefined;
  for (const box of boxes(b, metaChildren(b, meta), meta.end)) {
    if (box.kind === "iloc") iloc = box;
    else if (box.kind === "idat") idat = box;
    else if (box.kind === "iinf") {
      const version = byte(b, box.body);
      const first = box.body + 4 + (version === 0 ? 2 : 4);
      for (const entry of boxes(b, first, box.end)) {
        if (entry.kind !== "infe") continue;
        const v = byte(b, entry.body);
        let at = entry.body + 4;
        if (v >= 2) {
          const id = v === 2 ? u16be(b, at) : u32be(b, at);
          at += (v === 2 ? 2 : 4) + 2;
          const type = ascii(b, at, 4);
          at += 4;
          while (byte(b, at) !== 0) at++; // its name
          const content = type === "mime" ? cString(b, at + 1, entry.end) : "";
          if (type === "Exif") notes.set(id, 0);
          else if (/rdf\+xml|xmp/i.test(content)) notes.set(id, 0x20);
        } else {
          const id = u16be(b, at);
          at += 4;
          while (byte(b, at) !== 0) at++;
          if (/rdf\+xml|xmp/i.test(cString(b, at + 1, entry.end))) notes.set(id, 0x20);
        }
      }
    }
  }
  if (!iloc || notes.size === 0) return;
  const version = byte(b, iloc.body);
  let at = iloc.body + 4;
  const offsetSize = byte(b, at) >> 4;
  const lengthSize = byte(b, at) & 15;
  const baseSize = byte(b, at + 1) >> 4;
  const indexSize = version === 1 || version === 2 ? byte(b, at + 1) & 15 : 0;
  at += 2;
  const count = version < 2 ? u16be(b, at) : u32be(b, at);
  at += version < 2 ? 2 : 4;
  for (let item = 0; item < count; item++) {
    const id = version < 2 ? u16be(b, at) : u32be(b, at);
    at += version < 2 ? 2 : 4;
    const method = version === 1 || version === 2 ? u16be(b, at) & 15 : 0;
    if (version === 1 || version === 2) at += 2;
    const reference = u16be(b, at);
    at += 2;
    const base = uintbe(b, at, baseSize);
    at += baseSize;
    const extents = u16be(b, at);
    at += 2;
    for (let e = 0; e < extents; e++) {
      at += indexSize;
      const offset = uintbe(b, at, offsetSize);
      at += offsetSize;
      const length = uintbe(b, at, lengthSize);
      at += lengthSize;
      const fill = notes.get(id);
      if (fill === undefined || reference !== 0 || length === 0) continue;
      const from = method === 0 ? base + offset : method === 1 && idat ? idat.body + base + offset : -1;
      const to = method === 0 ? b.length : idat?.end ?? 0;
      if (from < 0) continue;
      const end = Math.min(to, from + length);
      b.fill(fill, from, end);
      if (fill === 0x20 && end - from >= EMPTY_XMP.length) b.set(EMPTY_XMP, from);
    }
  }
}

function cString(b: Uint8Array, at: number, end: number): string {
  let s = "";
  for (let i = at; i < end && b[i] !== 0; i++) s += String.fromCharCode(b[i]!);
  return s;
}

// ---- Timed metadata tracks of MP4 and MOV ----------------------------------------------------

type Box = { kind: string; start: number; body: number; end: number };

/** Where the media data boxes' contents are: from, to. */
type Data = [number, number][];

/** The media handlers of tracks of timed metadata: ISO's and QuickTime's, and camera motion's. */
const METADATA_HANDLERS = new Set(["meta", "camm"]);

/** Their sample descriptions, whatever the handler: boxed (as an iPhone writes), text, XML, URI, camera motion, GoPro's. */
const METADATA_ENTRIES = new Set(["mebx", "mett", "metx", "urim", "camm", "gpmd"]);

/**
 * A movie's tracks of timed metadata blanked: what a device writes beside the pictures and the
 * sound as it records, moment by moment (an iPhone: where it is, faces, how it is held; a
 * GoPro or a drone: its GPS; a 360° camera: its motion and place). Each sample of such a track
 * is made zeros where it lies, whether the movie's tables (stbl) or its fragments (moof) say
 * where that is, and a boxed track's description loses the names of what it held. The track
 * stays, with as many samples at the same times, so that nothing else moves. Pictures, sound,
 * subtitles, chapters and time codes are left as they are.
 */
function timedMetadata(b: Uint8Array): void {
  // A sample is blanked only within the media data: whatever a table says, no box is touched.
  const data: Data = [];
  let moov: Box | undefined;
  for (const box of boxes(b, 0, b.length)) {
    if (box.kind === "mdat") data.push([box.body, box.end]);
    else if (box.kind === "moov") moov ??= box;
  }
  if (!moov) return;
  const timed = new Set<number>();
  // Each track's sample size in fragments where they say none (trex).
  const sizes = new Map<number, number>();
  for (const box of boxes(b, moov.body, moov.end)) {
    if (box.kind === "trak") {
      const id = timedTrack(b, box, data);
      if (id !== undefined) timed.add(id);
    } else if (box.kind === "mvex") {
      for (const trex of boxes(b, box.body, box.end)) {
        if (trex.kind === "trex") sizes.set(u32be(b, trex.body + 4), u32be(b, trex.body + 16));
      }
    }
  }
  if (timed.size === 0) return;
  for (const box of boxes(b, 0, b.length)) {
    if (box.kind === "moof") fragmentSamples(b, box, timed, sizes, data);
  }
}

/**
 * The ID of a track of timed metadata whose samples are in this file, with those its tables
 * place blanked, and the keys of its boxed descriptions; nothing for any other track.
 */
function timedTrack(b: Uint8Array, trak: Box, data: Data): number | undefined {
  let id: number | undefined;
  let handler = "";
  let local = true;
  let stbl: Box | undefined;
  for (const box of boxes(b, trak.body, trak.end)) {
    // (After its version and flags, and when it was made and changed: 32 bits each, or 64.)
    if (box.kind === "tkhd") id = u32be(b, box.body + (byte(b, box.body) === 1 ? 20 : 12));
    if (box.kind !== "mdia") continue;
    for (const media of boxes(b, box.body, box.end)) {
      if (media.kind === "hdlr") handler = ascii(b, media.body + 8, 4);
      if (media.kind !== "minf") continue;
      for (const part of boxes(b, media.body, media.end)) {
        if (part.kind === "stbl") stbl = part;
        else if (part.kind === "dinf") local = selfContained(b, part);
      }
    }
  }
  if (id === undefined || !stbl) return undefined;
  const tables = new Map<string, Box>();
  for (const box of boxes(b, stbl.body, stbl.end)) if (!tables.has(box.kind)) tables.set(box.kind, box);
  const stsd = tables.get("stsd");
  const entries = stsd ? [...boxes(b, stsd.body + 8, stsd.end)] : [];
  if (!METADATA_HANDLERS.has(handler) && !entries.some((entry) => METADATA_ENTRIES.has(entry.kind))) return undefined;
  for (const entry of entries) if (entry.kind === "mebx") withoutKeys(b, entry);
  // (Samples in another file, which a reference names, are not this file's to blank.)
  if (!local) return undefined;
  tableSamples(b, tables, data);
  return id;
}

/** Whether every data reference of a track says its samples are in this file. */
function selfContained(b: Uint8Array, dinf: Box): boolean {
  for (const dref of boxes(b, dinf.body, dinf.end)) {
    if (dref.kind !== "dref") continue;
    for (const entry of boxes(b, dref.body + 8, dref.end)) if ((byte(b, entry.body + 3) & 1) === 0) return false;
  }
  return true;
}

/**
 * A boxed metadata description (mebx) without the names of what its samples hold (the place,
 * the device's own notes): its key table left empty, and what it held a `free` box of zeros.
 */
function withoutKeys(b: Uint8Array, entry: Box): void {
  // After the sample entry's six reserved bytes and its data reference.
  for (const box of boxes(b, entry.body + 8, entry.end)) {
    if (box.kind !== "keys" || box.body !== box.start + 8 || box.end - box.body < 8) continue;
    putU32be(b, box.start, 8);
    putU32be(b, box.body, box.end - box.body);
    b.set(latin1("free"), box.body + 4);
    zero(b, box.body + 8, box.end);
  }
}

/** Zeros from `from` to `to`, as far as that lies within the media data. */
function blankData(b: Uint8Array, from: number, to: number, data: Data): void {
  for (const [start, end] of data) zero(b, Math.max(from, start), Math.min(to, end));
}

/** How many samples a track has, where their sizes are and in how many bits each (stsz, or stz2); `every` where all are as large. */
type Sizes = { count: number; every: number; first: number; bits: number };

function sampleSizes(b: Uint8Array, box: Box | undefined): Sizes | undefined {
  if (!box) return undefined;
  const count = u32be(b, box.body + 8);
  const first = box.body + 12;
  const every = box.kind === "stsz" ? u32be(b, box.body + 4) : 0;
  const bits = box.kind === "stsz" ? 32 : byte(b, box.body + 7);
  if (bits !== 4 && bits !== 8 && bits !== 16 && bits !== 32) return undefined;
  return { count: every ? count : Math.min(count, Math.floor(((box.end - first) * 8) / bits)), every, first, bits };
}

/** How large the sample `s` is (counting from 0). */
function sizeOf(b: Uint8Array, sizes: Sizes, s: number): number {
  if (sizes.bits === 4) return (byte(b, sizes.first + (s >> 1)) >> (s & 1 ? 0 : 4)) & 15;
  if (sizes.bits === 8) return byte(b, sizes.first + s);
  if (sizes.bits === 16) return u16be(b, sizes.first + s * 2);
  return u32be(b, sizes.first + s * 4);
}

/** The samples a track's tables place blanked: chunk by chunk (stco or co64), so many in each (stsc), each so large. */
function tableSamples(b: Uint8Array, tables: Map<string, Box>, data: Data): void {
  const stsc = tables.get("stsc");
  const stco = tables.get("stco") ?? tables.get("co64");
  const sizes = sampleSizes(b, tables.get("stsz") ?? tables.get("stz2"));
  if (!stsc || !stco || !sizes) return;
  const wide = stco.kind === "co64";
  const chunks = Math.min(u32be(b, stco.body + 4), Math.floor((stco.end - stco.body - 8) / (wide ? 8 : 4)));
  const runs = Math.min(u32be(b, stsc.body + 4), Math.floor((stsc.end - stsc.body - 8) / 12));
  let run = 0;
  let sample = 0;
  for (let chunk = 0; chunk < chunks && runs > 0 && sample < sizes.count; chunk++) {
    // The run this chunk is in: the last that starts at it or before it (counting from 1).
    while (run + 1 < runs && u32be(b, stsc.body + 8 + (run + 1) * 12) <= chunk + 1) run++;
    const each = u32be(b, stsc.body + 8 + run * 12 + 4);
    let at = wide ? uintbe(b, stco.body + 8 + chunk * 8, 8) : u32be(b, stco.body + 8 + chunk * 4);
    if (sizes.every) {
      const these = Math.min(each, sizes.count - sample);
      blankData(b, at, at + Math.min(these, b.length) * Math.min(sizes.every, b.length), data);
      sample += these;
      continue;
    }
    for (let i = 0; i < each && sample < sizes.count; i++, sample++) {
      const size = sizeOf(b, sizes, sample);
      blankData(b, at, at + size, data);
      at += size;
    }
  }
}

/**
 * The samples of tracks of timed metadata in a movie fragment blanked: where each track
 * fragment's runs (trun) put them, from where its header (tfhd) says its data start, with the
 * sizes the runs, the header or the movie (trex) give.
 */
function fragmentSamples(b: Uint8Array, moof: Box, timed: Set<number>, sizes: Map<number, number>, data: Data): void {
  // Without a start of its own, a track fragment's data start where the one before it ended,
  // the first one's at the fragment.
  let end = moof.start;
  for (const traf of boxes(b, moof.body, moof.end)) {
    if (traf.kind !== "traf") continue;
    let base = end;
    let at = base;
    let id = -1;
    let size = 0;
    for (const box of boxes(b, traf.body, traf.end)) {
      if (box.kind === "tfhd") {
        const flags = uintbe(b, box.body + 1, 3);
        id = u32be(b, box.body + 4);
        let field = box.body + 8;
        if (flags & 0x1) {
          base = uintbe(b, field, 8);
          field += 8;
        } else if (flags & 0x20000) {
          base = moof.start;
        }
        if (flags & 0x2) field += 4;
        if (flags & 0x8) field += 4;
        size = flags & 0x10 ? u32be(b, field) : (sizes.get(id) ?? 0);
        at = base;
      } else if (box.kind === "trun") {
        const flags = uintbe(b, box.body + 1, 3);
        const count = u32be(b, box.body + 4);
        let field = box.body + 8;
        if (flags & 0x1) {
          at = base + (u32be(b, field) | 0);
          field += 4;
        }
        if (flags & 0x4) field += 4;
        const blank = timed.has(id);
        if (!(flags & 0x200)) {
          // All as large as the header or the movie says.
          const length = Math.min(count, b.length) * Math.min(size, b.length);
          if (blank) blankData(b, at, at + length, data);
          at += length;
          continue;
        }
        // Each sample's duration, size, flags and time offset, those the flags say are there.
        const each = 4 * [0x100, 0x200, 0x400, 0x800].filter((flag) => flags & flag).length;
        const before = flags & 0x100 ? 4 : 0;
        const listed = Math.min(count, Math.floor((box.end - field) / each));
        for (let i = 0; i < listed; i++) {
          const length = u32be(b, field + i * each + before);
          if (blank) blankData(b, at, at + length, data);
          at += length;
        }
      }
    }
    end = at;
  }
}

// ---- Ogg: Opus and Vorbis --------------------------------------------------------------------

interface Page {
  start: number;
  end: number;
  type: number;
  serial: number;
  sequence: number;
  lacing: Uint8Array;
  data: number;
}

function oggPages(b: Uint8Array): Page[] | undefined {
  const pages: Page[] = [];
  let i = 0;
  while (i < b.length) {
    if (ascii(b, i, 4) !== "OggS" || i + 27 > b.length) return undefined;
    const count = byte(b, i + 26);
    const lacing = b.subarray(i + 27, i + 27 + count);
    const data = i + 27 + count;
    const end = data + lacing.reduce((sum, value) => sum + value, 0);
    if (lacing.length < count || end > b.length) return undefined;
    pages.push({ start: i, end, type: byte(b, i + 5), serial: u32le(b, i + 14), sequence: u32le(b, i + 18), lacing, data });
    i = end;
  }
  return pages;
}

let OGG_CRC: Uint32Array | undefined;

/** The CRC of an Ogg page: polynomial 0x04c11db7, not reflected, from 0. */
function oggCrc(page: Uint8Array): number {
  if (!OGG_CRC) {
    OGG_CRC = new Uint32Array(256);
    for (let n = 0; n < 256; n++) {
      let c = n << 24;
      for (let k = 0; k < 8; k++) c = c & 0x80000000 ? (c << 1) ^ 0x04c11db7 : c << 1;
      OGG_CRC[n] = c >>> 0;
    }
  }
  let crc = 0;
  for (const value of page) crc = (OGG_CRC[((crc >>> 24) ^ value) & 0xff]! ^ (crc << 8)) >>> 0;
  return crc;
}

function oggPage(type: number, granule: Uint8Array, serial: number, sequence: number, lacing: number[], body: Uint8Array): Uint8Array {
  const page = new Uint8Array(27 + lacing.length + body.length);
  page.set(latin1("OggS"), 0);
  page[5] = type;
  page.set(granule, 6);
  putU32le(page, 14, serial);
  putU32le(page, 18, sequence);
  page[26] = lacing.length;
  page.set(lacing, 27);
  page.set(body, 27 + lacing.length);
  putU32le(page, 22, oggCrc(page));
  return page;
}

/** A page made again with another sequence number. */
function renumbered(b: Uint8Array, page: Page, sequence: number): Uint8Array {
  const copy = b.slice(page.start, page.end);
  putU32le(copy, 18, sequence);
  putU32le(copy, 22, 0);
  putU32le(copy, 22, oggCrc(copy));
  return copy;
}

/**
 * An Ogg file whose Opus or Vorbis streams have their comments taken out (title, artist,
 * the date, a cover picture, anything a program wrote), keeping the name of the encoder
 * that the format asks for. The comment header is laid on new pages, and the pages after
 * it numbered again; the sound itself is not touched.
 */
function ogg(b: Uint8Array): Uint8Array | undefined {
  const pages = oggPages(b);
  if (!pages) return undefined;
  // Per stream: its codec's header count, the packets seen, and the header pages gathered.
  interface Stream {
    headers: number;
    magic: string;
    packets: number;
    gathered: Page[];
    partial: Uint8Array[];
    done: Uint8Array[];
    shift: number;
    replaced: boolean;
  }
  const streams = new Map<number, Stream | null>();
  const out = new Out();
  let changed = false;
  for (const page of pages) {
    let stream = streams.get(page.serial);
    if (stream === undefined) {
      const first = ascii(b, page.data, 8);
      stream =
        first === "OpusHead"
          ? { headers: 2, magic: "OpusTags", packets: 0, gathered: [], partial: [], done: [], shift: 0, replaced: false }
          : first.startsWith("\x01vorbis")
            ? { headers: 3, magic: "\x03vorbis", packets: 0, gathered: [], partial: [], done: [], shift: 0, replaced: false }
            : null;
      streams.set(page.serial, stream);
    }
    if (!stream) {
      out.add(b.subarray(page.start, page.end));
      continue;
    }
    if (stream.packets >= stream.headers) {
      // Past the headers: as it was, numbered on where the new header pages left off.
      out.add(stream.shift === 0 ? b.subarray(page.start, page.end) : renumbered(b, page, page.sequence + stream.shift));
      continue;
    }
    if (stream.packets === 0) {
      // The first page holds the first header alone.
      out.add(b.subarray(page.start, page.end));
      stream.packets = page.lacing.some((value) => value < 255) ? 1 : 0;
      continue;
    }
    // A page of the other headers: gathered, and made again once they are all there.
    stream.gathered.push(page);
    let at = page.data;
    for (const value of page.lacing) {
      if (stream.packets >= stream.headers) return undefined; // (sound on a page of headers)
      stream.partial.push(b.subarray(at, at + value));
      at += value;
      if (value < 255) {
        stream.done.push(joined(stream.partial));
        stream.partial = [];
        stream.packets++;
      }
    }
    if (stream.packets < stream.headers) continue;
    const [comments, ...rest] = stream.done;
    const replacement = withoutComments(comments!, stream.magic);
    if (!replacement) {
      for (const one of stream.gathered) out.add(b.subarray(one.start, one.end));
      continue;
    }
    changed = true;
    const first = stream.gathered[0]!;
    const made = paged([replacement, ...rest], first.serial, first.sequence);
    for (const one of made) out.add(one);
    stream.shift = made.length - stream.gathered.length;
  }
  return changed ? out.bytes() : undefined;
}

function joined(parts: Uint8Array[]): Uint8Array {
  const all = new Uint8Array(parts.reduce((sum, part) => sum + part.length, 0));
  let at = 0;
  for (const part of parts) {
    all.set(part, at);
    at += part.length;
  }
  return all;
}

/** A comment header with the encoder's name and nothing else; nothing where it has nothing else already. */
function withoutComments(packet: Uint8Array, magic: string): Uint8Array | undefined {
  if (ascii(packet, 0, magic.length) !== magic) return undefined;
  const vendor = u32le(packet, magic.length);
  const count = magic.length + 4 + vendor;
  if (count + 4 > packet.length) return undefined;
  const vorbis = magic === "\x03vorbis";
  if (u32le(packet, count) === 0 && packet.length === count + 4 + (vorbis ? 1 : 0)) return undefined;
  const made = new Uint8Array(count + 4 + (vorbis ? 1 : 0));
  made.set(packet.subarray(0, count), 0);
  // No comments; Vorbis's framing bit after them.
  if (vorbis) made[count + 4] = 1;
  return made;
}

/** Packets of headers laid on pages, from `sequence` on: each at most 255 segments, granule 0 where a packet ends. */
function paged(packets: Uint8Array[], serial: number, sequence: number): Uint8Array[] {
  const segments: { value: number; packet: number; at: number }[] = [];
  packets.forEach((packet, index) => {
    let left = packet.length;
    let at = 0;
    for (;;) {
      const value = Math.min(255, left);
      segments.push({ value, packet: index, at });
      at += value;
      left -= value;
      if (value < 255) break;
    }
  });
  const pages: Uint8Array[] = [];
  let continued = false;
  for (let from = 0; from < segments.length; from += 255) {
    const these = segments.slice(from, from + 255);
    const body = joined(these.map((s) => packets[s.packet]!.subarray(s.at, s.at + s.value)));
    const ends = these.some((s) => s.value < 255);
    const granule = new Uint8Array(8).fill(ends ? 0 : 0xff);
    pages.push(oggPage(continued ? 1 : 0, granule, serial, sequence + pages.length, these.map((s) => s.value), body));
    continued = these[these.length - 1]!.value === 255;
  }
  return pages;
}

// ---- MP3 and others with ID3; FLAC -----------------------------------------------------------

/** Without the ID3v2 tags at its start (title, artist, pictures, comments, ...) and, for MPEG sound, those at its end. */
function id3(b: Uint8Array): Uint8Array | undefined {
  let at = 0;
  while (ascii(b, at, 3) === "ID3") {
    const size = (byte(b, at + 6) << 21) | (byte(b, at + 7) << 14) | (byte(b, at + 8) << 7) | byte(b, at + 9);
    at += 10 + size + (byte(b, at + 5) & 0x10 ? 10 : 0);
  }
  if (at > b.length) return undefined;
  const rest = b.subarray(at);
  return stripped(rest) ?? rest;
}

function isMpegAudio(b: Uint8Array): boolean {
  return b.length > 4 && b[0] === 0xff && (b[1]! & 0xe0) === 0xe0;
}

/** MPEG sound without the tags at its end: ID3v1 (and its extension), APEv2, Lyrics3. */
function withoutTail(b: Uint8Array): Uint8Array {
  let end = b.length;
  for (let round = 0; round < 3; round++) {
    if (end >= 128 && ascii(b, end - 128, 3) === "TAG") {
      end -= 128;
      if (end >= 227 && ascii(b, end - 227, 4) === "TAG+") end -= 227;
    }
    if (end >= 32 && ascii(b, end - 32, 8) === "APETAGEX") {
      const size = u32le(b, end - 32 + 12);
      const header = u32le(b, end - 32 + 20) & 0x80000000 ? 32 : 0;
      if (size + header <= end) end -= size + header;
    }
    if (end >= 15 && ascii(b, end - 9, 9) === "LYRICS200") {
      const size = Number(ascii(b, end - 15, 6));
      if (Number.isInteger(size) && size + 15 <= end) end -= size + 15;
    }
  }
  return end === b.length ? b : b.subarray(0, end);
}

/** A FLAC file with only the blocks that playing it needs: its description, seek table and cue sheet. */
function flac(b: Uint8Array): Uint8Array | undefined {
  const kept: Uint8Array[] = [];
  let at = 4;
  for (;;) {
    const header = byte(b, at);
    const end = at + 4 + ((byte(b, at + 1) << 16) | (byte(b, at + 2) << 8) | byte(b, at + 3));
    if (end > b.length) return undefined;
    const type = header & 0x7f;
    if (type === 0 || type === 3 || type === 5) kept.push(b.slice(at, end));
    at = end;
    if (header & 0x80) break;
  }
  if (kept.length === 0) return undefined;
  kept.forEach((block, index) => (block[0] = (block[0]! & 0x7f) | (index === kept.length - 1 ? 0x80 : 0)));
  const out = new Out();
  out.add(b.subarray(0, 4));
  for (const block of kept) out.add(block);
  out.add(b.subarray(at));
  return out.bytes();
}

// ---- Matroska and WebM -----------------------------------------------------------------------

const EBML = {
  segment: 0x18538067,
  seekHead: 0x114d9b74,
  seek: 0x4dbb,
  seekId: 0x53ab,
  info: 0x1549a966,
  title: 0x7ba9,
  dateUtc: 0x4461,
  tags: 0x1254c367,
  attachments: 0x1941a469,
  cluster: 0x1f43b675,
};

/** What a cluster of unknown size ends at: the next element of the segment's own level. */
const SEGMENT_LEVEL = new Set([0x1f43b675, 0x1c53bb6b, 0x1254c367, 0x1941a469, 0x1043a770, 0x114d9b74, 0x1549a966, 0x1654ae6b]);

interface Element {
  id: number;
  start: number;
  body: number;
  end: number;
  unknown: boolean;
}

function element(b: Uint8Array, at: number, limit: number, clamp = false): Element | undefined {
  const first = byte(b, at);
  const idLength = Math.clz32(first) - 23;
  if (idLength < 1 || idLength > 4) return undefined;
  const id = uintbe(b, at, idLength);
  const sizeAt = at + idLength;
  const sizeFirst = byte(b, sizeAt);
  const sizeLength = Math.clz32(sizeFirst) - 23;
  if (sizeLength < 1 || sizeLength > 8) return undefined;
  let size = sizeFirst & (0xff >> sizeLength);
  let unknown = size === 0xff >> sizeLength;
  for (let i = 1; i < sizeLength; i++) {
    const value = byte(b, sizeAt + i);
    if (value !== 0xff) unknown = false;
    size = size * 256 + value;
  }
  const body = sizeAt + sizeLength;
  const end = unknown ? limit : clamp ? Math.min(limit, body + size) : body + size;
  if (end > limit) return undefined;
  return { id, start: at, body, end, unknown };
}

/** An element made a Void one of the same length, blanked. */
function voided(b: Uint8Array, e: Element): void {
  const length = e.end - e.start;
  let sizeLength = 1;
  while (length - 1 - sizeLength >= 2 ** (7 * sizeLength) - 1) sizeLength++;
  const size = length - 1 - sizeLength;
  zero(b, e.start, e.end);
  b[e.start] = 0xec;
  let rest = size;
  for (let i = sizeLength - 1; i >= 0; i--) {
    b[e.start + 1 + i] = rest % 256;
    rest = Math.floor(rest / 256);
  }
  b[e.start + 1] = b[e.start + 1]! | (0x80 >> (sizeLength - 1));
}

/**
 * A Matroska or WebM file without its tags (title, artist, anything a program wrote),
 * attachments (a cover picture, fonts), title and date; in place, each made a Void element of
 * the same length, and the seek entries that led to them as well.
 */
function matroska(b: Uint8Array): Uint8Array {
  let at = 0;
  while (at < b.length) {
    // (A file cut short still has its segment read as far as it goes.)
    const e = element(b, at, b.length, true);
    if (!e) break;
    if (e.id === EBML.segment) segment(b, e);
    if (e.unknown) break;
    at = e.end;
  }
  return b;
}

function segment(b: Uint8Array, s: Element): void {
  let at = s.body;
  while (at < s.end) {
    const e = element(b, at, s.end);
    if (!e) return;
    if (e.id === EBML.tags || e.id === EBML.attachments) {
      voided(b, e);
    } else if (e.id === EBML.info) {
      forChildren(b, e, (child) => {
        if (child.id === EBML.title || child.id === EBML.dateUtc) voided(b, child);
      });
    } else if (e.id === EBML.seekHead) {
      forChildren(b, e, (seek) => {
        if (seek.id !== EBML.seek) return;
        forChildren(b, seek, (field) => {
          if (field.id !== EBML.seekId) return;
          const target = uintbe(b, field.body, field.end - field.body);
          if (target === EBML.tags || target === EBML.attachments) voided(b, seek);
        });
      });
    } else if (e.unknown && e.id === EBML.cluster) {
      // To where the next element of the segment begins.
      let inner = e.body;
      for (;;) {
        const child = element(b, inner, s.end);
        if (!child || SEGMENT_LEVEL.has(child.id) || child.unknown) break;
        inner = child.end;
      }
      at = inner;
      continue;
    }
    if (e.unknown) return;
    at = e.end;
  }
}

function forChildren(b: Uint8Array, parent: Element, each: (child: Element) => void): void {
  let at = parent.body;
  while (at < parent.end) {
    const child = element(b, at, parent.end);
    if (!child || child.unknown) return;
    each(child);
    at = child.end;
  }
}
