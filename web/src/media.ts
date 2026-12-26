// Pictures and files from the core as URLs a page can show.
//
// The core hands out bytes (downloaded, decrypted and cached there). Here they become object
// URLs, kept per client so that the same picture is fetched once however often it is drawn,
// and is there at once when it comes back a moment later (a room switched to again). Each URL
// holds its bytes in the browser's memory until it is let go of: what nothing shows any more
// is let go of beyond a number (KEPT_UNSHOWN), the longest unseen first. What is on the screen
// is held by what shows it (`useMediaUrl`, `holdMedia`) and never let go of meanwhile. (Until
// December 2026 nothing was let go of: every picture a tab had shown stayed for its life.)

import { useEffect, useMemo, useRef, useState } from "react";
import type { Client, Thumbnail } from "./core";
import { orientationOf, withoutMetadata } from "./metadata";
import { isSvg, svgPng, svgSize } from "./svg";
import { smallerVideo } from "./video";

/** The bytes and the object URL made of them. The bytes are kept for handing them on: the
 * site's policy does not let the page fetch a `blob:` URL (`connect-src`). */
type Made = { url: string; blob: Blob };

/** Media made into a URL, or being made. */
interface Kept {
  made: Promise<Made>;
  /** What was made, once it is. */
  done?: Made;
  /** How many hold it: what shows it on the screen now. */
  holders: number;
}

/**
 * How much is kept of what nothing shows: so many URLs, and so many bytes of them; the one
 * seen last is kept whatever its size. (A test lowers the number, to see it happen.)
 */
export const KEPT_UNSHOWN = { urls: 200, bytes: 64 * 1024 * 1024 };

/** A client's media by key: all of it, and of it what nobody holds, the longest unseen first. */
interface Media {
  all: Map<string, Kept>;
  unshown: Map<string, Kept>;
  unshownBytes: number;
}
const media = new WeakMap<Client, Media>();

function mediaOf(client: Client): Media {
  let of = media.get(client);
  if (!of) media.set(client, (of = { all: new Map(), unshown: new Map(), unshownBytes: 0 }));
  return of;
}

/** Pictures as dots, which a browser only ever shows: no SVG, which can hold scripts. */
const SHOWN_AS_IS = /^(image\/(png|apng|jpeg|pjpeg|gif|webp|avif|bmp|x-ms-bmp|heic|heif|tiff)|video\/[a-z0-9.+-]+|audio\/[a-z0-9.+-]+)$/;

/**
 * The type a file from someone else is given here, where the browser can be asked to show
 * it (a blob's address, opened in a tab of its own): what the sender said it is, if that is
 * a picture made of dots, a video or a sound; anything else (a web page, an SVG picture,
 * which can hold scripts and run them as this site) only as bytes to be saved.
 */
export function shownType(mime?: string | null): string {
  const said = (mime ?? "").split(";")[0]!.trim().toLowerCase();
  return SHOWN_AS_IS.test(said) ? said : "application/octet-stream";
}

/**
 * Whether media may be opened in a tab of its own, which goes to the blob itself, as an `img` or
 * a `video` in the viewer does not: only the very URL held for this client, of a kind that is
 * shown as it is (`shownType`), whose bytes begin as that kind does. What its sender calls it is
 * not enough.
 */
export async function opensInTab(client: Client, source: string, url: string, mime?: string | null): Promise<boolean> {
  const held = media.get(client)?.all.get(source)?.done;
  if (!held || held.url !== url || held.blob.type !== shownType(mime)) return false;
  const head = String.fromCharCode(...new Uint8Array(await held.blob.slice(0, 16).arrayBuffer()));
  switch (held.blob.type) {
    case "image/png":
    case "image/apng": return head.startsWith("\x89PNG\r\n\x1a\n");
    case "image/jpeg":
    case "image/pjpeg": return head.startsWith("\xff\xd8\xff");
    case "image/gif": return head.startsWith("GIF87a") || head.startsWith("GIF89a");
    case "image/webp": return head.startsWith("RIFF") && head.startsWith("WEBP", 8);
    case "image/avif": return head.startsWith("ftypavif", 4) || head.startsWith("ftypavis", 4);
    case "video/webm": return head.startsWith("\x1a\x45\xdf\xa3");
    case "video/mp4": return head.startsWith("ftyp", 4);
    case "video/ogg": return head.startsWith("OggS");
    default: return false;
  }
}

