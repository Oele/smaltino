// Reads the encoded pictures and sound out of a video file, one sample at a time, for the
// browser's decoders: MP4 and QuickTime (MOV) files by mp4box.js, WebM and Matroska by
// webm.ts. The file is read a few megabytes at a time; none of it is decoded here.

import { createFile, DataStream, type ISOFile, MP4BoxBuffer, type Movie, type Sample as Mp4Sample } from "mp4box";
import { openMatroska } from "./webm";

export interface VideoTrack {
  /** As WebCodecs names it: "avc1.64001f", "vp09.00.10.08", … */
  codec: string;
  description?: Uint8Array;
  width: number;
  height: number;
  /** How far the pictures are to be turned, clockwise, to be shown upright. */
  rotation: 0 | 90 | 180 | 270;
  /** Pictures a second, about; a hint for the encoder. */
  frameRate?: number;
}

export interface AudioTrack {
  codec: string;
  description?: Uint8Array;
  sampleRate: number;
  channels: number;
}

/** One encoded sample of either track, with its time in microseconds. */
export interface Packet {
  track: "video" | "audio";
  data: Uint8Array;
  timestamp: number;
  duration?: number;
  key: boolean;
}

export interface Demuxed {
  video: VideoTrack;
  audio?: AudioTrack;
  /** The samples in decoding order per track (the two tracks woven together as in the file). */
  packets(): AsyncGenerator<Packet>;
}

/** How much of the file is read at once. */
const WINDOW = 4 * 1024 * 1024;

/** A file read in windows of a few megabytes, as far as it is asked for. */
export class Source {
  private start = 0;
  private bytes = new Uint8Array(0);

  constructor(readonly blob: Blob) {}

  get size(): number {
    return this.blob.size;
  }

  /**
   * `length` bytes from `at` on (fewer at the end of the file). What it gives stays as it is,
   * but shares its memory with the window around it: kept for longer, it is to be copied.
   */
  async read(at: number, length: number): Promise<Uint8Array> {
    const end = Math.min(at + length, this.size);
    if (at >= this.start && end <= this.start + this.bytes.length) return this.bytes.subarray(at - this.start, end - this.start);
    const until = Math.min(this.size, at + Math.max(end - at, WINDOW));
    this.bytes = new Uint8Array(await this.blob.slice(at, until).arrayBuffer());
    this.start = at;
    return this.bytes.subarray(0, end - at);
  }
}

/** The tracks of a video file, or nothing for a file of a kind not read here or without pictures. */
export async function demux(blob: Blob): Promise<Demuxed | undefined> {
  const source = new Source(blob);
  const kind = await kindOf(source);
  return kind === "matroska" ? openMatroska(source) : kind === "mp4" ? openMp4(source) : undefined;
}

/** What kind of video file it is, by its first bytes: WebM or Matroska, MP4 or MOV, or neither. */
export async function kindOf(source: Source): Promise<"matroska" | "mp4" | undefined> {
  const head = await source.read(0, 12);
  if (head.length < 12) return undefined;
  if (head[0] === 0x1a && head[1] === 0x45 && head[2] === 0xdf && head[3] === 0xa3) return "matroska";
  const type = String.fromCharCode(...head.subarray(4, 8));
  if (["ftyp", "moov", "mdat", "free", "skip", "wide", "pnot"].includes(type)) return "mp4";
  return undefined;
}

type Box = { type?: string; write?: (stream: DataStream) => void };
export type Entry = Box & {
  avcC?: Box;
  hvcC?: Box;
  vpcC?: Box;
  av1C?: Box;
  esds?: Esds;
  wave?: { esds?: Esds };
  dOps?: Box;
  dfLa?: Box;
};
export type Esds = { esd?: { descs?: { tag?: number; descs?: { tag?: number; data?: Uint8Array }[] }[] } };

/**
 * An MP4 or MOV file as mp4box.js reads it, without keeping what is in `mdat`: only the
 * tables that say what it holds and where. Read up to its `moov`, and on from there as long
 * as `enough` says that is not enough; undefined where it could not be read. What lies in
 * an `mdat` before the `moov` is passed over: mp4box.js says where it wants to read on.
 */
export async function readMp4(source: Source, enough: (info: Movie) => boolean): Promise<ISOFile | undefined> {
  const file: ISOFile = createFile();
  let failed = false;
  file.onError = () => {
    failed = true;
  };
  let done = false;
  file.onReady = (info) => {
    done = enough(info);
  };
  for (let at = 0; at < source.size && !failed && !done; ) {
    const end = Math.min(source.size, at + WINDOW);
    const bytes = await source.blob.slice(at, end).arrayBuffer();
    const next = file.appendBuffer(MP4BoxBuffer.fromArrayBuffer(bytes, at), end >= source.size);
    at = next > end ? next : end;
  }
  file.flush();
  return failed ? undefined : file;
}

