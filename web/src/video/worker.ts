// Makes a video larger than 720p a 720p one, and one in HEVC H.264, off the page's own thread: read out of its file
// (demux.ts), decoded by the browser, drawn smaller (and upright, where its file said to turn
// it), encoded again as H.264, and written into an MP4 file (mp4.ts), with its sound. As
// Android does it (ui/Attachments.kt, smallerVideo): the shorter side 720 pixels, about
// 2.5 Mbit/s, the frame rate kept, the sound copied where it is AAC already.
//
// The sound that is not AAC is made AAC where the browser has an encoder for it; where it
// has none (Chromium and Firefox on Linux), Opus, in the same MP4 file (which browsers,
// Android and iOS from 17 on play). Such a sound comes from a WebM file mostly, which iOS
// does not play at all; sending that as it is would be the worse of the two.
//
// Pictures go through one or a few at a time: never the whole video decoded at once.

import { type AudioTrack, demux, type Packet } from "./demux";
import { avc1, mp4a, opus, type Sample, type Track, writeMp4 } from "./mp4";

/** What the page asks: the file. */
export type Ask = { file: File };
/** What it gets back: the new file and what it is, or why there is none (the video then goes as it is). */
export type Answer = { made: Blob; width: number; height: number; sound: "none" | "copied" | "aac" | "opus" } | { not: string };

/** The shorter side, in pixels, of a video as it is sent when videos go smaller: 720p. */
const SIDE = 720;
/**
 * How a video's pictures may be coded that many browsers cannot play (HEVC, Dolby Vision):
 * Firefox and Chrome on Windows and Linux only where the computer does it for them.
 */
const PLAYED_BY_FEW = /^(hvc1|hev1|dvh1|dvhe)/;
/** How many bits a second the pictures take, about. */
const BITRATE = 2_500_000;
/** And the sound, where it is encoded anew. */
const SOUND_BITRATE = 128_000;
/** How often a picture is encoded whole, in microseconds: one a second, as Android's encoders do. */
const KEY_EVERY = 1_000_000;
/** How many samples may wait in a decoder or an encoder at once. */
const QUEUE = 6;
/** Units of time a second in the video track. */
const VIDEO_TIMESCALE = 90_000;

const scope = self as unknown as {
  onmessage: ((event: MessageEvent<Ask>) => void) | null;
  postMessage(answer: Answer): void;
};

scope.onmessage = ({ data }) => {
  smaller(data.file).then(
    (answer) => scope.postMessage(answer),
    (error: unknown) => scope.postMessage({ not: error instanceof Error ? error.message : String(error) }),
  );
};

