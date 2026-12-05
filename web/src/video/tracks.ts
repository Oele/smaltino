// How a video file is coded, for a video's details (MediaDetails.tsx): track by track, how
// its picture is coded and at how many frames a second, how its sound is coded, in how many
// channels and at what rate; with how wide and high its picture is shown and how long it
// plays. Read from the file's own tables (an MP4's or a MOV's `moov` by mp4box.js, a WebM's
// or a Matroska file's track entries), as Android's MediaExtractor and iOS's AVFoundation
// read them: nothing is decoded. (WebCodecs says whether a browser can decode a coding, not
// which coding a file holds.)

import { audioSpecificConfig, type Entry as Mp4Entry, kindOf, readMp4, rotationOf, Source } from "./demux";
import { readHead, type Entry as MatroskaEntry } from "./webm";

/** One track: its coding by name, as Android names it ("H.264 (video/avc)"), and what else it says. */
export type Coded =
  | { kind: "video"; coding: string; frameRate?: number }
  | { kind: "audio"; coding: string; channels?: number; sampleRate?: number };

/** What a video file says of itself. */
export interface VideoFile {
  /** In the order of the file. */
  tracks: Coded[];
  /** Of its (first) picture, as it is shown: turned where the file says it is to be turned. */
  width?: number;
  height?: number;
  /** In milliseconds. */
  length?: number;
}

/** What a video file says of how it is coded; undefined for a file of a kind not read here. */
export async function readVideo(blob: Blob): Promise<VideoFile | undefined> {
  const source = new Source(blob);
  const kind = await kindOf(source);
  return kind === "mp4" ? fromMp4(source) : kind === "matroska" ? fromMatroska(source) : undefined;
}

/**
 * The usual names of the codings, with the MIME type Android names each by
 * (ui/Attachments.kt, `CODINGS`; ios/Smaltino/MediaDetails.swift, `codingNames`).
 */
const NAMES: Record<string, [name: string, mime: string]> = {
  avc: ["H.264", "video/avc"],
  hevc: ["H.265", "video/hevc"],
  vp8: ["VP8", "video/x-vnd.on2.vp8"],
  vp9: ["VP9", "video/x-vnd.on2.vp9"],
  av1: ["AV1", "video/av01"],
  mpeg4: ["MPEG-4", "video/mp4v-es"],
  h263: ["H.263", "video/3gpp"],
  mpeg2: ["MPEG-2", "video/mpeg2"],
  aac: ["AAC", "audio/mp4a-latm"],
  opus: ["Opus", "audio/opus"],
  vorbis: ["Vorbis", "audio/vorbis"],
  mp3: ["MP3", "audio/mpeg"],
  amr: ["AMR", "audio/3gpp"],
  amrwb: ["AMR-WB", "audio/amr-wb"],
  flac: ["FLAC", "audio/flac"],
  pcm: ["PCM", "audio/raw"],
  ac3: ["AC-3", "audio/ac3"],
  eac3: ["E-AC-3", "audio/eac3"],
};

/** "H.264 (video/avc)" for a coding known here, else what the file calls it. */
function named(known: string | undefined, called: string): string {
  const found = known ? NAMES[known] : undefined;
  return found ? `${found[0]} (${found[1]})` : called.trim();
}

/** An MP4 sample entry's four characters, by the coding they name. */
const MP4_CODINGS: Record<string, string> = {
  avc1: "avc",
  avc3: "avc",
  hvc1: "hevc",
  hev1: "hevc",
  vp08: "vp8",
  vp09: "vp9",
  av01: "av1",
  s263: "h263",
  h263: "h263",
  mp2v: "mpeg2",
  Opus: "opus",
  ".mp3": "mp3",
  samr: "amr",
  sawb: "amrwb",
  fLaC: "flac",
  lpcm: "pcm",
  sowt: "pcm",
  twos: "pcm",
  ipcm: "pcm",
  "ac-3": "ac3",
  "ec-3": "eac3",
};

/**
 * The coding of an MP4 track, from what mp4box.js calls it ("avc1.64001f", "mp4a.40.2"):
 * the four characters of its sample entry and, for `mp4a` and `mp4v`, the kind of stream
 * its descriptor names (ISO/IEC 14496-1's objectTypeIndication, in hexadecimal).
 */
function mp4Coding(codec: string): string {
  const [four = "", object = ""] = codec.split(".");
  const kind = parseInt(object, 16);
  if (four === "mp4a") {
    if ([0x40, 0x66, 0x67, 0x68].includes(kind)) return named("aac", four);
    if (kind === 0x69 || kind === 0x6b) return named("mp3", four);
    if (kind === 0xa5) return named("ac3", four);
    if (kind === 0xa6) return named("eac3", four);
    if (kind === 0xad) return named("opus", four);
    return named(undefined, four);
  }
  if (four === "mp4v") return named(kind === 0x20 ? "mpeg4" : kind >= 0x60 && kind <= 0x65 ? "mpeg2" : undefined, four);
  return named(MP4_CODINGS[four], four);
}

/** The sampling rates an AAC configuration names by number. */
const AAC_RATES = [96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350];

