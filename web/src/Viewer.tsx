import { t } from "./i18n";
import { type CSSProperties, type ReactNode, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { Client, EventBody } from "./core";
import { download, mediaBlob, opensInTab, useMedia, usePictureMedia } from "./media";
import { machineTime, readAt } from "./format";
import { KnownRooms } from "./known-rooms";
import { LEAVING_ACCOUNT, useSuspended } from "./account";
import { destinations } from "./SendTo";
import { isSvg } from "./svg";
import { duration, lessMotion } from "./motion";
import { LoadingView } from "./Loading";
import { PictureRetry } from "./PictureRetry";
import { type Detailed, DetailsList, detailedOf, detailsOf, useFound } from "./MediaDetails";

type MediaBody = Extract<EventBody, { type: "media" }>;

/** An avatar or a message attachment. Only messages have a filename. */
type Picture = Detailed & { thumbnail?: string | null; label: string; caption?: string };

/**
 * `id` is the list's own; `eventId`, of a message that is at the server, is the same in every
 * list. `caption` is what was said under it; `together`: sent as one message with other files,
 * which cannot be forwarded one by one.
 */
export type GalleryItem = { id: string; eventId?: string; body: MediaBody; label: string; caption?: string; together?: boolean; from: From };

/** Oldest to newest in the loaded conversation or files list. Keep the selection by
 * message ID, even when history moves or two messages contain the same attachment.
 * Only the selected file is opened. One dialog stays open while the reader moves, so
 * that the keyboard focus stays in it; each file starts with its own zoom and turn. */
export function Gallery({
  client, roomId, items, current, onChange, backTo, onMessage,
}: {
  client: Client;
  roomId: string;
  items: GalleryItem[];
  current: string;
  onChange: (id?: string) => void;
  backTo: string;
  /** Called to go to the message a file came with, or, with `forward`, to choose where it goes. */
  onMessage: (eventId: string, forward?: GalleryItem) => void;
}) {
  const rooms = useContext(KnownRooms);
  const suspended = useSuspended();
  const at = items.findIndex((entry) => entry.id === current);
  const selected = items[at];
  useEffect(() => {
    if (!selected) onChange();
  }, [selected, onChange]);
  // (Another account comes on screen: nothing of this one's stays over it.)
  useEffect(() => {
    const cancel = () => onChange();
    window.addEventListener(LEAVING_ACCOUNT, cancel);
    return () => window.removeEventListener(LEAVING_ACCOUNT, cancel);
  }, [onChange]);
  if (!selected) return null;
  const { body, label, caption, together, from, eventId } = selected;
  const act = eventId && rooms.some((r) => r.id === roomId && r.membership === "joined")
    ? (forward: boolean) => {
        onChange();
        onMessage(eventId, forward ? selected : undefined);
      }
    : undefined;
  return (
    <Viewer
      client={client}
      shows={JSON.stringify([current, body.source])}
      picture={{ ...detailedOf(body), thumbnail: body.thumbnail, label, caption }}
      from={from}
      backTo={backTo}
      opens={act !== undefined}
      onShow={act && (() => act(false))}
      onForward={act && !together && !suspended && destinations(rooms, roomId).length > 0 ? () => act(true) : undefined}
      previous={at > 0 ? () => onChange(items[at - 1]!.id) : undefined}
      next={at + 1 < items.length ? () => onChange(items[at + 1]!.id) : undefined}
      onClose={() => onChange()}
    />
  );
}

/** Read the video tracks only if the viewer's details are open. */
function VideoDetails({ client, picture, from }: { client: Client; picture: Picture; from?: From }) {
  const { found } = useFound(client, picture);
  return <DetailsList lines={detailsOf(picture, from, found)} />;
}

/** Someone's or a room's own picture, whole: `url` is its `mxc://` address. */
export function ownPicture(url: string, label: string): Picture {
  return { source: JSON.stringify({ url }), label };
}

/** Who sent what is being looked at, and when. */
export type From = { id: string; name: string; avatar: string | null; timestamp: number };

/** How much one step of the wheel or one click on a zoom button changes the size. */
const STEP = 1.25;
/** How many steps in from the size that fits the window: about seven times that size. */
const STEPS = 9;
const LARGEST = STEP ** STEPS;
/** Two fingers that leave the picture below this size meant the size that fits. */
const NEARLY_FITS = 1.12;
/** How far, in pixels, a picture must be carried before letting go of it closes it. */
const SWIPED_AWAY = 96;
/** A swipe this fast, in pixels per millisecond, closes it however short it was. */
const FLUNG_AWAY = 0.9;
/** Leave the native seek bar and volume controls to the browser. */
const VIDEO_CONTROLS = 56;
/** How long, in milliseconds, the picture takes to fly off or glide back. */
const LEAVES_IN = 180;

/**
 * A picture or video by itself: the whole window, dark, with a bar along the top as Element X has
 * it: on the left, back, named after where it leads (`backTo`, the conversation), and who sent it
 * and when; on the right, what can be done with it: zoom and turn it,
 * share it where the browser can, look at its details, download it. What was said under it
 * stands at its foot. Escape, back, or a
 * click beside the picture closes it. The wheel, the buttons and two fingers zoom, towards
 * where the pointer or the fingers are; a zoomed picture is moved by dragging. At the size
 * that fits, swipe sideways through the room’s media and vertically to close. A
 * single picture can still be dismissed in any direction.
 */
export function Viewer({
  client,
  picture,
  shows,
  from,
  backTo,
  opens = false,
  onShow,
  onForward,
  previous,
  next,
  onClose,
}: {
  client: Client;
  picture: Picture;
  /** What is shown, where the viewer moves between files: a new one starts as it came. */
  shows?: string;
  from?: From;
  backTo?: string;
  /** Whether it may be opened in a tab of its own. */
  opens?: boolean;
  /** Shows the message it came with in the conversation. */
  onShow?: () => void;
  onForward?: () => void;
  previous?: () => void;
  next?: () => void;
  onClose: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const image = useRef<HTMLImageElement>(null);
  const browsing = Boolean(previous || next);
  // A click after a drag on the backdrop should not dismiss the viewer.
  const dragged = useRef(false);
  // Give the dialog focus before the next key, even when a local preview
  // is replaced by the uploaded file and the viewer is mounted again.
  useLayoutEffect(() => {
    if (dialog.current && !dialog.current.open) dialog.current.showModal();
  }, []);

  // The small version is at hand from the conversation, and stands in until the picture is.
  const { picture: small } = usePictureMedia(client, picture.thumbnail ?? undefined);
  // (An SVG drawing as large as a picture is sent: media.ts.)
  const { picture: full, retry } = usePictureMedia(client, picture.video ? undefined : picture.source, picture.mime, true);
  const video = useMedia(client, picture.video ? picture.source : undefined, picture.mime);
  const [unplayable, setUnplayable] = useState(false);
  const [playable, setPlayable] = useState(false);
  const fullUrl = video && video !== "failed" ? video : full.state === "ready" ? full.url : undefined;
  const shown = fullUrl ?? (small.state === "ready" ? small.url : undefined);
  const delayed = full.state === "slow" || full.state === "failed";

  const [scale, setScale] = useState(1); // 1: the size that fits the window
  const [turns, setTurns] = useState(0); // quarter turns, clockwise
  const [moved, setMoved] = useState({ x: 0, y: 0 });
  // At the size that fits, dragging either changes the item or closes the viewer.
  const [swiped, setSwiped] = useState({ x: 0, y: 0 });
  // Only while it glides back or away does it move by itself; zooming and turning are at once.
  const [gliding, setGliding] = useState(false);
  const [leaving, setLeaving] = useState(false);
  // Closed by the cross, Escape or a click beside it, the picture goes as it came: in a
  // moment, not at once. Not where the user has asked for no such movement.
  const [closing, setClosing] = useState(false);
  function close() {
    if (closing || leaving) return;
    if (lessMotion()) return onClose();
    setClosing(true);
    // (As long as styles.css has it fade away: the motion token "short".)
    window.setTimeout(onClose, duration("short"));
  }
  const fingers = useRef(new Map<number, { x: number; y: number }>());
  const videoHover = useRef<{ x: number; y: number }>(undefined);
  const dragging = useRef<{ x: number; y: number; time: number; offset: { x: number; y: number } }>(undefined);
  const pinching = useRef<{ apart: number; scale: number; middle: { x: number; y: number }; moved: { x: number; y: number }; rest: { x: number; y: number } }>(undefined);
  // The further it is carried, the more of the conversation shows through.
  const fade = 1 - Math.min(1, Math.hypot(swiped.x, swiped.y) / (Math.max(window.innerWidth, window.innerHeight) * 0.6));
  const zoomed = scale > 1.001;

  /** Where the middle of the picture is when it has not been moved. */
  const rest = () => {
    const box = image.current?.getBoundingClientRect();
    return box ? { x: box.left + box.width / 2 - moved.x - swiped.x, y: box.top + box.height / 2 - moved.y - swiped.y } : { x: 0, y: 0 };
  };
  /** Shows the picture `to` times the size that fits, keeping what is at `point` where it is. */
  const zoomTo = (to: number, point?: { x: number; y: number }) => {
    const next = Math.min(LARGEST, Math.max(1, to));
    if (next <= 1.001) {
      // Back at the size that fits, it is in the middle again.
      setScale(1);
      setMoved({ x: 0, y: 0 });
      return;
    }
    const middle = rest();
    const at = point ? { x: point.x - middle.x, y: point.y - middle.y } : { x: 0, y: 0 };
    setMoved({ x: at.x - ((at.x - moved.x) * next) / scale, y: at.y - ((at.y - moved.y) * next) / scale });
    setScale(next);
  };
  const two = () => {
    const [a, b] = [...fingers.current.values()] as [{ x: number; y: number }, { x: number; y: number }];
    return { apart: Math.max(1, Math.hypot(a.x - b.x, a.y - b.y)), middle: { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 } };
  };

  const label = picture.label;
  const filename = picture.filename;
  // In a tab of its own only the file itself, never the small version, once it is shown here and
  // found to be what it says it is (`opensInTab`): looked at before the click, in which the
  // browser opens the tab.
  const [checked, setChecked] = useState<string>();
  const whole = opens && (!picture.video || (playable && !unplayable)) ? fullUrl : undefined;
  useEffect(() => {
    if (!whole) return;
    let current = true;
    opensInTab(client, picture.source, whole, picture.mime).then(
      (safe) => { if (current && safe) setChecked(whole); },
      () => undefined,
    );
    return () => { current = false; };
  }, [client, picture.source, picture.mime, whole]);
  const [problem, setProblem] = useState(false);
  const [unshared, setUnshared] = useState(false);
  // Its details, coming up from below as Android's do: who sent it and when, its name,
  // kind, size and its width and height (as sent, else as it came). The same lines as
  // "Details" among what can be done with its message (MediaDetails.tsx).
  const [detailing, setDetailing] = useState(false);
  const [natural, setNatural] = useState<{ width: number; height: number }>();
  // Moved on to another file: it comes as at the start, at the size that fits, not turned.
  const [showing, setShowing] = useState(shows);
  const [stepped, setStepped] = useState(false);
  if (showing !== shows) {
    setShowing(shows);
    setStepped(true);
    setScale(1);
    setTurns(0);
    setMoved({ x: 0, y: 0 });
    setSwiped({ x: 0, y: 0 });
    setGliding(false);
    setUnplayable(false);
    setPlayable(false);
    setProblem(false);
    setUnshared(false);
    setDetailing(false);
    setNatural(undefined);
  }
  // A button that went away with the last file (a picture's zoom, for a video) leaves the
  // keyboard in the viewer, not on the page under it.
  useLayoutEffect(() => {
    const here = dialog.current;
    if (here?.open && !here.contains(document.activeElement)) here.focus();
  }, [shows]);
  const details = detailsOf(picture, from, natural);
  // Shared through the system's own sheet, where the browser offers one for files; where it
  // has none (Firefox, Chromium on Linux), there is no Share, and Download saves it.
  const shareable = useMemo(
    () =>
      Boolean(filename) &&
      typeof navigator.share === "function" &&
      typeof navigator.canShare === "function" &&
      navigator.canShare({ files: [new File([""], filename ?? "picture", { type: picture.mime ?? "image/png" })] }),
    [filename, picture.mime],
  );
  // The file to share, made as the picture is fetched to be shown, so that the sheet is asked
  // for in the click itself: Safari opens it only while the click is being answered, and
  // refused it once the core's worker had been asked for the bytes first. (Not fetched from
  // its blob: URL, which the site's policy does not allow; the bytes are the ones shown,
  // fetched once.) Share waits for it, and is not offered for a file the browser will not
  // share after all.
  const [file, setFile] = useState<File>();
  useEffect(() => {
    setFile(undefined);
    if (!fullUrl || !shareable || !filename) return;
    let current = true;
    mediaBlob(client, picture.source, picture.mime).then(
      (blob) => current && setFile(new File([blob], filename, { type: picture.mime ?? blob.type })),
      // (What could not be fetched cannot be shown either, which is said in its place.)
      () => undefined,
    );
    return () => {
      current = false;
    };
  }, [client, picture.source, picture.mime, filename, shareable, fullUrl]);
  const shareTaken = !file || navigator.canShare({ files: [file] });
  const share = () => {
    if (!file) return;
    setUnshared(false);
    // (Nothing waited for before it: the click must still be being answered.)
    let sharing: Promise<void>;
    try {
      sharing = navigator.share({ files: [file] });
    } catch (e) {
      sharing = Promise.reject(e);
    }
    sharing.catch((e) => {
      // Put away without choosing is no problem.
      if (!(e instanceof DOMException && e.name === "AbortError")) setUnshared(true);
    });
  };
  const movement: CSSProperties = {
    transform: `translate(${moved.x + swiped.x}px, ${moved.y + swiped.y}px) rotate(${turns * 90}deg) scale(${scale})`,
    transition: gliding ? `transform ${LEAVES_IN}ms ease-out` : "none",
  };
  return (
    <dialog
      ref={dialog}
      className={closing ? "viewer closing" : "viewer"}
      aria-label={label}
      tabIndex={-1}
      style={{ "--fade": fade, transition: gliding ? `background-color ${LEAVES_IN}ms` : "none" } as CSSProperties}
      onClose={onClose}
      onKeyDown={(event) => {
        // The upload can replace this dialog between keydown and the browser's
        // cancel event. Remember to close on keydown while it still owns focus.
        if (event.key === "Escape" && !event.defaultPrevented && !event.nativeEvent.isComposing &&
            !event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey &&
            !picture.video && !document.fullscreenElement &&
            event.target instanceof Element && event.target.closest("dialog") === event.currentTarget) {
          event.preventDefault();
          event.stopPropagation();
          close();
          return;
        }
        if (!browsing || closing || leaving || event.target instanceof HTMLVideoElement ||
            event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
        if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
        event.preventDefault();
        event.stopPropagation();
        if (event.key === "ArrowLeft") previous?.();
        else next?.();
      }}
      onCancel={(event) => {
        // Escape: closed in its own time, like the cross.
        event.preventDefault();
        close();
      }}
      onClick={(event) => {
        if (dragged.current && event.detail) return;
        if (!(event.target as HTMLElement).closest("img, video, button, header, .viewer-details, .viewer-caption")) close();
      }}
      // (Not over the words under it, which are scrolled by it.)
      onWheel={(event) => !picture.video && !(event.target as HTMLElement).closest(".viewer-caption") && zoomTo(event.deltaY < 0 ? scale * STEP : scale / STEP, { x: event.clientX, y: event.clientY })}
    >
      <header>
        <button
          type="button"
          className="viewer-back"
          aria-label={backTo ? t("Back to {room}", { room: backTo }) : t("Back")}
          title={backTo ? t("Back to {room}", { room: backTo }) : t("Back")}
          onClick={close}
        >
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="m15 18-6-6 6-6" />
          </svg>
          {backTo && !from && <span aria-hidden="true">{backTo}</span>}
        </button>
        {from && (
          <span className="viewer-from">
            <strong>{from.name}</strong>
            <time dateTime={machineTime(from.timestamp)}>{readAt(from.timestamp)}</time>
          </span>
        )}
        <span className="viewer-tools" role="toolbar" aria-label={picture.video ? t("Video") : t("Picture")}>
          {!picture.video && (
            <>
              <Tool label={t("Zoom out")} disabled={!zoomed} onClick={() => zoomTo(scale / STEP)}>
                <circle cx="7" cy="7" r="4.5" />
                <path d="M10.4 10.4 14 14M5 7h4" />
              </Tool>
              <Tool label={t("Zoom in")} disabled={scale >= LARGEST - 0.001} onClick={() => zoomTo(scale * STEP)}>
                <circle cx="7" cy="7" r="4.5" />
                <path d="M10.4 10.4 14 14M5 7h4M7 5v4" />
              </Tool>
              <Tool label={t("Turn left")} onClick={() => setTurns((was) => was - 1)}>
                <path d="M3.6 8.4a4.5 4.5 0 1 0 1.3-3.6L3 6.6M3 3.2v3.4h3.4" />
              </Tool>
              <Tool label={t("Turn right")} onClick={() => setTurns((was) => was + 1)}>
                <path d="M12.4 8.4a4.5 4.5 0 1 1-1.3-3.6L13 6.6M13 3.2v3.4H9.6" />
              </Tool>
            </>
          )}
          {onShow && (
            <Tool label={t("Show in conversation")} onClick={() => !closing && !leaving && onShow()}>
              <path d="M2 3h12v8H7l-4 3v-3H2zM5 6h6M5 8h4" />
            </Tool>
          )}
          {onForward && (
            <Tool label={t("Forward")} onClick={() => !closing && !leaving && onForward()}>
              <path d="m10 3 4 4-4 4M14 7H6a4 4 0 0 0-4 4v2" />
            </Tool>
          )}
          {whole && checked === whole && (
            <Tool label={t("Open in new tab")} onClick={() => window.open(whole, "_blank", "noopener,noreferrer")}>
              <path d="M12 9v4H3V4h4M10 2h4v4M7 9l7-7" />
            </Tool>
          )}
          {shareable && shareTaken && (
            <Tool label={t("Share")} disabled={!file} onClick={share}>
              <circle cx="12" cy="3.5" r="2" />
              <circle cx="4" cy="8" r="2" />
              <circle cx="12" cy="12.5" r="2" />
              <path d="M5.8 9 10.2 11.5M10.2 4.5 5.8 7" />
            </Tool>
          )}
          {details.length > 0 && (
            <Tool label={t("Details")} pressed={detailing} onClick={() => setDetailing((was) => !was)}>
              <circle cx="8" cy="8" r="6" />
              <path d="M8 11V7.5M8 5h.01" />
            </Tool>
          )}
          {filename && (
            <Tool label={t("Download")} onClick={() => download(client, picture.source, filename, picture.mime).catch(() => setProblem(true))}>
              <path d="M8 2.5v8M4.8 7.4 8 10.6l3.2-3.2M3 13.5h10" />
            </Tool>
          )}
        </span>
      </header>
      {detailing && (
        <section className="viewer-details" aria-label={t("Details")}>
          <h2>{t("Details")}</h2>
          {picture.video ? <VideoDetails client={client} picture={picture} from={from} /> : <DetailsList lines={details} />}
        </section>
      )}
      {unshared && (
        <p className="viewer-problem" role="alert">
          {t("The file could not be shared.")}
        </p>
      )}
      <div
        className="viewer-stage"
        onPointerLeave={() => { videoHover.current = undefined; }}
        onPointerDown={(event) => {
          videoHover.current = undefined;
          dragged.current = false;
          const target = event.target as Element;
          if (closing || leaving || target.closest("button") || event.button !== 0) return;
          if (target instanceof HTMLVideoElement && event.clientY > target.getBoundingClientRect().bottom - VIDEO_CONTROLS) return;
          target.setPointerCapture(event.pointerId);
          fingers.current.set(event.pointerId, { x: event.clientX, y: event.clientY });
          setGliding(false);
          if (fingers.current.size === 2) {
            // A second finger: from here the two of them zoom and move it.
            dragged.current = true;
            const middle = { x: rest().x, y: rest().y };
            dragging.current = undefined;
            setSwiped({ x: 0, y: 0 });
            if (!picture.video) pinching.current = { ...two(), scale, moved, rest: middle };
          } else if (fingers.current.size === 1) {
            dragging.current = { x: event.clientX, y: event.clientY, time: event.timeStamp, offset: zoomed ? moved : swiped };
          }
        }}
        onPointerMove={(event) => {
          if (!fingers.current.has(event.pointerId)) {
            // Firefox delivers mouse movement over a video with controls but keeps
            // the press and release. Only take over a drag that began on the picture.
            // Capture on the stage so the release reaches us too.
            if (closing || leaving || fingers.current.size || event.pointerType !== "mouse") return;
            const target = event.target;
            if (!event.buttons) {
              videoHover.current = target instanceof HTMLVideoElement ? { x: event.clientX, y: event.clientY } : undefined;
              return;
            }
            const start = videoHover.current;
            if (!start || event.buttons !== 1 || !(target instanceof HTMLVideoElement)) return;
            if (start.y > target.getBoundingClientRect().bottom - VIDEO_CONTROLS) return;
            if (Math.hypot(event.clientX - start.x, event.clientY - start.y) <= 8) return;
            videoHover.current = undefined;
            event.currentTarget.setPointerCapture(event.pointerId);
            dragged.current = true;
            setGliding(false);
            dragging.current = { ...start, time: event.timeStamp, offset: swiped };
          }
          fingers.current.set(event.pointerId, { x: event.clientX, y: event.clientY });
          const pinch = pinching.current;
          if (pinch && fingers.current.size === 2) {
            const now = two();
            const next = Math.min(LARGEST, Math.max(1, (pinch.scale * now.apart) / pinch.apart));
            const by = next / pinch.scale;
            // What was between the fingers stays between them.
            const at = { x: pinch.middle.x - pinch.rest.x, y: pinch.middle.y - pinch.rest.y };
            setScale(next);
            setMoved({
              x: at.x - (at.x - pinch.moved.x) * by + now.middle.x - pinch.middle.x,
              y: at.y - (at.y - pinch.moved.y) * by + now.middle.y - pinch.middle.y,
            });
            return;
          }
          const from = dragging.current;
          if (!from) return;
          const at = { x: event.clientX - from.x + from.offset.x, y: event.clientY - from.y + from.offset.y };
          if (zoomed) setMoved(at);
          else setSwiped(at);
        }}
        onPointerUp={(event) => {
          if (!fingers.current.delete(event.pointerId)) return;
          if (pinching.current) {
            // The fingers are done with it only when both are off.
            if (fingers.current.size === 0) {
              pinching.current = undefined;
              // Nearly the size that fits is taken for it: left a hair larger, the
              // picture would look as before but only move about, not swipe away.
              if (scale < NEARLY_FITS) zoomTo(1);
            }
            return;
          }
          const from = dragging.current;
          dragging.current = undefined;
          if (!from) return;
          const x = event.clientX - from.x;
          const y = event.clientY - from.y;
          const far = Math.hypot(x, y);
          dragged.current ||= far > 8;
          if (zoomed) return;
          setGliding(true);
          const fast = far / Math.max(1, event.timeStamp - from.time) > FLUNG_AWAY;
          if (far > SWIPED_AWAY || (far > 24 && fast)) {
            if (browsing && Math.abs(x) > Math.abs(y)) {
              const go = x < 0 ? next : previous;
              if (go) return go();
            } else {
              const off = (window.innerWidth + window.innerHeight) / far;
              setLeaving(true);
              setSwiped({ x: x * off, y: y * off });
              window.setTimeout(onClose, LEAVES_IN);
              return;
            }
          }
          // A short pull or one beyond the first or last item springs back.
          setSwiped({ x: 0, y: 0 });
          window.setTimeout(() => setGliding(false), LEAVES_IN);
        }}
        onPointerCancel={(event) => {
          if (!fingers.current.delete(event.pointerId)) return;
          if (fingers.current.size === 0) pinching.current = undefined;
          dragging.current = undefined;
          if (!zoomed) setSwiped({ x: 0, y: 0 });
        }}
      >
        {problem ? (
          <p role="alert">{picture.video ? t("The file could not be saved there.") : t("This picture could not be saved.")}</p>
        ) : picture.video ? (
          video === "failed" || unplayable ? (
            <p role="alert">{video === "failed" ? t("This video could not be loaded.") : t("This video could not be played here.")}</p>
          ) : video ? (
            <video
              key={picture.source}
              style={movement}
              src={video}
              poster={small.state === "ready" ? small.url : undefined}
              aria-label={label}
              controls
              playsInline
              onLoadedMetadata={(event) => setPlayable(event.currentTarget.videoWidth > 0)}
              onError={() => setUnplayable(true)}
            />
          ) : (
            <LoadingView light words={t("Loading…")} />
          )
        ) : shown ? (
          <img
            key={picture.source}
            ref={image}
            className={[Math.abs(turns) % 2 === 1 ? "sideways" : "", zoomed ? "zoomed" : ""].join(" ")}
            src={shown}
            alt={label}
            draggable={false}
            // (Not a drawing's: what is shown of it is drawn larger or smaller than it is, svg.ts.)
            onLoad={isSvg(picture.mime) ? undefined : (event) => setNatural({ width: event.currentTarget.naturalWidth, height: event.currentTarget.naturalHeight })}
            style={movement}
          />
        ) : delayed ? null : (
          <LoadingView light words={t("Loading picture…")} />
        )}
        {delayed && <PictureRetry slow={full.state === "slow"} onRetry={retry} />}
      </div>
      {picture.caption && <p className="viewer-caption">{picture.caption}</p>}
      {browsing && (
        // (At either end the way on is said to be unavailable but keeps the focus: a disabled
        // button would drop it on the page under the viewer.)
        <div className="viewer-tools viewer-navigation">
          <Tool label={t("Previous picture or video")} unavailable={!previous} onClick={() => !closing && !leaving && previous?.()}>
            <path d="M10 3 5 8l5 5" />
          </Tool>
          <Tool label={t("Next picture or video")} unavailable={!next} onClick={() => !closing && !leaving && next?.()}>
            <path d="m6 3 5 5-5 5" />
          </Tool>
        </div>
      )}
      {/* Moved on with a button or a key, the reader hears what is shown now. */}
      <p className="sr-only" role="status">
        {stepped ? label : ""}
      </p>
    </dialog>
  );
}

/** One of the viewer’s buttons: a small drawing, named for those who cannot see it. */
function Tool({
  label,
  disabled,
  unavailable,
  pressed,
  onClick,
  children,
}: {
  label: string;
  disabled?: boolean;
  /** Shown and said as disabled, but still focusable. */
  unavailable?: boolean;
  pressed?: boolean;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      disabled={disabled}
      aria-disabled={unavailable || undefined}
      aria-pressed={pressed}
      onClick={unavailable ? undefined : onClick}
    >
      <svg viewBox="0 0 16 16" aria-hidden="true">
        {children}
      </svg>
    </button>
  );
}