async function smaller(file: File): Promise<Answer> {
  if (typeof VideoDecoder === "undefined" || typeof VideoEncoder === "undefined" || typeof OffscreenCanvas === "undefined") {
    return { not: "this browser has no WebCodecs" };
  }
  const demuxed = await demux(file);
  if (!demuxed) return { not: "a kind of video file not read here" };
  const { video, audio } = demuxed;
  // One that is no larger is made anew all the same where many could not play it.
  const large = Math.min(video.width, video.height) > SIDE;
  if (!large && !PLAYED_BY_FEW.test(video.codec)) return { not: "not larger than 720p" };
  const turned = video.rotation === 90 || video.rotation === 270;
  const [uprightWidth, uprightHeight] = turned ? [video.height, video.width] : [video.width, video.height];
  const scale = large ? SIDE / Math.min(uprightWidth, uprightHeight) : 1;
  const width = even(uprightWidth * scale);
  const height = even(uprightHeight * scale);
  const decoding: VideoDecoderConfig = {
    codec: video.codec,
    codedWidth: video.width,
    codedHeight: video.height,
    ...(video.description && /^(avc|hvc|hev|av01)/.test(video.codec) ? { description: video.description } : {}),
  };
  if (!(await supported(VideoDecoder.isConfigSupported(decoding)))) return { not: `this browser cannot decode ${video.codec}` };
  const encoding = await h264(width, height, video.frameRate);
  if (!encoding) return { not: "this browser has no H.264 encoder" };
  const sound = audio ? await soundFor(audio) : undefined;
  if (audio && !sound) return { not: `this browser cannot make the sound (${audio.codec}) into AAC or Opus` };

  let problem: unknown;
  const fail = (error: unknown) => {
    problem ??= error;
  };
  const encoded: { data: Uint8Array; time: number; duration?: number; key: boolean }[] = [];
  let avcC: Uint8Array | undefined;
  const encoder = new VideoEncoder({
    output: (chunk, metadata) => {
      const description = metadata?.decoderConfig?.description;
      if (description && !avcC) avcC = bytesOf(description);
      const data = new Uint8Array(chunk.byteLength);
      chunk.copyTo(data);
      encoded.push({ data, time: chunk.timestamp, duration: chunk.duration ?? undefined, key: chunk.type === "key" });
    },
    error: fail,
  });
  encoder.configure(encoding);
  const canvas = new OffscreenCanvas(width, height);
  const ctx = canvas.getContext("2d", { alpha: false });
  if (!ctx) return { not: "no canvas to draw on" };
  ctx.imageSmoothingEnabled = true;
  ctx.imageSmoothingQuality = "high";
  let lastKey = -Infinity;
  const decoder = new VideoDecoder({
    output: (frame) => {
      try {
        draw(ctx, frame, video.rotation, width, height);
        // Into YUV here, by BT.709 and said so: given the canvas's RGB, Firefox's encoder
        // made YUV of it by BT.601 and said nothing, and players took it for BT.709 (as they
        // do with video this large), so that green came out wrong everywhere.
        const drawn = new VideoFrame(i420(ctx.getImageData(0, 0, width, height).data, width, height), {
          format: "I420",
          codedWidth: width,
          codedHeight: height,
          timestamp: frame.timestamp,
          duration: frame.duration ?? undefined,
          colorSpace: { primaries: "bt709", transfer: "bt709", matrix: "bt709", fullRange: false },
        });
        const key = frame.timestamp - lastKey >= KEY_EVERY;
        if (key) lastKey = frame.timestamp;
        encoder.encode(drawn, { keyFrame: key });
        drawn.close();
      } catch (error) {
        fail(error);
      } finally {
        frame.close();
      }
    },
    error: fail,
  });
  decoder.configure(decoding);

  try {
    let started = false;
    for await (const packet of demuxed.packets()) {
      if (problem) break;
      if (packet.track === "audio") {
        await sound?.take(packet);
        continue;
      }
      // A decoder begins at a picture that is whole.
      if (!started && !packet.key) continue;
      started = true;
      while (decoder.decodeQueueSize > QUEUE || encoder.encodeQueueSize > QUEUE) await dequeued(decoder, encoder);
      decoder.decode(
        new EncodedVideoChunk({ type: packet.key ? "key" : "delta", timestamp: packet.timestamp, duration: packet.duration, data: packet.data }),
      );
    }
    if (!problem) {
      await decoder.flush();
      await encoder.flush();
    }
    const heard = sound && !problem ? await sound.finish() : undefined;
    if (problem) throw problem;
    if (encoded.length === 0) return { not: "nothing came out of the encoder" };
    const shownFirst = encoded.reduce((least, one) => Math.min(least, one.time), Infinity);
    const first = Math.min(shownFirst, heard?.first ?? Infinity);
    const { samples, start } = videoSamples(encoded);
    const tracks: Track[] = [
      {
        kind: "video",
        timescale: VIDEO_TIMESCALE,
        entry: avc1(width, height, avcConfig(avcC, encoded[0]!.data)),
        samples,
        start,
        delay: Math.max(0, shownFirst - first),
        width,
        height,
      },
    ];
    if (heard) tracks.push({ ...heard.track, delay: Math.max(0, heard.first - first) });
    return { made: writeMp4(tracks), width, height, sound: sound?.kind ?? "none" };
  } finally {
    for (const codec of [decoder, encoder]) if (codec.state !== "closed") codec.close();
    sound?.close();
  }
}

/** A size halved and doubled: H.264 wants even sides. */
function even(size: number): number {
  return Math.max(2, Math.round(size / 2) * 2);
}

async function supported(check: Promise<{ supported?: boolean }>): Promise<boolean> {
  return (await check.catch(() => ({ supported: false }))).supported === true;
}

/** Resolves when one of the codecs has taken a sample off its queue (or after a moment, whatever comes first). */
function dequeued(...codecs: EventTarget[]): Promise<void> {
  return new Promise((resolve) => {
    const done = () => {
      clearTimeout(timer);
      for (const codec of codecs) codec.removeEventListener("dequeue", done);
      resolve();
    };
    const timer = setTimeout(done, 50);
    for (const codec of codecs) codec.addEventListener("dequeue", done);
  });
}

