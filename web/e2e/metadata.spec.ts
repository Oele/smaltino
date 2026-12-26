import { spawnSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { expect, type Page, test } from "@playwright/test";
import { orientationOf, SAMPLE_MARK, withoutMetadata } from "../src/metadata";
import { apiToken, createPlainRoom, downloadMedia, LAB, rawEvents, register, runId, type User } from "./lab";

// Pictures, sounds and videos go without what they say of where, when and by whom they were
// made (src/metadata.ts; of a JPEG, PNG, GIF or WebP the core, asked in src/media.ts), and
// without anything else of them changing. The samples, with such metadata in them and nobody
// named, are in tests/fixtures/metadata (made by make.py there); Android's MediaMetadataTest and
// iOS's MediaMetadataTests strip the same ones.

const SAMPLES = resolve("../tests/fixtures/metadata");

interface Sample {
  mime: string;
  width?: number;
  height?: number;
  frames?: number;
  durationMs?: number;
  orientation?: number;
  /** How many tracks of timed metadata a video has: they stay, their samples blanked. */
  timed?: number;
  /** A picture whose file is not made as its kind should be. */
  damaged?: boolean;
  /** What such a picture is written anew as; without it, it goes as it is all the same (what is whole of it). */
  anew?: string;
  /** Such a picture that moves, and is not to be sent. */
  refused?: boolean;
  /** What must be gone after stripping (in Latin-1). */
  forbidden: string[];
  /** What must still be there: what showing or playing it needs. */
  kept: string[];
}

const expected = JSON.parse(readFileSync(join(SAMPLES, "expected.json"), "utf8")) as Record<string, Sample>;
/** The pictures that the core looks after: sent through the lab below. */
const pictures = Object.keys(expected).filter((name) => /^image\/(jpeg|png|gif|webp)$/.test(expected[name]!.mime));

function sample(name: string): Uint8Array {
  return new Uint8Array(readFileSync(join(SAMPLES, name)));
}

function holds(bytes: Uint8Array, text: string): boolean {
  return Buffer.from(bytes).includes(Buffer.from(text, "latin1"));
}

/** What ffprobe says of a sound or a video: its length in milliseconds, and its pictures' size. */
function probed(path: string): { durationMs: number; width?: number; height?: number } {
  const result = spawnSync("ffprobe", ["-v", "error", "-show_entries", "format=duration:stream=width,height", "-of", "json", path], { encoding: "utf8" });
  if (result.status !== 0) throw new Error(`ffprobe failed on ${path}: ${result.stderr}`);
  const said = JSON.parse(result.stdout) as { format: { duration: string }; streams: { width?: number; height?: number }[] };
  const picture = said.streams.find((stream) => stream.width);
  return { durationMs: Math.round(Number(said.format.duration) * 1000), width: picture?.width, height: picture?.height };
}

/** The sound and the pictures of a file, decoded by ffmpeg, as a checksum. */
function decoded(path: string): string {
  const result = spawnSync("ffmpeg", ["-v", "error", "-i", path, "-map", "0:v?", "-map", "0:a?", "-f", "md5", "-"], { encoding: "utf8" });
  if (result.status !== 0) throw new Error(`ffmpeg failed on ${path}: ${result.stderr}`);
  return result.stdout.trim();
}

/** A file's streams, as ffprobe sees them: their kind and four-letter code ("data,mebx"). */
function streams(path: string): string[] {
  const result = spawnSync("ffprobe", ["-v", "error", "-show_entries", "stream=codec_type,codec_tag_string", "-of", "csv=p=0", path], { encoding: "utf8" });
  if (result.status !== 0) throw new Error(`ffprobe failed on ${path}: ${result.stderr}`);
  return result.stdout.trim().split("\n");
}

/** The samples of a file's data stream `index` (timed metadata), one after another as they are. */
function dataSamples(path: string, index: number): Buffer {
  const result = spawnSync("ffmpeg", ["-v", "error", "-i", path, "-map", `0:d:${index}`, "-c", "copy", "-f", "data", "-"], { maxBuffer: 1 << 24 });
  if (result.status !== 0) throw new Error(`ffmpeg failed on ${path}: ${result.stderr}`);
  return result.stdout;
}

type Facts = { width: number; height: number; frames: number; durationMs: number; pixels: string } | "unreadable";

/** What this browser shows of a picture: its size (turned as its note says), frames and how long they last together, and a checksum of the first one's pixels. */
function pictureFacts(page: Page, bytes: Uint8Array, mime: string): Promise<Facts> {
  return page.evaluate(
    async ({ data, mime }) => {
      const blob = new Blob([Uint8Array.from(atob(data), (c) => c.charCodeAt(0))], { type: mime });
      let bitmap: ImageBitmap;
      try {
        bitmap = await createImageBitmap(blob);
      } catch {
        return "unreadable" as const;
      }
      const facts = { width: bitmap.width, height: bitmap.height, frames: 1, durationMs: 0, pixels: "" };
      const drawn = new OffscreenCanvas(bitmap.width, bitmap.height).getContext("2d")!;
      drawn.drawImage(bitmap, 0, 0);
      bitmap.close();
      const digest = await crypto.subtle.digest("SHA-256", drawn.getImageData(0, 0, facts.width, facts.height).data);
      facts.pixels = Array.from(new Uint8Array(digest), (value) => value.toString(16).padStart(2, "0")).join("");
      // Chromium's ImageDecoder counts the frames of a GIF, an animated WebP or PNG.
      type Decoder = {
        tracks: { ready: Promise<void>; selectedTrack: { frameCount: number } | null };
        decode(options: { frameIndex: number }): Promise<{ image: { duration: number | null; close(): void } }>;
        close(): void;
      };
      const ImageDecoder = (window as unknown as { ImageDecoder?: { new (init: { data: ArrayBuffer; type: string }): Decoder; isTypeSupported(type: string): Promise<boolean> } }).ImageDecoder;
      if (ImageDecoder && (await ImageDecoder.isTypeSupported(mime))) {
        const decoder = new ImageDecoder({ data: await blob.arrayBuffer(), type: mime });
        await decoder.tracks.ready;
        facts.frames = decoder.tracks.selectedTrack?.frameCount ?? 1;
        for (let index = 0; index < facts.frames; index++) {
          const { image } = await decoder.decode({ frameIndex: index });
          facts.durationMs += (image.duration ?? 0) / 1000;
          image.close();
        }
        decoder.close();
      }
      return facts;
    },
    { data: Buffer.from(bytes).toString("base64"), mime },
  );
}

test("every sample loses its metadata, and keeps its pictures, frames and sound", async ({ page }, testInfo) => {
  await page.goto("/");
  const samples = Object.entries(expected).filter(([name]) => !pictures.includes(name));
  expect(samples.length).toBeGreaterThanOrEqual(14);
  for (const [name, about] of samples) {
    const original = sample(name);
    const stripped = withoutMetadata(sample(name));
    for (const gone of about.forbidden) expect(holds(stripped, gone), `${name} without ${JSON.stringify(gone)}`).toBe(false);
    for (const kept of about.kept) expect(holds(stripped, kept), `${name} still with ${JSON.stringify(kept)}`).toBe(true);
    expect(holds(stripped, SAMPLE_MARK), `${name}: no marker left`).toBe(false);
    // Stripped again, nothing changes.
    expect(Buffer.from(withoutMetadata(stripped.slice())).equals(Buffer.from(stripped)), `${name} stripped twice`).toBe(true);

    if (about.mime.startsWith("image/")) {
      const before = await pictureFacts(page, original, about.mime);
      const after = await pictureFacts(page, stripped, about.mime);
      // (Chromium shows no HEIC: unreadable before and after alike.)
      expect(after, `${name} as this browser shows it`).toEqual(before);
      if (after !== "unreadable") {
        expect(after, `${name}'s size and frames`).toMatchObject({ width: about.width, height: about.height, frames: about.frames });
        if (about.durationMs) expect(Math.round(after.durationMs), `${name}'s timing`).toBe(about.durationMs);
      }
    } else {
      const [before, after] = [original, stripped].map((bytes, index) => {
        const path = testInfo.outputPath(`${index === 0 ? "original" : "stripped"}-${name}`);
        writeFileSync(path, bytes);
        return path;
      }) as [string, string];
      const facts = probed(after);
      expect(Math.abs(facts.durationMs - about.durationMs!), `${name}'s length: ${facts.durationMs} ms`).toBeLessThanOrEqual(15);
      if (about.width) expect(facts, `${name}'s pictures`).toMatchObject({ width: about.width, height: about.height });
      // The same sound and pictures, sample for sample. (An MP3 with an ID3v1 tag at its end
      // is not compared: ffmpeg decodes that tag as a few more samples of sound.)
      if (name !== "tags.mp3") expect(decoded(after), `${name} decoded`).toBe(decoded(before));
      if (about.timed) {
        // Its tracks of timed metadata stay, each with as many bytes of samples, all zeros;
        // before, the place was among them.
        expect(streams(after), `${name}'s streams`).toEqual(streams(before));
        expect(streams(after).filter((kind) => kind.startsWith("data,")), `${name}'s timed tracks`).toHaveLength(about.timed);
        let placed = 0;
        for (let index = 0; index < about.timed; index++) {
          const [was, is] = [dataSamples(before, index), dataSamples(after, index)];
          expect(was.some((value) => value !== 0), `${name}'s timed track ${index}, before`).toBe(true);
          expect(is.length, `${name}'s timed track ${index}, as long`).toBe(was.length);
          expect(is.every((value) => value === 0), `${name}'s timed track ${index}, blanked`).toBe(true);
          if (was.includes("+12.3456+065.4321")) placed++;
        }
        expect(placed, `${name}: the place, in its timed metadata before`).toBeGreaterThan(0);
      }
    }
  }
});

// ---- Sent through the lab ------------------------------------------------------------------

async function signIn(page: Page, user: User) {
  await page.goto("/");
  await page.getByLabel("Server").waitFor({ timeout: 15_000 }).catch(() => page.reload());
  await page.getByLabel("Server").fill(LAB);
  await page.getByLabel("Username").fill(user.name);
  await page.getByLabel("Password").fill(user.password);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("navigation", { name: "Rooms" })).toBeVisible();
}