function make(of: Media, key: string, load: () => Promise<Uint8Array>, mime?: string): Kept {
  const known = of.all.get(key);
  if (known) return known;
  const kept: Kept = {
    made: load().then((bytes) => {
      const blob = new Blob([bytes as BlobPart], { type: shownType(mime) });
      return { url: URL.createObjectURL(blob), blob };
    }),
    holders: 0,
  };
  of.all.set(key, kept);
  kept.made.then(
    (done) => {
      kept.done = done;
      // Made for nothing that holds it (a notification's picture, a download), or no longer
      // held by the time it came.
      if (kept.holders === 0) unshown(of, key, kept);
    },
    // A failed download may work later; do not remember it.
    () => of.all.get(key) === kept && of.all.delete(key),
  );
  return kept;
}

/** Puts media nobody holds last among those, and lets go of the longest unseen beyond what is kept. */
function unshown(of: Media, key: string, one: Kept): void {
  if (!one.done) return;
  if (of.all.get(key) !== one) {
    // Replaced on retry. Anyone still displaying the old URL held it until now.
    URL.revokeObjectURL(one.done.url);
    return;
  }
  if (of.unshown.delete(key)) of.unshownBytes -= one.done.blob.size;
  of.unshown.set(key, one);
  of.unshownBytes += one.done.blob.size;
  for (const [oldest, gone] of of.unshown) {
    if (oldest === key || (of.unshown.size <= KEPT_UNSHOWN.urls && of.unshownBytes <= KEPT_UNSHOWN.bytes)) break;
    of.unshown.delete(oldest);
    of.all.delete(oldest);
    of.unshownBytes -= gone.done!.blob.size;
    URL.revokeObjectURL(gone.done!.url);
  }
}

/** Media held by what shows it: its URL, and how to let go of it once that no longer does. */
export interface Held {
  url: Promise<string>;
  /** An explicit retry should use a new request while other holders may still use this URL. */
  forget(): void;
  release(): void;
}

/**
 * Holds the media that `key` names among all (made of the bytes `load` resolves to, the first
 * time): its URL is not let go of before `release`.
 */
export function holdMedia(client: Client, key: string, load: () => Promise<Uint8Array>, mime?: string): Held {
  const of = mediaOf(client);
  const one = make(of, key, load, mime);
  one.holders += 1;
  if (one.done && of.unshown.delete(key)) of.unshownBytes -= one.done.blob.size;
  let held = true;
  return {
    url: one.made.then((made) => made.url),
    forget: () => {
      if (held && of.all.get(key) === one) of.all.delete(key);
    },
    release: () => {
      if (!held) return;
      held = false;
      one.holders -= 1;
      if (one.holders === 0) unshown(of, key, one);
    },
  };
}

/** Media for a moment (a notification's picture, a download): not held, and the latest seen of what is not. */
function seen(client: Client, key: string, load: () => Promise<Uint8Array>, mime?: string): Promise<Made> {
  const of = mediaOf(client);
  const one = make(of, key, load, mime);
  if (one.holders === 0) unshown(of, key, one);
  return one.made;
}

/**
 * An object URL for the bytes that `load` resolves to, for a moment (what shows it holds it:
 * `holdMedia`); `key` names them among all media.
 */
export function mediaUrl(client: Client, key: string, load: () => Promise<Uint8Array>, mime?: string): Promise<string> {
  return seen(client, key, load, mime).then((one) => one.url);
}

/** The bytes of an attachment, as `useMedia` shows them, for handing on (sharing). */
export function mediaBlob(client: Client, source: string, mime?: string | null): Promise<Blob> {
  return seen(client, source, () => client.media(source), mime ?? undefined).then((one) => one.blob);
}