function bytesOf(source: AllowSharedBufferSource): Uint8Array {
  return ArrayBuffer.isView(source)
    ? new Uint8Array(source.buffer.slice(source.byteOffset, source.byteOffset + source.byteLength))
    : new Uint8Array(source.slice(0));
}

/**
 * The H.264 encoder's configuration for this size and frame rate, with the best profile the
 * browser has (High, Main, then Baseline) at a level that holds it; none where it has none.
 */
async function h264(width: number, height: number, frameRate: number | undefined): Promise<VideoEncoderConfig | undefined> {
  const rate = frameRate && Number.isFinite(frameRate) && frameRate > 0 ? Math.min(frameRate, 240) : 30;
  const macroblocks = Math.ceil(width / 16) * Math.ceil(height / 16);
  // [level, macroblocks a picture, macroblocks a second], from H.264's table A-1.
  const levels: [number, number, number][] = [
    [0x1f, 3600, 108000],
    [0x20, 5120, 216000],
    [0x28, 8192, 245760],
    [0x2a, 8704, 522240],
    [0x32, 22080, 589824],
    [0x33, 36864, 983040],
    [0x34, 36864, 2073600],
  ];
  const level = levels.find(([, most, perSecond]) => macroblocks <= most && macroblocks * rate <= perSecond)?.[0] ?? 0x34;
  for (const profile of ["6400", "4d00", "42e0"]) {
    const config: VideoEncoderConfig = {
      codec: `avc1.${profile}${level.toString(16).padStart(2, "0")}`,
      width,
      height,
      bitrate: BITRATE,
      framerate: rate,
      avc: { format: "avc" },
    };
    if (await supported(VideoEncoder.isConfigSupported(config))) return config;
  }
  return undefined;
}

/** Draws a decoded picture onto the canvas at its new size, turned upright. */
function draw(ctx: OffscreenCanvasRenderingContext2D, frame: VideoFrame, rotation: number, width: number, height: number) {
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  if (rotation === 90) {
    ctx.translate(width, 0);
    ctx.rotate(Math.PI / 2);
  } else if (rotation === 180) {
    ctx.translate(width, height);
    ctx.rotate(Math.PI);
  } else if (rotation === 270) {
    ctx.translate(0, height);
    ctx.rotate(-Math.PI / 2);
  }
  const turned = rotation === 90 || rotation === 270;
  ctx.drawImage(frame, 0, 0, turned ? height : width, turned ? width : height);
}

/**
 * RGBA pixels as I420 (a plane of brightness, then quarter-size planes of blue and red
 * difference), by BT.709 in its limited range (16 to 235), each colour of four pixels'
 * average. In whole numbers: the coefficients times 256.
 */
function i420(rgba: Uint8ClampedArray, width: number, height: number): Uint8Array<ArrayBuffer> {
  const out = new Uint8Array((width * height * 3) / 2);
  const quarter = (width / 2) * (height / 2);
  const blueAt = width * height;
  const redAt = blueAt + quarter;
  const luma = (pixel: number) => ((47 * rgba[pixel * 4]! + 157 * rgba[pixel * 4 + 1]! + 16 * rgba[pixel * 4 + 2]! + 128) >> 8) + 16;
  let chroma = 0;
  for (let y = 0; y < height; y += 2) {
    for (let x = 0; x < width; x += 2) {
      // The four pixels: this one, the one right of it, and the two below those.
      const p = y * width + x;
      const q = p + width;
      out[p] = luma(p);
      out[p + 1] = luma(p + 1);
      out[q] = luma(q);
      out[q + 1] = luma(q + 1);
      const r = rgba[p * 4]! + rgba[p * 4 + 4]! + rgba[q * 4]! + rgba[q * 4 + 4]!;
      const g = rgba[p * 4 + 1]! + rgba[p * 4 + 5]! + rgba[q * 4 + 1]! + rgba[q * 4 + 5]!;
      const b = rgba[p * 4 + 2]! + rgba[p * 4 + 6]! + rgba[q * 4 + 2]! + rgba[q * 4 + 6]!;
      out[blueAt + chroma] = ((-26 * r - 86 * g + 112 * b + 512) >> 10) + 128;
      out[redAt + chroma] = ((112 * r - 102 * g - 10 * b + 512) >> 10) + 128;
      chroma += 1;
    }
  }
  return out;
}

