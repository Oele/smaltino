// Reads WebM and Matroska files (what browsers and screen recorders make) for demux.ts: the
// first video and the first sound track, and their blocks in the order of the file. Only
// what a video of those needs; a file whose tracks are compressed or encrypted inside, or of
// a kind not known here, is not read (and the video then goes as it is).

import type { AudioTrack, Demuxed, Packet, Source, VideoTrack } from "./demux";

const ID = {
  segment: 0x18538067,
  info: 0x1549a966,
  timestampScale: 0x2ad7b1,
  duration: 0x4489,
  tracks: 0x1654ae6b,
  trackEntry: 0xae,
  trackNumber: 0xd7,
  trackType: 0x83,
  codecId: 0x86,
  codecPrivate: 0x63a2,
  defaultDuration: 0x23e383,
  contentEncodings: 0x6d80,
  video: 0xe0,
  pixelWidth: 0xb0,
  pixelHeight: 0xba,
  audio: 0xe1,
  samplingFrequency: 0xb5,
  channels: 0x9f,
  cluster: 0x1f43b675,
  timestamp: 0xe7,
  simpleBlock: 0xa3,
  blockGroup: 0xa0,
  block: 0xa1,
  blockDuration: 0x9b,
  referenceBlock: 0xfb,
};

/** What may stand beside a cluster in a segment: where one of these begins, a cluster of unknown size has ended. */
const SEGMENT_LEVEL = new Set([ID.cluster, ID.info, ID.tracks, 0x114d9b74, 0x1c53bb6b, 0x1254c367, 0x1043a770, 0x1941a469, 0x1a45dfa3]);

interface Header {
  id: number;
  /** Where its contents begin. */
  start: number;
  /** How long its contents are; undefined where the file does not say (a recording still being written). */
  size?: number;
}

/** An element's ID and size at `at`, as EBML writes them (each a number of variable length). */
async function header(source: Source, at: number): Promise<Header | undefined> {
  const bytes = await source.read(at, 12);
  const id = vint(bytes, 0, true);
  if (!id) return undefined;
  const size = vint(bytes, id.length, false);
  if (!size) return undefined;
  return { id: id.value, start: at + id.length + size.length, size: size.unknown ? undefined : size.value };
}

/** A number of variable length: an ID keeps its marker bit, a size does not. */
function vint(bytes: Uint8Array, at: number, keepMarker: boolean): { value: number; length: number; unknown: boolean } | undefined {
  const first = bytes[at];
  if (first === undefined || first === 0) return undefined;
  const length = Math.clz32(first) - 23;
  if (length > 8 || at + length > bytes.length) return undefined;
  let value = keepMarker ? first : first & (0xff >> length);
  let allOnes = value === 0xff >> length;
  for (let i = 1; i < length; i += 1) {
    value = value * 256 + bytes[at + i]!;
    if (bytes[at + i] !== 0xff) allOnes = false;
  }
  return { value, length, unknown: !keepMarker && allOnes };
}

/** The child elements of an element held whole in memory. */
function* children(bytes: Uint8Array): Generator<{ id: number; data: Uint8Array }> {
  let at = 0;
  while (at < bytes.length) {
    const id = vint(bytes, at, true);
    const size = id && vint(bytes, at + id.length, false);
    if (!id || !size || size.unknown) return;
    const start = at + id.length + size.length;
    yield { id: id.value, data: bytes.subarray(start, start + size.value) };
    at = start + size.value;
  }
}

function uint(data: Uint8Array): number {
  return data.reduce((value, byte) => value * 256 + byte, 0);
}

function float(data: Uint8Array): number {
  const view = new DataView(data.buffer, data.byteOffset, data.byteLength);
  return data.length === 4 ? view.getFloat32(0) : data.length === 8 ? view.getFloat64(0) : 0;
}

function text(data: Uint8Array): string {
  return new TextDecoder().decode(data).replace(/\0+$/, "");
}

export interface Entry {
  number: number;
  type: number;
  codecId: string;
  codecPrivate?: Uint8Array;
  defaultDuration?: number;
  encoded: boolean;
  width?: number;
  height?: number;
  sampleRate?: number;
  channels?: number;
}

function trackEntry(data: Uint8Array): Entry {
  const entry: Entry = { number: 0, type: 0, codecId: "", encoded: false };
  for (const { id, data: value } of children(data)) {
    if (id === ID.trackNumber) entry.number = uint(value);
    else if (id === ID.trackType) entry.type = uint(value);
    else if (id === ID.codecId) entry.codecId = text(value);
    else if (id === ID.codecPrivate) entry.codecPrivate = value.slice();
    else if (id === ID.defaultDuration) entry.defaultDuration = uint(value);
    else if (id === ID.contentEncodings) entry.encoded = true;
    else if (id === ID.video) {
      for (const inner of children(value)) {
        if (inner.id === ID.pixelWidth) entry.width = uint(inner.data);
        else if (inner.id === ID.pixelHeight) entry.height = uint(inner.data);
      }
    } else if (id === ID.audio) {
      for (const inner of children(value)) {
        if (inner.id === ID.samplingFrequency) entry.sampleRate = float(inner.data);
        else if (inner.id === ID.channels) entry.channels = uint(inner.data);
      }
    }
  }
  return entry;
}