/** An MP4 or MOV file, by mp4box.js: read through once for where its samples are. */
async function openMp4(source: Source): Promise<Demuxed | undefined> {
  // Where the samples of a file of one piece are is all in its `moov`; a file in fragments
  // (as some recorders write) says more in each fragment, up to its end.
  const file = await readMp4(source, (info) => !info.isFragmented);
  const info = file?.getInfo();
  if (!file || !info) return undefined;
  const shown = info.videoTracks[0];
  if (!shown?.video) return undefined;
  const videoTrak = file.getTrackById(shown.id);
  const videoEntry = videoTrak?.mdia?.minf?.stbl?.stsd?.entries?.[0] as Entry | undefined;
  if (!videoTrak || !videoEntry) return undefined;
  const config = videoEntry.avcC ?? videoEntry.hvcC ?? videoEntry.vpcC ?? videoEntry.av1C;
  const frameRate = shown.nb_samples && shown.samples_duration ? (shown.nb_samples * shown.timescale) / shown.samples_duration : undefined;
  const video: VideoTrack = {
    codec: shown.codec,
    description: config ? boxContents(config) : undefined,
    width: shown.video.width || shown.track_width,
    height: shown.video.height || shown.track_height,
    rotation: rotationOf(shown.matrix),
    frameRate,
  };
  const heard = info.audioTracks[0];
  const audioTrak = heard ? file.getTrackById(heard.id) : undefined;
  let audio: AudioTrack | undefined;
  if (heard?.audio && audioTrak) {
    const entry = audioTrak.mdia?.minf?.stbl?.stsd?.entries?.[0] as Entry | undefined;
    const codec = heard.codec.startsWith("mp4a") ? heard.codec.replace(/^mp4a\.40$/, "mp4a.40.2") : heard.codec;
    const description = codec.startsWith("mp4a")
      ? audioSpecificConfig(entry?.esds ?? entry?.wave?.esds)
      : codec === "flac" && entry?.dfLa
        ? flacDescription(entry.dfLa)
        : undefined;
    audio = { codec: codec.toLowerCase() === "opus" ? "opus" : codec, description, sampleRate: heard.audio.sample_rate, channels: heard.audio.channel_count };
  }
  const tracks: { kind: "video" | "audio"; samples: Mp4Sample[] }[] = [{ kind: "video", samples: videoTrak.samples }];
  if (audio && audioTrak) tracks.push({ kind: "audio", samples: audioTrak.samples });
  return {
    video,
    audio,
    async *packets() {
      // In the order they lie in the file, each track's in its own order.
      const next = tracks.map(() => 0);
      for (;;) {
        let pick = -1;
        for (const [index, track] of tracks.entries()) {
          const sample = track.samples[next[index]!];
          if (sample && (pick < 0 || sample.offset < tracks[pick]!.samples[next[pick]!]!.offset)) pick = index;
        }
        if (pick < 0) return;
        const { kind, samples } = tracks[pick]!;
        const sample = samples[next[pick]!]!;
        next[pick] = next[pick]! + 1;
        const data = await source.read(sample.offset, sample.size);
        if (data.length < sample.size) return;
        yield {
          track: kind,
          data,
          timestamp: (sample.cts * 1e6) / sample.timescale,
          duration: (sample.duration * 1e6) / sample.timescale,
          key: sample.is_sync,
        };
      }
    },
  };
}

/** A box as mp4box.js wrote it, without its eight bytes of size and type. */
function boxContents(box: Box): Uint8Array | undefined {
  if (!box.write) return undefined;
  const stream = new DataStream();
  box.write(stream);
  return new Uint8Array(stream.buffer, 8);
}

/** The AAC decoder's configuration (AudioSpecificConfig), from the descriptors in `esds`. */
export function audioSpecificConfig(esds: Esds | undefined): Uint8Array | undefined {
  const decoderConfig = esds?.esd?.descs?.find((d) => d.tag === 4);
  const specific = decoderConfig?.descs?.find((d) => d.tag === 5);
  return specific?.data ? new Uint8Array(specific.data) : undefined;
}

/** A FLAC decoder's description: "fLaC" and the stream's metadata blocks. */
function flacDescription(dfLa: Box): Uint8Array | undefined {
  const contents = boxContents(dfLa);
  if (!contents) return undefined;
  // (After the full box's version and flags.)
  const out = new Uint8Array(contents.length);
  out.set([0x66, 0x4c, 0x61, 0x43]);
  out.set(contents.subarray(4), 4);
  return out;
}

/** A track's turn from its matrix, to the nearest quarter. */
export function rotationOf(matrix: ArrayLike<number> | undefined): 0 | 90 | 180 | 270 {
  if (!matrix || matrix.length < 5) return 0;
  const degrees = (Math.atan2(matrix[1]!, matrix[0]!) * 180) / Math.PI;
  const quarter = (((Math.round(degrees / 90) * 90) % 360) + 360) % 360;
  return quarter as 0 | 90 | 180 | 270;
}