/** The URL of a small square version of an `mxc://` picture, once it has loaded; `failed` if it could not be. */
export function useAvatar(client: Client, mxcUri: string | null | undefined, size = 96): string | "failed" | undefined {
  return useMediaUrl(client, mxcUri ? `avatar ${size} ${mxcUri}` : undefined, () => client.avatar(mxcUri!, size));
}

/** The URL of an attachment, once it has loaded; `failed` if it could not be. An SVG drawing's is a PNG of it (`shownMedia`). */
export function useMedia(client: Client, source: string | undefined, mime?: string | null): string | "failed" | undefined {
  const shown = source ? shownMedia(client, source, mime, false, false) : undefined;
  return useMediaUrl(client, shown?.key, shown?.load ?? (() => client.media(source!)), shown?.mime);
}

/**
 * An attachment as it is shown: its key among all media, how its bytes are had, and the type
 * they are given. An SVG drawing's are a PNG drawn of it here (svg.ts), never its own: as
 * large as a small version is, or `whole`, as large as a picture is sent; known by a key of
 * their own, apart from the drawing's bytes as they are saved or shared.
 */
function shownMedia(client: Client, source: string, mime: string | null | undefined, whole: boolean, fresh: boolean) {
  if (!isSvg(mime)) return { key: source, load: () => client.media(source, fresh), mime: mime ?? undefined };
  const side = whole ? SENT_SIDE : THUMBNAIL_SIDE;
  const load = async () => {
    const drawn = await svgPng(await client.media(source, fresh), side);
    if (!drawn) throw new Error("this drawing cannot be drawn here");
    return drawn.bytes;
  };
  return { key: `svg ${side} ${source}`, load, mime: "image/png" };
}

type PictureResult =
  | { state: "loading" | "slow" | "failed" }
  | { state: "ready"; url: string; ratio: number };

/**
 * A picture is ready once the browser can draw it. A slow attempt may still succeed until
 * retried. An SVG drawing is a PNG drawn of it (`shownMedia`), as large as a small version, or
 * `whole`, for the viewer.
 */
export function usePictureMedia(client: Client, source: string | undefined, mime?: string | null, whole = false) {
  const [again, setAgain] = useState<{ source: string; client: Client }>();
  const fresh = again && again.source === source && again.client === client ? again : undefined;
  const request = useMemo(() => ({ source, client, mime, whole, fresh }), [source, client, mime, whole, fresh]);
  const [result, setResult] = useState<{ request: typeof request; picture: PictureResult }>();
  const held = useRef<Held>(undefined);
  useEffect(() => {
    if (!request.source) return;
    let active = true;
    let image: HTMLImageElement | undefined;
    const shown = shownMedia(client, request.source, request.mime, request.whole, !!request.fresh);
    const attachment = holdMedia(client, shown.key, shown.load, shown.mime);
    held.current = attachment;
    const finish = (picture: PictureResult) => { if (active) setResult({ request, picture }); };
    const timer = window.setTimeout(() => finish({ state: "slow" }), 10_000);
    void attachment.url.then(async (url) => {
      if (!active) return;
      image = new Image();
      image.src = url;
      await image.decode();
      finish({ state: "ready", url, ratio: image.naturalWidth / image.naturalHeight });
    }).catch(() => finish({ state: "failed" })).finally(() => {
      clearTimeout(timer);
      image?.removeAttribute("src");
      image = undefined;
    });
    return () => {
      active = false;
      clearTimeout(timer);
      image?.removeAttribute("src");
      held.current = undefined;
      attachment.release();
    };
  }, [request, client]);
  const retry = () => {
    if (!source) return;
    held.current?.forget();
    setAgain({ source, client });
  };
  const picture: PictureResult = result?.request === request ? result.picture : { state: "loading" };
  return { picture, retry };
}

/**
 * The URL of the media `key` names among all (none for no key; made of the bytes `load`
 * resolves to, the first time), once it has loaded; `failed` if it could not be. Held for as
 * long as the component shows it.
 */