/** Signs `who` in and opens a room of their own to send samples to. */
async function inRoom(page: Page, who: string) {
  const run = runId();
  const user = await register(`${who}${run}`);
  const token = await apiToken(user);
  const roomName = `Samples ${run}`;
  const roomId = await createPlainRoom(token, roomName);
  await signIn(page, user);
  await page.getByRole("navigation", { name: "Rooms" }).locator("button.room-row").filter({ hasText: roomName }).click();
  await expect(page.getByRole("textbox", { name: "Message" })).toBeEnabled();

  /** Picks the sample `name` as the file `as`. */
  const pick = async (name: string, as: string) => {
    await page.locator('.composer input[type="file"]').setInputFiles({ name: as, mimeType: expected[name]!.mime, buffer: Buffer.from(sample(name)) });
    await expect(page.getByRole("list", { name: "Files to send" }).getByRole("button", { name: `Remove ${as}` })).toBeVisible();
  };
  const send = async (name: string, as: string) => {
    await pick(name, as);
    await page.getByRole("button", { name: "Send", exact: true }).click();
    await expect(page.getByRole("list", { name: "Files to send" })).toHaveCount(0, { timeout: 30_000 });
  };
  /** What the messages in the room are called, or say. */
  const sent = async () => (await rawEvents(token, roomId)).map((e) => e.content.body);
  /** The file sent as `as`, as the server has it, and its event's info. */
  const arrived = async (as: string) => {
    let content: { url?: string; info?: { w?: number; h?: number; mimetype?: string } } | undefined;
    await expect
      .poll(async () => {
        content = (await rawEvents(token, roomId)).map((e) => e.content).find((c) => c.body === as) as typeof content;
        return content?.url;
      }, { timeout: 60_000 })
      .toBeTruthy();
    return { bytes: new Uint8Array(await downloadMedia(token, content!.url!)), info: content!.info ?? {} };
  };
  const clean = (bytes: Uint8Array, name: string) => {
    for (const gone of expected[name]!.forbidden) expect(holds(bytes, gone), `${name} as sent, without ${JSON.stringify(gone)}`).toBe(false);
  };
  return { pick, send, sent, arrived, clean };
}

