import { t } from "./i18n";
import { type CSSProperties, type PointerEvent, type ReactNode, useEffect, useRef, useState } from "react";
import type { Client, EventBody } from "./core";
import { download, mediaBlob, usePictureMedia } from "./media";
import { duration, lessMotion } from "./motion";
import { LoadingView } from "./Loading";
import { PictureRetry } from "./PictureRetry";
import { DetailsList, detailsOf } from "./MediaDetails";

type MediaBody = Extract<EventBody, { type: "media" }>;

/** A picture to look at by itself. Without a `filename` it cannot be saved from here. */
export type Picture = {
  source: string;
  mime?: string | null;
  thumbnail?: string | null;
  label: string;
  filename?: string;
  size?: number | null;
  width?: number | null;
  height?: number | null;
};

/** The picture of a message. */
export function pictureOf(body: MediaBody): Picture {
  return {
    source: body.source,
    mime: body.mime,
    thumbnail: body.thumbnail,
    label: body.text || body.filename,
    filename: body.filename,
    size: body.size,
    width: body.width,
    height: body.height,
  };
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
/** How long, in milliseconds, the picture takes to fly off or glide back. */
const LEAVES_IN = 180;

/**
 * A picture by itself: the whole window, dark, with a bar along the top as Element X has
 * it: on the left, back, named after where it leads
 * (`backTo`, the conversation); on the right, what can be done with it: zoom and turn it,
 * share it where the browser can, look at its details, download it. Escape, back, or a
 * click beside the picture closes it. The wheel, the buttons and two fingers zoom, towards
 * where the pointer or the fingers are; a zoomed picture is moved by dragging. At the size
 * that fits, dragging or swiping it away in any direction closes it as well.
 */
export function Viewer({
  client,
  picture,
  from,
  backTo,
  onClose,
}: {
  client: Client;
  picture: Picture;
  from?: From;
  backTo?: string;
  onClose: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const image = useRef<HTMLImageElement>(null);
  // The browser's own modal dialog: it keeps the keyboard inside and closes on Escape.
  useEffect(() => {
    if (dialog.current && !dialog.current.open) dialog.current.showModal();
  }, []);

  // The small version is at hand from the conversation, and stands in until the picture is.
  const { picture: small } = usePictureMedia(client, picture.thumbnail ?? undefined);
  const { picture: full, retry } = usePictureMedia(client, picture.source, picture.mime);
  const fullUrl = full.state === "ready" ? full.url : undefined;
  const shown = fullUrl ?? (small.state === "ready" ? small.url : undefined);
  const delayed = full.state === "slow" || full.state === "failed";

  const [scale, setScale] = useState(1); // 1: the size that fits the window
  const [turns, setTurns] = useState(0); // quarter turns, clockwise
  const [moved, setMoved] = useState({ x: 0, y: 0 });
  // At the size that fits, the picture can be carried off in any direction to close it.
  const [swiped, setSwiped] = useState({ x: 0, y: 0 });
  // Only while it glides back or away does it move by itself; zooming and turning are at once.
  const [gliding, setGliding] = useState(false);
  const [leaving, setLeaving] = useState(false);
  // Closed by the cross, Escape or a click beside it, the picture goes as it came: in a
  // moment, not at once. Not where the user has asked for no such movement.
  const [closing, setClosing] = useState(false);
  function close() {
    if (closing) return;
    if (lessMotion()) return onClose();
    setClosing(true);
    // (As long as styles.css has it fade away: the motion token "short".)
    window.setTimeout(onClose, duration("short"));
  }
  const fingers = useRef(new Map<number, { x: number; y: number }>());
  const dragging = useRef<{ x: number; y: number; time: number }>(undefined);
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
  const [problem, setProblem] = useState(false);
  const [unshared, setUnshared] = useState(false);
  // Its details, coming up from below as Android's do: who sent it and when, its name,
  // kind, size and its width and height (as sent, else as it came). The same lines as
  // "Details" among what can be done with its message (MediaDetails.tsx).
  const [detailing, setDetailing] = useState(false);
  const [natural, setNatural] = useState<{ width: number; height: number }>();
  const details = detailsOf(picture, from, natural);
  // Shared through the system's own sheet, where the browser offers one for files; where it
  // has none (Firefox, Chromium on Linux), there is no Share, and Download saves it.
  const [shareable] = useState(
    () =>
      Boolean(filename) &&
      typeof navigator.share === "function" &&
      typeof navigator.canShare === "function" &&
      navigator.canShare({ files: [new File([""], filename ?? "picture", { type: picture.mime ?? "image/png" })] }),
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
  return (
    <dialog
      ref={dialog}
      className={closing ? "viewer closing" : "viewer"}
      aria-label={label}
      style={{ "--fade": fade, transition: gliding ? `background-color ${LEAVES_IN}ms` : "none" } as CSSProperties}
      onClose={onClose}
      onCancel={(event) => {
        // Escape: closed in its own time, like the cross.
        event.preventDefault();
        close();
      }}
      onClick={(event) => {
        if (!(event.target as HTMLElement).closest("img, button, header, .viewer-details")) close();
      }}
      onWheel={(event) => zoomTo(event.deltaY < 0 ? scale * STEP : scale / STEP, { x: event.clientX, y: event.clientY })}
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
          {backTo && <span aria-hidden="true">{backTo}</span>}
        </button>
        <span className="viewer-tools" role="toolbar" aria-label={t("Picture")}>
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
          <DetailsList lines={details} />
        </section>
      )}
      {unshared && (
        <p className="viewer-problem" role="alert">
          {t("The file could not be shared.")}
        </p>
      )}
      <div className="viewer-stage">
        {problem ? (
          <p role="alert">{t("This picture could not be saved.")}</p>
        ) : shown ? (
          <img
            ref={image}
            className={[Math.abs(turns) % 2 === 1 ? "sideways" : "", zoomed ? "zoomed" : ""].join(" ")}
            src={shown}
            alt={label}
            draggable={false}
            onLoad={(event) => setNatural({ width: event.currentTarget.naturalWidth, height: event.currentTarget.naturalHeight })}
            style={{
              transform: `translate(${moved.x + swiped.x}px, ${moved.y + swiped.y}px) rotate(${turns * 90}deg) scale(${scale})`,
              // Carried by hand it follows at once; let go, it glides back or away.
              transition: gliding ? `transform ${LEAVES_IN}ms ease-out` : "none",
            }}
            onPointerDown={(event: PointerEvent<HTMLImageElement>) => {
              if (leaving) return;
              event.currentTarget.setPointerCapture(event.pointerId);
              fingers.current.set(event.pointerId, { x: event.clientX, y: event.clientY });
              setGliding(false);
              if (fingers.current.size === 2) {
                // A second finger: from here the two of them zoom and move it.
                const middle = { x: rest().x, y: rest().y };
                dragging.current = undefined;
                setSwiped({ x: 0, y: 0 });
                pinching.current = { ...two(), scale, moved, rest: middle };
              } else if (fingers.current.size === 1) {
                const at = zoomed ? moved : swiped;
                dragging.current = { x: event.clientX - at.x, y: event.clientY - at.y, time: event.timeStamp };
              }
            }}
            onPointerMove={(event) => {
              if (!fingers.current.has(event.pointerId)) return;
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
              const at = { x: event.clientX - from.x, y: event.clientY - from.y };
              if (zoomed) setMoved(at);
              else setSwiped(at);
            }}
            onPointerUp={(event) => {
              fingers.current.delete(event.pointerId);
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
              if (!from || zoomed) return;
              setGliding(true);
              // Far enough or fast enough, and it flies off the way it was going.
              const far = Math.hypot(swiped.x, swiped.y);
              const fast = far / Math.max(1, event.timeStamp - from.time) > FLUNG_AWAY;
              if (far > SWIPED_AWAY || (far > 24 && fast)) {
                const off = (window.innerWidth + window.innerHeight) / far;
                setLeaving(true);
                setSwiped({ x: swiped.x * off, y: swiped.y * off });
                window.setTimeout(onClose, LEAVES_IN);
              } else {
                setSwiped({ x: 0, y: 0 });
                window.setTimeout(() => setGliding(false), LEAVES_IN);
              }
            }}
            onPointerCancel={(event) => {
              fingers.current.delete(event.pointerId);
              if (fingers.current.size === 0) pinching.current = undefined;
              dragging.current = undefined;
              if (!zoomed) setSwiped({ x: 0, y: 0 });
            }}
          />
        ) : delayed ? null : (
          <LoadingView light words={t("Loading picture…")} />
        )}
        {delayed && <PictureRetry slow={full.state === "slow"} onRetry={retry} />}
      </div>
    </dialog>
  );
}

/** One of the buttons along the top: a small drawing, named for those who cannot see it. */
function Tool({
  label,
  disabled,
  pressed,
  onClick,
  children,
}: {
  label: string;
  disabled?: boolean;
  pressed?: boolean;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <button type="button" aria-label={label} title={label} disabled={disabled} aria-pressed={pressed} onClick={onClick}>
      <svg viewBox="0 0 16 16" aria-hidden="true">
        {children}
      </svg>
    </button>
  );
}