export function useMediaUrl(
  client: Client,
  key: string | undefined,
  load: () => Promise<Uint8Array>,
  mime?: string,
): string | "failed" | undefined {
  // (Kept with what it is for: right after `key` changes, the last one's is not handed out
  // as if it were the new one's, as a viewer moving between files would show it.)
  const [url, setUrl] = useState<{ key: string; client: Client; url: string | "failed" }>();
  useEffect(() => {
    setUrl(undefined);
    if (!key) return;
    let current = true;
    const held = holdMedia(client, key, load, mime);
    held.url.then(
      (loaded) => current && setUrl({ key, client, url: loaded }),
      () => current && setUrl({ key, client, url: "failed" }),
    );
    return () => {
      current = false;
      held.release();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [client, key]);
  return url && url.key === key && url.client === client ? url.url : undefined;
}

/**
 * The room a picture or a video takes in a conversation, by the measure Element uses: at
 * most 324 wide and high, at most 183 wide when it is taller than wide, and never more
 * than it has. Nothing for one that does not say how large it is.
 */
export function previewSize(width?: number | null, height?: number | null): { width: number; height: number } | undefined {
  if (!width || !height) return undefined;
  const most = { width: width < height ? 183 : 324, height: 324 };
  const scale = Math.min(1, most.width / width, most.height / height);
  return { width: Math.max(1, Math.round(width * scale)), height: Math.max(1, Math.round(height * scale)) };
}

/** Saves an attachment as a file on the user's machine. */
export async function download(client: Client, source: string, filename: string, mime?: string | null): Promise<void> {
  const link = document.createElement("a");
  link.href = await mediaUrl(client, source, () => client.media(source), mime ?? undefined);
  link.download = filename;
  link.click();
}

/** How long reading a video's or a sound's own description of itself may take. */
const PROBE_MS = 4000;

/** What a video or a sound file says about itself: how long it plays, and a video's size. */
function probe(file: File, kind: "video" | "audio"): Promise<{ duration?: number; width?: number; height?: number }> {
  return new Promise((resolve) => {
    const element = document.createElement(kind);
    const url = URL.createObjectURL(file);
    const done = (found: { duration?: number; width?: number; height?: number }) => {
      clearTimeout(timer);
      URL.revokeObjectURL(url);
      resolve(found);
    };
    // A file the browser cannot play still goes out, without these.
    const timer = setTimeout(() => done({}), PROBE_MS);
    element.onerror = () => done({});
    element.onloadedmetadata = () => {
      const duration = Number.isFinite(element.duration) ? Math.round(element.duration * 1000) : undefined;
      const video = element instanceof HTMLVideoElement && element.videoWidth > 0 ? element : undefined;
      done({ duration, width: video?.videoWidth, height: video?.videoHeight });
    };
    element.preload = "metadata";
    element.src = url;
  });
}

/** The longest side of a thumbnail, in pixels. */
const THUMBNAIL_SIDE = 800;

/** A small copy of `source` drawn on a canvas, as a JPEG, or a PNG where there may be transparency. */
async function shrink(
  source: CanvasImageSource & { width: number; height: number },
  keepAlpha: boolean,
): Promise<Thumbnail | undefined> {
  const scale = Math.min(1, THUMBNAIL_SIDE / Math.max(source.width, source.height));
  const width = Math.max(1, Math.round(source.width * scale));
  const height = Math.max(1, Math.round(source.height * scale));
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext("2d");
  if (!ctx) return undefined;
  ctx.drawImage(source, 0, 0, width, height);
  const mime = keepAlpha ? "image/png" : "image/jpeg";
  const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, mime, 0.85));
  if (!blob) return undefined;
  return { mime, bytes: new Uint8Array(await blob.arrayBuffer()), width, height };
}

/** A frame from early in the video, as a picture, if the browser can play it. */
function videoFrame(file: File): Promise<Thumbnail | undefined> {
  return new Promise((resolve) => {
    const video = document.createElement("video");
    const url = URL.createObjectURL(file);
    const done = (found: Thumbnail | undefined) => {
      clearTimeout(timer);
      URL.revokeObjectURL(url);
      resolve(found);
    };
    const timer = setTimeout(() => done(undefined), PROBE_MS);
    video.onerror = () => done(undefined);
    video.onloadedmetadata = () => {
      // A moment in, where there is usually a picture rather than a black start.
      video.currentTime = Math.min(1, Number.isFinite(video.duration) ? video.duration / 10 : 0);
    };
    video.onseeked = () => {
      if (video.videoWidth === 0) return done(undefined);
      shrink(Object.assign(video, { width: video.videoWidth, height: video.videoHeight }), false).then(done, () => done(undefined));
    };
    video.muted = true;
    video.preload = "auto";
    video.src = url;
  });
}

