import { useEffect, useRef, useState } from "react";
import { t } from "./i18n";
import { IconButton } from "./Icon";
import { MAX_ZOOM, MIN_ZOOM, type MapSource, TILE, mapSource, project, tileUrl, unproject } from "./map";

/** What a map shows: the place at its middle, and how far in it is zoomed (fractions too). */
export type View = { latitude: number; longitude: number; zoom: number };

/** Where the tiles come from, once that is known. */
function useMapSource(): MapSource | undefined {
  const [source, setSource] = useState<MapSource>();
  useEffect(() => {
    let live = true;
    void mapSource().then((known) => live && setSource(known));
    return () => {
      live = false;
    };
  }, []);
  return source;
}

/** How large an element is on screen, kept up to date. */
function useSize(element: React.RefObject<HTMLElement | null>): { width: number; height: number } {
  const [size, setSize] = useState({ width: 0, height: 0 });
  useEffect(() => {
    const seen = element.current;
    if (!seen) return;
    const measure = () => setSize({ width: seen.clientWidth, height: seen.clientHeight });
    measure();
    const watching = new ResizeObserver(measure);
    watching.observe(seen);
    return () => watching.disconnect();
  }, [element]);
  return size;
}

/**
 * One tile, fetched and shown from memory: the site lets pictures come only from itself,
 * and fetching from anywhere. The browser keeps it as its caching headers say, and asks
 * with this site as its Referer (the site sends none elsewhere), as OpenStreetMap asks. A
 * tile scrolled away before it came is not waited for.
 */
function Tile({ url, left, top, width, height }: { url: string; left: number; top: number; width: number; height: number }) {
  const [shown, setShown] = useState<string>();
  useEffect(() => {
    const stop = new AbortController();
    let made: string | undefined;
    fetch(url, { signal: stop.signal, referrerPolicy: "origin", credentials: "omit" })
      .then((answer) => (answer.ok ? answer.blob() : undefined))
      .then((picture) => {
        if (!picture || stop.signal.aborted) return;
        made = URL.createObjectURL(picture);
        setShown(made);
      })
      .catch(() => undefined);
    return () => {
      stop.abort();
      if (made) URL.revokeObjectURL(made);
    };
  }, [url]);
  return shown ? <img src={shown} alt="" draggable={false} data-tile={url} style={{ left, top, width, height }} /> : null;
}

const clampZoom = (zoom: number) => Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, zoom));

/**
 * A map around `view`, with a pin at its middle and whose map it is in a corner. Only the
 * tiles on screen are asked for. With `onView` it moves: dragged with the mouse or a
 * finger, zoomed with the wheel, two fingers, a double click, its buttons, or + and - (and
 * moved with the arrow keys); each move is told. Without it, it stands still.
 */