/**
 * The encoded pictures as the file's samples: how long each is shown, from the time of the
 * next. An encoder that sends them out of order, as one with B-frames does (Firefox's),
 * has them shown later than they are decoded; the track is then shown from `start` on.
 */
function videoSamples(encoded: { data: Uint8Array; time: number; duration?: number; key: boolean }[]): { samples: Sample[]; start: number } {
  const ticks = (microseconds: number) => Math.round((microseconds * VIDEO_TIMESCALE) / 1e6);
  const shown = encoded.map((one) => ticks(one.time));
  const decoded = [...shown].sort((a, b) => a - b);
  // Decoded no later than shown: all decoding times moved back by the most any is ahead.
  const ahead = Math.max(0, ...decoded.map((time, i) => time - shown[i]!));
  const lastDuration = ticks(encoded.at(-1)?.duration ?? 0) || (encoded.length > 1 ? Math.round((decoded.at(-1)! - decoded[0]!) / (encoded.length - 1)) : 3000);
  const samples = encoded.map((one, i) => ({
    data: one.data,
    duration: i + 1 < decoded.length ? Math.max(1, decoded[i + 1]! - decoded[i]!) : Math.max(1, lastDuration),
    shownLater: shown[i]! - (decoded[i]! - ahead),
    key: one.key,
  }));
  return { samples, start: ahead };
}

/** The kinds of H.264's units that hold its parameter sets: of the sequence, of the picture. */
const SPS = 7;
const PPS = 8;

/**
 * The description of the H.264 stream (`avcC`), from the parameter sets in its first key
 * frame where the encoder sends them there (Firefox's does, and describes them wrongly: each
 * with its first byte twice), else as the encoder described it. Each unit in a sample comes
 * after its length in four bytes (`avc: { format: "avc" }`).
 */
function avcConfig(given: Uint8Array | undefined, keyFrame: Uint8Array): Uint8Array {
  const sets: Record<number, Uint8Array[]> = { [SPS]: [], [PPS]: [] };
  const view = new DataView(keyFrame.buffer, keyFrame.byteOffset, keyFrame.byteLength);
  for (let at = 0; at + 4 < keyFrame.length; ) {
    const length = view.getUint32(at);
    const unit = keyFrame.subarray(at + 4, at + 4 + length);
    sets[unit[0]! & 0x1f]?.push(unit);
    at += 4 + length;
  }
  const sps = sets[SPS]!;
  const pps = sets[PPS]!;
  if (sps.length === 0 || pps.length === 0) {
    if (!given) throw new Error("the H.264 encoder did not describe its stream");
    return given;
  }
  const profile = sps[0]![1]!;
  const parts: number[] = [1, profile, sps[0]![2]!, sps[0]![3]!, 0xff, 0xe0 | sps.length];
  for (const unit of sps) parts.push(unit.length >> 8, unit.length & 0xff, ...unit);
  parts.push(pps.length);
  for (const unit of pps) parts.push(unit.length >> 8, unit.length & 0xff, ...unit);
  // The High profiles say more: 4:2:0 at 8 bits, which is what is drawn on the canvas.
  if ([100, 110, 122, 144].includes(profile)) parts.push(0xfd, 0xf8, 0xf8, 0);
  return Uint8Array.from(parts);
}

/**
 * The AudioSpecificConfig in what an AAC encoder gives as its description: WebCodecs asks
 * for that alone, and Chromium and Firefox give it so. Safari gives the MPEG-4 descriptor
 * around it instead (an ES_Descriptor, as macOS's encoder has it), which put into the file's
 * own descriptor as it was made a sound that players could not open: the configuration is
 * taken out of it (the DecoderSpecificInfo in its DecoderConfigDescriptor).
 */