const SMALLER_KEY = "smaltino.send-smaller";

/** The longer side, in pixels, of a picture as it is sent, unless it is sent as it is. */
const SENT_SIDE = 2048;

/** Whether pictures are made smaller before they are sent (and videos larger than 720p): they are unless switched off. */
export function sendSmaller(): boolean {
  try {
    return localStorage.getItem(SMALLER_KEY) !== "off";
  } catch {
    return true;
  }
}

export function chooseSendSmaller(on: boolean): void {
  try {
    if (on) localStorage.removeItem(SMALLER_KEY);
    else localStorage.setItem(SMALLER_KEY, "off");
  } catch {
    // Not kept, then.
  }
}

/** Whether a PNG or WebP picture moves (APNG, animated WebP): one that does is sent as it is. */
function moves(bytes: Uint8Array, mime: string): boolean {
  const mark = mime === "image/png" ? "acTL" : "ANIM";
  // Both say so near their start, before the pictures themselves.
  const head = new TextDecoder("latin1").decode(bytes.subarray(0, Math.min(bytes.length, 4096)));
  return head.includes(mark);
}

/**
 * A picture as it is sent when pictures go smaller (Element X does the same): a photo at
 * most [SENT_SIDE] pixels on its longer side, saved again as JPEG, which also leaves out
 * the notes the camera wrote into it (where it was taken among them) and puts it the right
 * way up; a PNG only brought down where it is larger than that, keeping its clear parts.
 * Nothing for one that is sent as it is: a GIF, one that moves, or one the browser cannot
 * read.
 */
async function madeSmaller(
  bitmap: ImageBitmap,
  bytes: Uint8Array,
  mime: string,
): Promise<{ bytes: Uint8Array; mime: string; width: number; height: number } | undefined> {
  const photo = mime === "image/jpeg" || mime === "image/heic" || mime === "image/heif" || (mime === "image/webp" && !moves(bytes, mime));
  const png = mime === "image/png" && !moves(bytes, mime);
  const longer = Math.max(bitmap.width, bitmap.height);
  if (!photo && !(png && longer > SENT_SIDE)) return undefined;
  const scale = Math.min(1, SENT_SIDE / longer);
  const width = Math.max(1, Math.round(bitmap.width * scale));
  const height = Math.max(1, Math.round(bitmap.height * scale));
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext("2d");
  if (!ctx) return undefined;
  ctx.drawImage(bitmap, 0, 0, width, height);
  const made = photo ? "image/jpeg" : "image/png";
  const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, made, 0.88));
  if (!blob) return undefined;
  return { bytes: new Uint8Array(await blob.arrayBuffer()), mime: made, width, height };
}

/**
 * A photo saved again as JPEG at its full size, upright, without the camera's notes; nothing
 * where the browser cannot draw one so large (Safari on a phone draws no more than about 16
 * million pixels at once), and it goes as it is.
 */
async function asFullJpeg(bitmap: ImageBitmap): Promise<{ bytes: Uint8Array; mime: string; width: number; height: number } | undefined> {
  const canvas = document.createElement("canvas");
  canvas.width = bitmap.width;
  canvas.height = bitmap.height;
  const ctx = canvas.getContext("2d");
  if (!ctx) return undefined;
  ctx.drawImage(bitmap, 0, 0);
  const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/jpeg", 0.92));
  if (!blob) return undefined;
  return { bytes: new Uint8Array(await blob.arrayBuffer()), mime: "image/jpeg", width: bitmap.width, height: bitmap.height };
}