// What the app sends, picked as files: as the server keeps it, without the samples' metadata,
// with "Send pictures smaller" on (a photo made smaller) and off (pictures as they are, but
// for their metadata, and a turned photo upright). A sound and a video go as they are, but
// for their tags, place and dates, and a video's timed metadata (where it was, moment by
// moment, as an iPhone records it, and in fragments).
test("what is sent says nothing of where, when and by whom it was made", async ({ page }) => {
  test.setTimeout(180_000);
  const { send, arrived, clean } = await inRoom(page, "nia");

  // Smaller: made again as a JPEG, which has nothing of the camera's notes.
  await send("exif.jpg", "smaller.jpg");
  clean((await arrived("smaller.jpg")).bytes, "exif.jpg");

  await page.evaluate(() => localStorage.setItem("smaltino.send-smaller", "off"));
  for (const name of ["tags.wav", "tags.mp3", "located.mp4", "timed.mov", "timed.mp4"]) {
    await send(name, name);
    const { bytes } = await arrived(name);
    clean(bytes, name);
    // As it was, but for its metadata: what the sample stripped here is.
    expect(Buffer.from(bytes).equals(Buffer.from(withoutMetadata(sample(name)))), `${name} as sent, stripped and nothing else`).toBe(true);
  }
  // A picture as it was too, every pixel and frame of it.
  const whole = pictures.filter((name) => !expected[name]!.damaged && !expected[name]!.orientation);
  expect(whole.length).toBeGreaterThanOrEqual(8);
  for (const name of whole) {
    await send(name, name);
    const { bytes, info } = await arrived(name);
    clean(bytes, name);
    const about = expected[name]!;
    for (const kept of about.kept) expect(holds(bytes, kept), `${name} still with ${JSON.stringify(kept)}`).toBe(true);
    const facts = await pictureFacts(page, bytes, about.mime);
    expect(facts, `${name} as this browser shows it`).toEqual(await pictureFacts(page, sample(name), about.mime));
    expect(facts, `${name}'s size and frames`).toMatchObject({ width: about.width, height: about.height, frames: about.frames });
    expect(info, name).toMatchObject({ w: about.width, h: about.height, mimetype: about.mime });
  }
  // A turned photo goes upright, as it is shown, without even its orientation note.
  await send("turned.jpg", "turned.jpg");
  const turned = await arrived("turned.jpg");
  clean(turned.bytes, "turned.jpg");
  expect(orientationOf(turned.bytes)).toBe(1);
  expect(holds(turned.bytes, "Exif\0\0")).toBe(false);
  expect(turned.info).toMatchObject({ w: 48, h: 64, mimetype: "image/jpeg" });
});