/**
 * The sampling rate and channels an AAC configuration (AudioSpecificConfig) says, as Android
 * takes them from it rather than from the sample entry: the rate of its core (also where SBR
 * doubles it), and the channels of its configuration (none where a program element says them).
 */
function aacConfig(config: Uint8Array): { sampleRate?: number; channels?: number } {
  let at = 0;
  const bits = (count: number) => {
    let value = 0;
    for (let i = 0; i < count; i += 1, at += 1) value = value * 2 + (((config[at >> 3] ?? 0) >> (7 - (at & 7))) & 1);
    return value;
  };
  if (config.length < 2) return {};
  if (bits(5) === 31) bits(6);
  const index = bits(4);
  const sampleRate = index === 15 ? bits(24) : AAC_RATES[index];
  const layout = bits(4);
  const channels = layout >= 1 && layout <= 6 ? layout : layout === 7 ? 8 : undefined;
  return { sampleRate, channels };
}

async function fromMp4(source: Source): Promise<VideoFile | undefined> {
  // (Only its `moov`: what it holds is all said there, also in a file in fragments.)
  const file = await readMp4(source, () => true);
  const info = file?.getInfo();
  if (!file || !info) return undefined;
  const found: VideoFile = { tracks: [] };
  for (const track of info.tracks) {
    if (track.type === "video" && track.video) {
      // At how many frames a second: as Android has it, its pictures over how long it plays.
      const plays = (track.duration || track.samples_duration) / track.timescale;
      const frameRate = track.nb_samples && plays > 0 ? Math.round(track.nb_samples / plays) : undefined;
      found.tracks.push({ kind: "video", coding: mp4Coding(track.codec), frameRate: frameRate || undefined });
      if (found.width === undefined) {
        const [wide, high] = [track.track_width || track.video.width, track.track_height || track.video.height];
        const sideways = rotationOf(track.matrix) % 180 !== 0;
        if (wide > 0 && high > 0) [found.width, found.height] = sideways ? [high, wide] : [wide, high];
      }
    } else if (track.type === "audio" && track.audio) {
      const entry = file.getTrackById(track.id)?.mdia?.minf?.stbl?.stsd?.entries?.[0] as Mp4Entry | undefined;
      const config = track.codec.startsWith("mp4a") ? audioSpecificConfig(entry?.esds ?? entry?.wave?.esds) : undefined;
      const said = config ? aacConfig(config) : {};
      found.tracks.push({
        kind: "audio",
        coding: mp4Coding(track.codec),
        channels: said.channels ?? (track.audio.channel_count || undefined),
        sampleRate: said.sampleRate ?? (track.audio.sample_rate || undefined),
      });
    }
  }
  if (info.duration > 0 && info.timescale > 0) found.length = (info.duration / info.timescale) * 1000;
  return found;
}

/** A Matroska track's CodecID, by the coding it names (every kind of AAC: `A_AAC…`). */
const MATROSKA_CODINGS: Record<string, string> = {
  "V_MPEG4/ISO/AVC": "avc",
  "V_MPEGH/ISO/HEVC": "hevc",
  V_VP8: "vp8",
  V_VP9: "vp9",
  V_AV1: "av1",
  "V_MPEG4/ISO/SP": "mpeg4",
  "V_MPEG4/ISO/ASP": "mpeg4",
  "V_MPEG4/ISO/AP": "mpeg4",
  V_MPEG2: "mpeg2",
  A_OPUS: "opus",
  A_VORBIS: "vorbis",
  "A_MPEG/L3": "mp3",
  A_FLAC: "flac",
  A_AC3: "ac3",
  A_EAC3: "eac3",
  "A_PCM/INT/LIT": "pcm",
  "A_PCM/INT/BIG": "pcm",
  "A_PCM/FLOAT/IEEE": "pcm",
};

function matroskaCoding(id: string): string {
  return named(MATROSKA_CODINGS[id] ?? (id.startsWith("A_AAC") ? "aac" : undefined), id);
}

async function fromMatroska(source: Source): Promise<VideoFile | undefined> {
  const head = await readHead(source);
  if (!head) return undefined;
  const found: VideoFile = { tracks: [] };
  for (const entry of head.entries ?? ([] as MatroskaEntry[])) {
    if (entry.type === 1) {
      // (A frame's length, where the file says one: the frames a second.)
      const frameRate = entry.defaultDuration ? Math.round(1e9 / entry.defaultDuration) : undefined;
      found.tracks.push({ kind: "video", coding: matroskaCoding(entry.codecId), frameRate: frameRate || undefined });
      if (found.width === undefined && entry.width && entry.height) [found.width, found.height] = [entry.width, entry.height];
    } else if (entry.type === 2) {
      // (Where the file does not say, what Matroska takes then: one channel, at 8 kHz.)
      found.tracks.push({ kind: "audio", coding: matroskaCoding(entry.codecId), channels: entry.channels ?? 1, sampleRate: entry.sampleRate ?? 8000 });
    }
  }
  if (head.duration && head.duration > 0) found.length = (head.duration * head.scale) / 1e6;
  return found;
}