/** A file's name with the ending that says what kind of picture was made of it: a JPEG, or a PNG. */
function endingAs(mime: string, name: string): string {
  const [ending, has] = mime === "image/png" ? [".png", /\.png$/i] : [".jpg", /\.jpe?g$/i];
  return has.test(name) ? name : name.replace(/\.[^./]+$/, "") + ending;
}

/**
 * A file picked or pasted by the user, read into what the core wants; a picture made smaller
 * where pictures go smaller, and a video larger than 720p made 720p then; a picture, a sound
 * or a video without its private metadata either way. Fails, in words for the user, for a
 * picture whose file is so damaged that those cannot be taken out: it is not to be sent.
 */
export async function readFile(client: Client, file: File): Promise<{
  name: string;
  mime: string;
  bytes: Uint8Array;
  width?: number;
  height?: number;
  duration?: number;
  thumbnail?: Thumbnail;
}> {
  let mime = file.type || "application/octet-stream";
  let name = file.name || "file";
  // Firefox's name for every .ogg file; only the file itself says whether it has a picture.
  if (mime === "application/ogg") mime = (await probe(file, "video")).width ? "video/ogg" : "audio/ogg";
  // Larger than 720p, where pictures go smaller, a video goes as 720p (as on Android): read
  // is only the file that goes.
  const smaller = mime.startsWith("video/") && sendSmaller() ? await smallerVideo(file) : undefined;
  if (smaller) {
    file = smaller;
    ({ name, type: mime } = smaller);
  }
  let bytes: Uint8Array = new Uint8Array(await file.arrayBuffer());
  let known: { width?: number; height?: number; duration?: number; thumbnail?: Thumbnail } = {};
  if (isSvg(mime)) {
    // An SVG drawing goes as it is, with the size it says it has, and a PNG of it as its
    // small version: servers make none of SVG, and other apps show that (svg.ts). Where it
    // cannot be drawn, it goes without, as it went before.
    known = { ...svgSize(bytes), thumbnail: await svgPng(bytes, THUMBNAIL_SIDE) };
  } else if (mime.startsWith("image/")) {
    try {
      // (Turned as its orientation note says, as the browser shows it.)
      const bitmap = await createImageBitmap(file);
      known = { width: bitmap.width, height: bitmap.height };
      // Not made smaller, a HEIC photo goes as JPEG all the same, at its full size: other
      // browsers than Safari cannot show HEIC. Only a browser that reads HEIC can do this
      // (Safari; elsewhere createImageBitmap has failed above, and it goes as it is). So
      // does a JPEG whose orientation note says it is to be turned: it goes upright, as on
      // Android and iOS (the note is all that would be left of its notes otherwise).
      const smaller = sendSmaller()
        ? await madeSmaller(bitmap, bytes, mime)
        : mime === "image/heic" || mime === "image/heif" || (mime === "image/jpeg" && orientationOf(bytes) !== 1)
          ? await asFullJpeg(bitmap)
          : undefined;
      if (smaller) {
        if (smaller.mime !== mime) name = endingAs(smaller.mime, name);
        ({ bytes, mime } = smaller);
        known = { width: smaller.width, height: smaller.height };
      }
      // A picture bigger than a thumbnail gets one; a small one is its own.
      if (Math.max(bitmap.width, bitmap.height) > THUMBNAIL_SIDE) {
        known.thumbnail = await shrink(bitmap, mime === "image/png" || mime === "image/gif" || mime === "image/webp");
      }
      bitmap.close();
    } catch {
      // Not a picture the browser can read; it goes as it is.
    }
  } else if (mime.startsWith("video/")) {
    // Its shape, its length and a picture of it, from the file that goes.
    known = { ...(await probe(file, "video")), thumbnail: await videoFrame(file) };
  } else if (mime.startsWith("audio/")) {
    known = await probe(file, "audio");
  }
  // Whatever goes as it is, or was made here, goes without what it says of where, when and by
  // whom it was made: a picture's EXIF, XMP and comments, which the core takes out of the kinds
  // that every app can show; a sound's tags, a video's place and dates and its timed metadata
  // (where it was, moment by moment), and what a HEIC photo says (metadata.ts). Without anything
  // of the picture or the sound being coded again, but for a picture whose file is damaged.
  const left = mime.startsWith("image/") ? await client.pictureForMessage(bytes, name) : undefined;
  if (left && left.type !== "other") {
    ({ bytes } = left);
    if (left.type === "anew") {
      if (left.mime !== mime) name = endingAs(left.mime, name);
      ({ mime } = left);
      known = { ...known, width: left.width, height: left.height };
    }
  } else if (/^(image|audio|video)\//.test(mime)) {
    bytes = withoutMetadata(bytes);
  }
  return { name, mime, bytes, ...known };
}

