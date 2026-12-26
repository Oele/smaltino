import { t } from "./i18n";
import { useEffect, useState } from "react";
import type { Client, EventBody } from "./core";
import { Dialog } from "./Dialog";
import { dateOf } from "./format";
import { LoadingInline } from "./Loading";
import { fileSize, mediaBlob, playTime } from "./media";
import { isSvg, svgSize } from "./svg";
import type { Coded, VideoFile } from "./video/tracks";
import type { From } from "./Viewer";

type MediaBody = Extract<EventBody, { type: "media" }>;

/** What its message says of a picture or a video, for its details. */
export type Detailed = {
  source: string;
  mime?: string | null;
  filename?: string;
  size?: number | null;
  width?: number | null;
  height?: number | null;
  /** How long it plays, in milliseconds. */
  duration?: number | null;
  /** A video: its file says how it is coded. */
  video?: boolean;
};

/** One line of the details: what it is, and its value. */
export type Detail = [what: string, value: string];

/** What its message says of the picture or the video of a message. */
export function detailedOf(body: MediaBody): Detailed {
  return {
    source: body.source,
    mime: body.mime,
    filename: body.filename,
    size: body.size,
    width: body.width,
    height: body.height,
    duration: body.duration,
    video: body.media === "video",
  };
}

/**
 * The details of a picture or a video, line by line, in the words and order of Android's (from
 * the "i" on its viewer's bar, ui/Attachments.kt) and iOS's (MediaDetails.swift): who sent it
 * and when, its file name, its kind, its size, its width and height (as its sender gave them,
 * else as `found` in the picture or the file) and how long it plays; of a video, how each of
 * its tracks is coded, once its file is read.
 */
export function detailsOf(media: Detailed, from: From | undefined, found?: Partial<VideoFile>): Detail[] {
  const wide = media.width ?? found?.width;
  const high = media.height ?? found?.height;
  const length = media.duration && media.duration > 0 ? media.duration : found?.length;
  const lines: (Detail | false | undefined)[] = [
    from && [t("Sent by"), from.name],
    from && [t("Sent"), dateOf(from.timestamp).toLocaleString(undefined, { dateStyle: "long", timeStyle: "short" })],
    media.filename ? [t("File name"), media.filename] : undefined,
    media.mime ? [t("Type"), media.mime] : undefined,
    media.size != null && [t("Size"), fileSize(media.size)],
    wide && high && wide > 0 && high > 0 ? [t("Resolution"), `${wide} × ${high}`] : undefined,
    length && length > 0 ? [t("Length"), playTime(length)] : undefined,
    ...(found?.tracks ?? []).map(coding),
  ];
  return lines.filter((line): line is Detail => Boolean(line));
}

/**
 * How a track is coded, as Android says it: "H.264 (video/avc), 10 frames a second";
 * "AAC (audio/mp4a-latm), mono, 48.0 kHz".
 */
function coding(track: Coded): Detail {
  if (track.kind === "video") {
    const frames = track.frameRate ? t("{n} frames a second", { n: track.frameRate }) : undefined;
    return [t("Video coding"), [track.coding, frames].filter(Boolean).join(", ")];
  }
  const { channels, sampleRate } = track;
  const heard = channels === 1 ? t("mono") : channels === 2 ? t("stereo") : channels ? t("{n} channels", { n: channels }) : undefined;
  const rate = sampleRate ? `${(sampleRate / 1000).toFixed(1)} kHz` : undefined;
  return [t("Sound coding"), [track.coding, heard, rate].filter(Boolean).join(", ")];
}

/**
 * What the details need from the file itself: a picture's width and height where its sender
 * did not give them; a video's, its length where not given, and how it is coded. The file is
 * fetched through the core as the conversation fetches it to show it (and kept with what it
 * has shown), and read here (video/tracks.ts, loaded when first needed). `reading` while that
 * goes on.
 */
export function useFound(client: Client, media: Detailed): { found?: Partial<VideoFile>; reading: boolean } {
  const wanted = Boolean(media.video) || media.width == null || media.height == null;
  const [found, setFound] = useState<Partial<VideoFile> | "reading" | undefined>(wanted ? "reading" : undefined);
  useEffect(() => {
    if (!wanted) return;
    let current = true;
    setFound("reading");
    (async () => {
      const blob = await mediaBlob(client, media.source, media.mime);
      if (media.video) {
        const { readVideo } = await import("./video/tracks");
        return readVideo(blob);
      }
      // (A drawing says its size itself, as it is sent: svg.ts.)
      if (isSvg(media.mime)) return svgSize(new Uint8Array(await blob.arrayBuffer()));
      const picture = await createImageBitmap(blob);
      const size = { width: picture.width, height: picture.height };
      picture.close();
      return size;
    })().then(
      (read) => current && setFound(read ?? {}),
      // (What cannot be fetched or read says nothing more.)
      () => current && setFound({}),
    );
    return () => {
      current = false;
    };
  }, [client, media.source, media.mime, media.video, wanted]);
  return found === "reading" ? { reading: true } : { found, reading: false };
}

/** The details, one under the other: what each is, over it (as Android's sheet has them). */
export function DetailsList({ lines }: { lines: Detail[] }) {
  return (
    <dl className="media-details">
      {lines.map(([what, value], at) => (
        // (Two sound tracks are two lines of the same name.)
        <div key={`${at} ${what}`}>
          <dt>{what}</dt>
          <dd>{value}</dd>
        </div>
      ))}
    </dl>
  );
}

/**
 * A picture's or a video's details over the conversation, from "Details" among what can be
 * done with its message (a right click, a long press, "More"), as iOS has them: the web plays
 * a video in its message, where there is no bar to put them on. A picture's are on the bar of
 * its viewer as well (Viewer.tsx).
 */
export function MediaDetailsDialog({ client, media, from, onClose }: { client: Client; media: Detailed; from: From; onClose: () => void }) {
  const { found, reading } = useFound(client, media);
  return (
    <Dialog title={t("Details")} onClose={onClose}>
      <DetailsList lines={detailsOf(media, from, found)} />
      {reading && <LoadingInline words={t("Loading…")} className="media-details-reading" />}
    </Dialog>
  );
}