export function MapView({
  view,
  onView,
  label,
  className,
}: {
  view: View;
  onView?: (view: View) => void;
  label: string;
  className?: string;
}) {
  const box = useRef<HTMLDivElement>(null);
  const size = useSize(box);
  const source = useMapSource();
  // The view as last told, for the moves that come before the next drawing.
  const latest = useRef(view);
  latest.current = view;
  const pointers = useRef(new Map<number, { x: number; y: number }>());

  /** Moves the map by (dx, dy) screen pixels, then zooms it by `zoomBy` around `at` (the middle when absent). */
  const move = (dx: number, dy: number, zoomBy = 0, at?: { x: number; y: number }) => {
    if (!onView) return;
    const was = latest.current;
    const zoom = clampZoom(was.zoom + zoomBy);
    const middle = project(was.latitude, was.longitude, was.zoom);
    const ax = at ? at.x - size.width / 2 : 0;
    const ay = at ? at.y - size.height / 2 : 0;
    // The point under `at` once moved stays under it once zoomed.
    const k = 2 ** (zoom - was.zoom);
    const place = unproject((middle.x - dx + ax) * k - ax, (middle.y - dy + ay) * k - ay, zoom);
    const now = { ...place, zoom };
    latest.current = now;
    onView(now);
  };

  // The wheel, which must not also scroll what is around the map.
  useEffect(() => {
    const element = box.current;
    if (!element || !onView) return;
    const wheel = (event: WheelEvent) => {
      event.preventDefault();
      const bounds = element.getBoundingClientRect();
      const lines = event.deltaMode === WheelEvent.DOM_DELTA_LINE ? 40 : 1;
      move(0, 0, -event.deltaY * lines * 0.002, { x: event.clientX - bounds.left, y: event.clientY - bounds.top });
    };
    element.addEventListener("wheel", wheel, { passive: false });
    return () => element.removeEventListener("wheel", wheel);
  });

  const level = Math.max(0, Math.min(MAX_ZOOM, Math.round(view.zoom)));
  const scale = 2 ** (view.zoom - level);
  const side = TILE * scale;
  const middle = project(view.latitude, view.longitude, level);
  const left = size.width / 2 - middle.x * scale;
  const top = size.height / 2 - middle.y * scale;
  const tiles = [];
  if (source && size.width > 0 && size.height > 0) {
    const n = 2 ** level;
    const firstColumn = Math.floor(-left / side);
    const firstRow = Math.max(0, Math.floor(-top / side));
    for (let row = firstRow; row < n && row * side + top < size.height; row++) {
      for (let column = firstColumn; column * side + left < size.width; column++) {
        const x = Math.round(column * side + left);
        const y = Math.round(row * side + top);
        tiles.push(
          <Tile
            key={`${level}/${column}/${row}`}
            url={tileUrl(source, level, ((column % n) + n) % n, row)}
            left={x}
            top={y}
            width={Math.round((column + 1) * side + left) - x}
            height={Math.round((row + 1) * side + top) - y}
          />,
        );
      }
    }
  }

  const moving = onView !== undefined;
  const point = (event: { clientX: number; clientY: number }) => {
    const bounds = box.current?.getBoundingClientRect();
    return { x: event.clientX - (bounds?.left ?? 0), y: event.clientY - (bounds?.top ?? 0) };
  };
  // The map itself, and beside it (not in it: a picture holds nothing that can be
  // pressed) its buttons and whose map it is.
  return (
    <div className={["map", moving ? "moving" : "", className ?? ""].join(" ")}>
    <div
      ref={box}
      className="map-view"
      role={moving ? "application" : "img"}
      aria-roledescription={t("map")}
      aria-label={label}
      tabIndex={moving ? 0 : undefined}
      data-latitude={view.latitude.toFixed(6)}
      data-longitude={view.longitude.toFixed(6)}
      data-zoom={view.zoom.toFixed(2)}
      onPointerDown={
        moving
          ? (event) => {
              event.currentTarget.setPointerCapture(event.pointerId);
              pointers.current.set(event.pointerId, point(event));
            }
          : undefined
      }
      onPointerMove={
        moving
          ? (event) => {
              const was = pointers.current.get(event.pointerId);
              if (!was) return;
              const now = point(event);
              const others = [...pointers.current].filter(([id]) => id !== event.pointerId).map(([, p]) => p);
              const other = others[0];
              if (other) {
                // Two fingers: the middle between them moves the map, their distance zooms it.
                const before = Math.hypot(was.x - other.x, was.y - other.y);
                const after = Math.hypot(now.x - other.x, now.y - other.y);
                const zoomBy = before > 0 && after > 0 ? Math.log2(after / before) : 0;
                const mid = { x: (now.x + other.x) / 2, y: (now.y + other.y) / 2 };
                move((now.x - was.x) / 2, (now.y - was.y) / 2, zoomBy, mid);
              } else {
                move(now.x - was.x, now.y - was.y);
              }
              pointers.current.set(event.pointerId, now);
            }
          : undefined
      }
      onPointerUp={moving ? (event) => pointers.current.delete(event.pointerId) : undefined}
      onPointerCancel={moving ? (event) => pointers.current.delete(event.pointerId) : undefined}
      onDoubleClick={moving ? (event) => move(0, 0, 1, point(event)) : undefined}
      onKeyDown={
        moving
          ? (event) => {
              const step = 64;
              const keys: Record<string, () => void> = {
                ArrowLeft: () => move(step, 0),
                ArrowRight: () => move(-step, 0),
                ArrowUp: () => move(0, step),
                ArrowDown: () => move(0, -step),
                "+": () => move(0, 0, 1),
                "=": () => move(0, 0, 1),
                "-": () => move(0, 0, -1),
              };
              const key = keys[event.key];
              if (!key) return;
              event.preventDefault();
              key();
            }
          : undefined
      }
    >
      <div className="map-tiles" aria-hidden="true">
        {tiles}
      </div>
      <svg className="map-pin" viewBox="0 0 24 32" aria-hidden="true">
        <path d="M12 31s-10-10.5-10-19a10 10 0 0 1 20 0c0 8.5-10 19-10 19Z" />
        <circle cx="12" cy="12" r="4" />
      </svg>
    </div>
      {moving && (
        <span className="map-zoom">
          <IconButton icon="plus" label={t("Zoom in")} onClick={() => move(0, 0, 1)} disabled={view.zoom >= MAX_ZOOM} />
          <IconButton icon="minus" label={t("Zoom out")} onClick={() => move(0, 0, -1)} disabled={view.zoom <= MIN_ZOOM} />
        </span>
      )}
      {source && (
        <a className="map-credit" href={source.copyright} target="_blank" rel="noopener noreferrer">
          {source.attribution}
        </a>
      )}
    </div>
  );
}