function audioSpecificConfig(description: Uint8Array): Uint8Array {
  // (An AudioSpecificConfig begins with the kind of AAC, which is never 0: never with 3.)
  if (description[0] !== 3) return description;
  /** The descriptor at `at`: its tag, and where its contents begin and end. */
  const descriptorAt = (at: number) => {
    let length = 0;
    let next = at + 1;
    for (let size = 0; size < 4; size += 1) {
      const byte = description[next++];
      if (byte === undefined) return undefined;
      length = (length << 7) | (byte & 0x7f);
      if (!(byte & 0x80)) break;
    }
    return { tag: description[at], start: next, end: Math.min(description.length, next + length) };
  };
  /** The descriptor tagged `tag` among those from `at` to `end`. */
  const among = (tag: number, at: number, end: number) => {
    while (at < end) {
      const found = descriptorAt(at);
      if (!found) return undefined;
      if (found.tag === tag) return found;
      at = found.end;
    }
    return undefined;
  };
  const stream = descriptorAt(0);
  if (!stream) return description;
  // Past the stream's number and its flags, and what those say follows them.
  const flags = description[stream.start + 2] ?? 0;
  let at = stream.start + 3;
  if (flags & 0x80) at += 2;
  if (flags & 0x40) at += 1 + (description[at] ?? 0);
  if (flags & 0x20) at += 2;
  const decoder = among(4, at, stream.end);
  // (A DecoderConfigDescriptor has thirteen bytes of its own before what it holds.)
  const specific = decoder && among(5, decoder.start + 13, decoder.end);
  return specific && specific.end > specific.start ? description.slice(specific.start, specific.end) : description;
}

interface Sound {
  kind: "copied" | "aac" | "opus";
  take(packet: Packet): Promise<void>;
  /** The track, and when its first sample is shown, in microseconds. */
  finish(): Promise<{ track: Omit<Track, "delay">; first: number } | undefined>;
  close(): void;
}

/** How the sound goes into the new file: copied, or decoded and encoded anew; none where it cannot. */
async function soundFor(audio: AudioTrack): Promise<Sound | undefined> {
  if (audio.codec.startsWith("mp4a.40") && audio.description) return copied(audio);
  if (typeof AudioDecoder === "undefined" || typeof AudioEncoder === "undefined") return undefined;
  const decoding: AudioDecoderConfig = {
    codec: audio.codec,
    sampleRate: audio.sampleRate,
    numberOfChannels: audio.channels,
    ...(audio.description ? { description: audio.description } : {}),
  };
  if (!(await supported(AudioDecoder.isConfigSupported(decoding)))) return undefined;
  // Opus is decoded at 48 kHz whatever its file says.
  const rate = audio.codec === "opus" ? 48000 : audio.sampleRate;
  for (const [codec, kind] of [
    ["mp4a.40.2", "aac"],
    ["opus", "opus"],
  ] as const) {
    const encoding: AudioEncoderConfig = { codec, sampleRate: rate, numberOfChannels: audio.channels, bitrate: SOUND_BITRATE };
    if (await supported(AudioEncoder.isConfigSupported(encoding))) return encodedAnew(decoding, encoding, kind);
  }
  return undefined;
}

/** AAC sound as it is: its samples into the new file unchanged. */
function copied(audio: AudioTrack): Sound {
  const samples: { data: Uint8Array; time: number; duration?: number }[] = [];
  return {
    kind: "copied",
    take: async (packet) => {
      // A copy: the packet shares the memory of the window of the file it was read from.
      samples.push({ data: packet.data.slice(), time: packet.timestamp, duration: packet.duration });
    },
    finish: async () => {
      if (samples.length === 0) return undefined;
      const rate = audio.sampleRate;
      const ticks = (microseconds: number) => Math.round((microseconds * rate) / 1e6);
      const bytes = samples.reduce((sum, one) => sum + one.data.length, 0);
      const seconds = (samples.at(-1)!.time - samples[0]!.time) / 1e6 || 1;
      return {
        first: samples[0]!.time,
        track: {
          kind: "audio",
          timescale: rate,
          entry: mp4a(rate, audio.channels, audio.description!, Math.round((bytes * 8) / seconds)),
          samples: samples.map((one, i) => ({
            data: one.data,
            duration: Math.max(1, one.duration ? ticks(one.duration) : i + 1 < samples.length ? ticks(samples[i + 1]!.time - one.time) : 1024),
            key: true,
          })),
        },
      };
    },
    close: () => {},
  };
}