/**
 * A picture chosen for a pack, for the core, which takes out its private metadata, makes a large
 * one smaller and refuses what not every app can show (`stickers/by_hand.rs`): as it is. Only a
 * photo larger than one goes in a message, and a HEIC one, which the core cannot read, is
 * made a JPEG of that size first, where the browser can (for HEIC only Safari).
 */
export async function readForPack(file: File): Promise<Uint8Array> {
  let bytes: Uint8Array = new Uint8Array(await file.arrayBuffer());
  if (/^image\/(jpeg|heic|heif)$/.test(file.type)) {
    const bitmap = await createImageBitmap(file).catch(() => undefined);
    if (bitmap && (file.type !== "image/jpeg" || Math.max(bitmap.width, bitmap.height) > SENT_SIDE)) {
      bytes = (await madeSmaller(bitmap, bytes, file.type))?.bytes ?? bytes;
    }
    bitmap?.close();
  }
  return bytes;
}

/** "0:07", "12:40", "1:02:05" */
export function playTime(milliseconds: number): string {
  const seconds = Math.round(milliseconds / 1000);
  const [h, m, s] = [Math.floor(seconds / 3600), Math.floor((seconds % 3600) / 60), seconds % 60];
  const two = (n: number) => String(n).padStart(2, "0");
  return h > 0 ? `${h}:${two(m)}:${two(s)}` : `${m}:${two(s)}`;
}

/** The kind of a file, by the end of its name ("PDF"); none where it has no such end. */
export function fileKind(name: string): string | undefined {
  return /[^.]\.([a-z0-9]{1,5})$/i.exec(name)?.[1]?.toUpperCase();
}

/** "1.4 MB" */
export function fileSize(bytes: number): string {
  const units = ["bytes", "kB", "MB", "GB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1000;
    unit += 1;
  }
  return `${unit === 0 ? value : value.toFixed(value < 10 ? 1 : 0)} ${units[unit]}`;
}

/** What a recording gives once stopped: the sound, how long it is, and its loudness over time. */
export interface Recorded {
  name: string;
  mime: string;
  bytes: Uint8Array;
  duration: number;
  waveform: Float32Array;
}

/**
 * What `stop()` throws for a recording that went on but has no sound in it: the microphone
 * gave nothing in that time. (Safari then gives a file of 0 or 5 bytes, which nothing can
 * play; its microphone can take a while to start giving sound, more than a second for the
 * stand-in one of Playwright's WebKit on a busy Mac.)
 */
export class NothingRecorded extends Error {
  constructor() {
    super("Nothing was recorded.");
  }
}

export interface Recording {
  /**
   * Ends the recording and gives what was recorded; nothing when it was stopped at once (a
   * slip of the finger). Throws `NothingRecorded` when it went on but has no sound in it.
   */
  stop(): Promise<Recorded | undefined>;
  /** Ends the recording and throws it away. */
  cancel(): void;
}

/** Whether this browser can record sound. */
export function canRecord(): boolean {
  return typeof MediaRecorder !== "undefined" && !!navigator.mediaDevices?.getUserMedia;
}

/** A recording shorter than this was stopped at once, or holds too little to be a message. */
const SHORTEST_MS = 300;
/** A recording this small that cannot be read has no sound in it (Safari's has 5 bytes). */
const UNREADABLE_BYTES = 1024;

const RECORDING_TYPES: [string, string][] = [
  ["audio/ogg;codecs=opus", "ogg"],
  ["audio/webm;codecs=opus", "webm"],
  ["audio/mp4", "m4a"],
];