const hex = (byte: number | undefined) => (byte ?? 0).toString(16).padStart(2, "0");

/** A video track's codec as WebCodecs names it; undefined for one not known here. */
function videoCodec(entry: Entry): string | undefined {
  const config = entry.codecPrivate;
  switch (entry.codecId) {
    case "V_VP8":
      return "vp8";
    case "V_VP9":
      return "vp09.00.10.08";
    case "V_AV1": {
      // From its configuration (av1C): profile, level, tier and depth.
      if (!config || config.length < 4) return "av01.0.08M.08";
      const profile = config[1]! >> 5;
      const level = config[1]! & 0x1f;
      const tier = config[2]! >> 7 ? "H" : "M";
      const depth = (config[2]! >> 6) & 1 ? ((config[2]! >> 5) & 1 ? 12 : 10) : 8;
      return `av01.${profile}.${String(level).padStart(2, "0")}${tier}.${String(depth).padStart(2, "0")}`;
    }
    case "V_MPEG4/ISO/AVC":
      return config && config.length >= 4 ? `avc1.${hex(config[1])}${hex(config[2])}${hex(config[3])}` : undefined;
    default:
      return undefined;
  }
}

function audioCodec(entry: Entry): string | undefined {
  switch (entry.codecId) {
    case "A_OPUS":
      return "opus";
    case "A_VORBIS":
      return "vorbis";
    case "A_FLAC":
      return "flac";
    case "A_MPEG/L3":
      return "mp3";
    default:
      // AAC, by the kind its configuration names (2 for the usual LC).
      return entry.codecId.startsWith("A_AAC") && entry.codecPrivate?.length ? `mp4a.40.${entry.codecPrivate[0]! >> 3}` : undefined;
  }
}

/** What a file says before its first cluster: its tracks, how long a tick is, how long it plays. */
export interface Head {
  entries?: Entry[];
  /** Nanoseconds a tick. */
  scale: number;
  /** In ticks, where the file says. */
  duration?: number;
  /** Where the first cluster begins, and where the segment ends. */
  clustersFrom: number;
  segmentEnd: number;
}

/** What a WebM or Matroska file says of itself up to its first cluster; undefined where it is not one. */
export async function readHead(source: Source): Promise<Head | undefined> {
  // The EBML header, then the segment, in which everything else is.
  const ebml = await header(source, 0);
  if (!ebml?.size) return undefined;
  const segment = await header(source, ebml.start + ebml.size);
  if (!segment || segment.id !== ID.segment) return undefined;
  const segmentEnd = segment.size === undefined ? source.size : Math.min(source.size, segment.start + segment.size);
  const head: Head = { scale: 1_000_000, clustersFrom: segment.start, segmentEnd };
  // Up to the first cluster: what the tracks are, how long a tick is and how many there are.
  for (;;) {
    if (head.clustersFrom >= segmentEnd) return undefined;
    const element = await header(source, head.clustersFrom);
    if (!element) return undefined;
    if (element.id === ID.cluster) return head;
    if (element.size === undefined) return undefined;
    if (element.id === ID.info || element.id === ID.tracks) {
      const data = await source.read(element.start, element.size);
      if (element.id === ID.info) {
        for (const { id, data: value } of children(data)) {
          if (id === ID.timestampScale) head.scale = uint(value);
          else if (id === ID.duration) head.duration = float(value);
        }
      } else {
        head.entries = [...children(data)].filter(({ id }) => id === ID.trackEntry).map(({ data: value }) => trackEntry(value));
      }
    }
    head.clustersFrom = element.start + element.size;
  }
}