/** Sound decoded and encoded anew, as AAC or as Opus. */
function encodedAnew(decoding: AudioDecoderConfig, encoding: AudioEncoderConfig, kind: "aac" | "opus"): Sound {
  let problem: unknown;
  const fail = (error: unknown) => {
    problem ??= error;
  };
  const chunks: { data: Uint8Array; time: number; duration?: number }[] = [];
  let description: Uint8Array | undefined;
  const encoder = new AudioEncoder({
    output: (chunk, metadata) => {
      const given = metadata?.decoderConfig?.description;
      if (given && !description) description = kind === "aac" ? audioSpecificConfig(bytesOf(given)) : bytesOf(given);
      const data = new Uint8Array(chunk.byteLength);
      chunk.copyTo(data);
      chunks.push({ data, time: chunk.timestamp, duration: chunk.duration ?? undefined });
    },
    error: fail,
  });
  encoder.configure(encoding);
  const rate = encoding.sampleRate;
  const channels = encoding.numberOfChannels;
  // The decoded sound goes to the encoder in pieces of the encoder's own length: Firefox's
  // Opus encoder took down the whole tab when given Vorbis's pieces (576 samples) instead.
  const each = kind === "aac" ? 1024 : 960;
  let waiting: Float32Array[][] = [];
  let waitingLength = 0;
  let begun: number | undefined;
  let given = 0;
  const give = (length: number) => {
    const planar = new Float32Array(each * channels);
    for (let channel = 0; channel < channels; channel += 1) {
      let at = 0;
      for (const piece of waiting) {
        if (at >= length) break;
        const part = piece[channel]!.subarray(0, length - at);
        planar.set(part, channel * each + at);
        at += part.length;
      }
    }
    // What was given is taken off the front.
    let rest = length;
    while (rest > 0 && waiting.length > 0) {
      const first = waiting[0]!;
      if (first[0]!.length <= rest) {
        rest -= first[0]!.length;
        waiting.shift();
      } else {
        waiting[0] = first.map((plane) => plane.subarray(rest));
        rest = 0;
      }
    }
    waitingLength -= length;
    const timestamp = begun! + Math.round((given * 1e6) / rate);
    given += each;
    const data = new AudioData({ format: "f32-planar", sampleRate: rate, numberOfFrames: each, numberOfChannels: channels, timestamp, data: planar });
    encoder.encode(data);
    data.close();
  };
  const decoder = new AudioDecoder({
    output: (data) => {
      try {
        // (Firefox's Vorbis decoder gives an empty piece first.)
        if (data.numberOfFrames === 0) return;
        if (data.sampleRate !== rate || data.numberOfChannels !== channels) throw new Error("the sound is not as its file said");
        begun ??= data.timestamp;
        const planes = Array.from({ length: channels }, (_, planeIndex) => {
          const plane = new Float32Array(data.numberOfFrames);
          data.copyTo(plane, { planeIndex, format: "f32-planar" });
          return plane;
        });
        waiting.push(planes);
        waitingLength += data.numberOfFrames;
        while (waitingLength >= each) give(each);
      } catch (error) {
        fail(error);
      } finally {
        data.close();
      }
    },
    error: fail,
  });
  decoder.configure(decoding);
  return {
    kind,
    take: async (packet) => {
      if (problem) throw problem;
      while (decoder.decodeQueueSize > QUEUE || encoder.encodeQueueSize > QUEUE) await dequeued(decoder, encoder);
      decoder.decode(new EncodedAudioChunk({ type: "key", timestamp: packet.timestamp, duration: packet.duration, data: packet.data }));
    },
    finish: async () => {
      await decoder.flush();
      // The last piece, filled up with silence.
      if (waitingLength > 0 && !problem) give(waitingLength);
      waiting = [];
      await encoder.flush();
      if (problem) throw problem;
      if (chunks.length === 0) return undefined;
      const ticks = (microseconds: number) => Math.round((microseconds * rate) / 1e6);
      const entry =
        kind === "aac"
          ? description && mp4a(rate, encoding.numberOfChannels, description, SOUND_BITRATE)
          : opus(encoding.numberOfChannels, description);
      if (!entry) throw new Error("the AAC encoder did not describe its sound");
      return {
        first: chunks[0]!.time,
        track: {
          kind: "audio",
          timescale: rate,
          entry,
          samples: chunks.map((one) => ({ data: one.data, duration: Math.max(1, one.duration ? ticks(one.duration) : each), key: true })),
        },
      };
    },
    close: () => {
      for (const codec of [decoder, encoder]) if (codec.state !== "closed") codec.close();
    },
  };
}