// A picture whose file is damaged is never sent with what it says of where, when and by whom it
// was made: what can be seen of it goes in a new file, or it is not sent and the user is told why.
test("a damaged picture is sent without its metadata, or not at all", async ({ page }) => {
  test.setTimeout(120_000);
  const { pick, send, sent, arrived, clean } = await inRoom(page, "oda");
  const damaged = pictures.filter((name) => expected[name]!.damaged);
  expect(damaged.length).toBeGreaterThanOrEqual(6);
  for (const smaller of ["on", "off"]) {
    await page.evaluate((value) => localStorage.setItem("smaltino.send-smaller", value), smaller);
    for (const name of damaged.filter((one) => !expected[one]!.refused)) {
      const about = expected[name]!;
      const as = `${smaller}-${name}`;
      await send(name, as);
      const { bytes, info } = await arrived(as);
      clean(bytes, name);
      const mime = about.anew ?? about.mime;
      expect(info, as).toMatchObject({ w: about.width, h: about.height, mimetype: mime });
      expect(await pictureFacts(page, bytes, mime), as).toMatchObject({ width: about.width, height: about.height, frames: about.frames });
    }
  }
  for (const name of damaged.filter((one) => expected[one]!.refused)) {
    await pick(name, name);
    await page.getByRole("button", { name: "Send", exact: true }).click();
    // The file is given back to the box, and nothing of it is sent.
    await expect(page.getByText(`${name} can't be sent: the file is damaged, and private details in it, such as the place, can't be taken out.`)).toBeVisible();
    await expect(page.getByRole("list", { name: "Files to send" }).getByRole("button", { name: `Remove ${name}` })).toBeVisible();
    await page.getByRole("list", { name: "Files to send" }).getByRole("button", { name: `Remove ${name}` }).click();
    // What is sent after it goes, and it never does.
    await send("exif.jpg", `after-${name}`);
    await arrived(`after-${name}`);
    expect(await sent(), name).not.toContain(name);
  }
});