export async function openMatroska(source: Source): Promise<Demuxed | undefined> {
  const head = await readHead(source);
  if (!head) return undefined;
  const { entries, scale, clustersFrom, segmentEnd } = head;
  const shown = entries?.find((entry) => entry.type === 1);
  const heard = entries?.find((entry) => entry.type === 2);
  const codec = shown && videoCodec(shown);
  if (!shown || !codec || shown.encoded || !shown.width || !shown.height) return undefined;
  const video: VideoTrack = {
    codec,
    description: shown.codecId === "V_MPEG4/ISO/AVC" || shown.codecId === "V_AV1" ? shown.codecPrivate : undefined,
    width: shown.width,
    height: shown.height,
    rotation: 0,
    frameRate: shown.defaultDuration ? 1e9 / shown.defaultDuration : undefined,
  };
  const heardCodec = heard && !heard.encoded ? audioCodec(heard) : undefined;
  const audio: AudioTrack | undefined =
    heard && heardCodec
      ? {
          codec: heardCodec,
          description: heardCodec === "mp3" ? undefined : heard.codecPrivate,
          sampleRate: heard.sampleRate ?? 48000,
          channels: heard.channels ?? 2,
        }
      : undefined;
  const microseconds = (ticks: number) => (ticks * scale) / 1000;
  return {
    video,
    audio,
    async *packets() {
      let position = clustersFrom;
      while (position < segmentEnd) {
        const element = await header(source, position);
        if (!element) return;
        if (element.id !== ID.cluster) {
          if (element.size === undefined) return;
          position = element.start + element.size;
          continue;
        }
        const end = element.size === undefined ? segmentEnd : Math.min(segmentEnd, element.start + element.size);
        let clusterTime = 0;
        let inner = element.start;
        while (inner < end) {
          const child = await header(source, inner);
          if (!child) return;
          // A cluster of unknown size ends where the next element of the segment begins.
          if (element.size === undefined && SEGMENT_LEVEL.has(child.id)) break;
          if (child.size === undefined) return;
          if (child.id === ID.timestamp) {
            clusterTime = uint(await source.read(child.start, child.size));
          } else if (child.id === ID.simpleBlock || child.id === ID.blockGroup) {
            const data = await source.read(child.start, child.size);
            const found = child.id === ID.simpleBlock ? { block: data, simple: true, referenced: false } : blockOfGroup(data);
            if (found) {
              const packets = blockPackets(found.block, found.simple, "duration" in found ? found.duration : undefined, found.referenced, clusterTime, microseconds, (track) =>
                track === shown.number ? "video" : track === heard?.number && audio ? "audio" : undefined,
              );
              for (const packet of packets) {
                if (packet.track === "audio" && packet.duration === undefined && heard?.defaultDuration) {
                  packet.duration = heard.defaultDuration / 1000;
                }
                yield packet;
              }
            }
          }
          inner = child.start + child.size;
        }
        position = inner;
      }
    },
  };
}

/** The block in a block group, how long it lasts, and whether it refers to others (so is no key frame). */
function blockOfGroup(data: Uint8Array): { block: Uint8Array; simple: false; duration?: number; referenced: boolean } | undefined {
  let block: Uint8Array | undefined;
  let duration: number | undefined;
  let referenced = false;
  for (const { id, data: value } of children(data)) {
    if (id === ID.block) block = value;
    else if (id === ID.blockDuration) duration = uint(value);
    else if (id === ID.referenceBlock) referenced = true;
  }
  return block && { block, simple: false, duration, referenced };
}

/** The frames in one block: one, or several where they are laced together (sound, mostly). */
function blockPackets(
  block: Uint8Array,
  simple: boolean,
  duration: number | undefined,
  referenced: boolean,
  clusterTime: number,
  microseconds: (ticks: number) => number,
  kindOf: (track: number) => "video" | "audio" | undefined,
): Packet[] {
  const track = vint(block, 0, false);
  if (!track || block.length < track.length + 3) return [];
  const kind = kindOf(track.value);
  if (!kind) return [];
  const view = new DataView(block.buffer, block.byteOffset, block.byteLength);
  const relative = view.getInt16(track.length);
  const flags = block[track.length + 2]!;
  const key = simple ? (flags & 0x80) !== 0 : !referenced;
  const frames = laced(block.subarray(track.length + 3), (flags >> 1) & 3);
  if (!frames) return [];
  const timestamp = microseconds(clusterTime + relative);
  const each = duration !== undefined ? microseconds(duration) / frames.length : undefined;
  return frames.map((data, index) => ({
    track: kind,
    data,
    timestamp: timestamp + (each ?? 0) * index,
    duration: each,
    key: kind === "audio" || key,
  }));
}

/** The frames of a block's contents by its lacing: none, Xiph's, fixed size, or EBML's. */
function laced(data: Uint8Array, lacing: number): Uint8Array[] | undefined {
  if (lacing === 0) return [data];
  const count = data[0]! + 1;
  let at = 1;
  const sizes: number[] = [];
  if (lacing === 2) {
    const size = Math.floor((data.length - 1) / count);
    for (let i = 0; i < count; i += 1) sizes.push(size);
  } else if (lacing === 1) {
    for (let i = 0; i < count - 1; i += 1) {
      let size = 0;
      let byte: number;
      do {
        byte = data[at++] ?? 0;
        size += byte;
      } while (byte === 0xff);
      sizes.push(size);
    }
  } else {
    const first = vint(data, at, false);
    if (!first) return undefined;
    at += first.length;
    sizes.push(first.value);
    for (let i = 1; i < count - 1; i += 1) {
      const difference = vint(data, at, false);
      if (!difference) return undefined;
      at += difference.length;
      // A signed difference to the size before.
      const bias = 2 ** (7 * difference.length - 1) - 1;
      sizes.push(sizes[i - 1]! + difference.value - bias);
    }
  }
  if (lacing !== 2) sizes.push(data.length - at - sizes.reduce((sum, size) => sum + size, 0));
  const frames: Uint8Array[] = [];
  for (const size of sizes) {
    if (size < 0 || at + size > data.length) return undefined;
    frames.push(data.subarray(at, at + size));
    at += size;
  }
  return frames;
}