/**
 * Starts recording from the microphone; the browser asks the user for it the first time.
 * `ended` is called where the recording ends by itself (the microphone was taken out, or
 * failed): what was recorded until then is there for `stop()` as ever.
 */
export async function startRecording(ended: () => void): Promise<Recording> {
  const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
  const release = () => stream.getTracks().forEach((track) => track.stop());
  const chunks: Blob[] = [];
  const [type, extension] = RECORDING_TYPES.find(([t]) => MediaRecorder.isTypeSupported(t)) ?? ["", "webm"];
  const started = performance.now();
  let lasted = 0;
  let asked = false;
  let recorder: MediaRecorder;
  let over: Promise<void>;
  try {
    recorder = new MediaRecorder(stream, type ? { mimeType: type } : undefined);
    recorder.ondataavailable = (event) => {
      if (event.data.size > 0) chunks.push(event.data);
    };
    over = new Promise((resolve) => {
      recorder.onstop = () => {
        lasted = Math.round(performance.now() - started);
        release();
        resolve();
        if (!asked) ended();
      };
    });
    recorder.start();
  } catch (e) {
    // (The microphone is not left open behind a recorder that would not begin.)
    release();
    throw e;
  }
  return {
    stop: async () => {
      asked = true;
      if (recorder.state !== "inactive") recorder.stop();
      await over;
      if (lasted < SHORTEST_MS) return undefined;
      const mime = (recorder.mimeType || type || "audio/webm").split(";")[0]!;
      const blob = new Blob(chunks, { type: mime });
      const stamp = new Date().toISOString().slice(0, 19).replace(/[T:]/g, "-");
      const bytes = new Uint8Array(await blob.arrayBuffer());
      const heard = await listen(blob);
      // No sound in it: nothing at all, a few bytes no browser can read, or less sound
      // than a slip of the finger gives. (One that this browser's own decoder cannot
      // read but that has something in it still goes, without its loudness.)
      const silent = heard ? heard.duration < SHORTEST_MS : bytes.length < UNREADABLE_BYTES;
      if (silent) throw new NothingRecorded();
      return {
        name: `voice-${stamp}.${extension}`,
        mime,
        // (Without whatever the browser wrote into it besides the sound.)
        bytes: withoutMetadata(bytes),
        // How long it is: as long as the sound in it, which in Safari can be less than the
        // time it was recorded for.
        duration: heard?.duration ?? lasted,
        waveform: heard?.waveform ?? new Float32Array(),
      };
    },
    cancel: () => {
      recorder.onstop = null;
      try {
        if (recorder.state !== "inactive") recorder.stop();
      } finally {
        release();
      }
    },
  };
}

/**
 * What a recording holds: how long its sound lasts, and its loudness over time in a hundred
 * values from 0 to 1. Nothing if it cannot be read.
 */
async function listen(blob: Blob): Promise<{ duration: number; waveform: Float32Array } | undefined> {
  if (blob.size === 0) return { duration: 0, waveform: new Float32Array() };
  try {
    const context = new AudioContext();
    try {
      const decoded = await context.decodeAudioData(await blob.arrayBuffer());
      return { duration: Math.round(decoded.duration * 1000), waveform: loudness(decoded) };
    } finally {
      await context.close();
    }
  } catch {
    return undefined;
  }
}

/** The loudness of decoded sound over time, in a hundred values from 0 to 1. */
function loudness(decoded: AudioBuffer): Float32Array {
  const samples = decoded.getChannelData(0);
  const bars = 100;
  const per = Math.max(1, Math.floor(samples.length / bars));
  const out = new Float32Array(bars);
  let peak = 0;
  for (let bar = 0; bar < bars; bar += 1) {
    let sum = 0;
    for (let i = bar * per; i < (bar + 1) * per && i < samples.length; i += 1) sum += Math.abs(samples[i]!);
    out[bar] = sum / per;
    peak = Math.max(peak, out[bar]!);
  }
  if (peak > 0) for (let bar = 0; bar < bars; bar += 1) out[bar] = out[bar]! / peak;
  return out;
}
