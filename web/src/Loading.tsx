import { useEffect, useState } from "react";
import { t } from "./i18n";
import { duration } from "./motion";

/*
 * What stands where something has not come yet (design step 7), the same thing as Android's
 * LoadingRows, LoadingView and LoadingInline (ui/States.kt) and iOS's States.swift. Nothing at
 * all shows for the first `medium` (300 ms): what comes sooner never flashes a spinner or grey
 * rows. Then it fades in at `short` (styles.css, "Loading").
 *
 * Kept as they are, not these: a busy button's words ("Saving…"), progress that is counted
 * (exporting, the QR code's steps), and the boxes kept for pictures, link cards and maps.
 */

/**
 * Whether the motion token `medium` has gone by since it was first drawn; with `waiting`, since
 * that last became true (and never while it is false), for what waits in place of something
 * that is already drawn (a video's tile while its file comes, RoomView.tsx).
 */
export function useShownAfter(after: number = duration("medium"), waiting = true): boolean {
  const [shown, setShown] = useState(false);
  useEffect(() => {
    if (!waiting) {
      setShown(false);
      return;
    }
    const showing = setTimeout(() => setShown(true), after);
    return () => clearTimeout(showing);
  }, [after, waiting]);
  return shown && waiting;
}

/** The shape of the rows that stand in for the list's: ListRow's, measure for measure. */
export type RowShape = "two-line" | "one-line" | "compact" | "thumbnail" | "three-line";

// Widths of the bars, from a fixed series rather than at random, so that pictures compare:
// the headline's 40 to 60% of the words' width, the supporting line's 70 to 85%.
const HEADLINES = [52, 44, 60, 48, 56, 40, 58, 46];
const SUPPORTING = [80, 72, 85, 76, 70, 82, 74, 78];

/**
 * A list whose rows have not come: placeholder rows in the shape of the `ListRow`s they stand
 * for (rooms, a room's people, threads, files, devices, …), `count` of them (3 unless the screen
 * knows better), pulsing together (not under less motion). To a screen reader one thing, its
 * `words` ("Loading people…"): a status, its rows hidden. The rows that come take their place
 * at the same heights, so nothing moves.
 */
export function LoadingRows({ shape = "two-line", count = 3, words, className }: { shape?: RowShape; count?: number; words: string; className?: string }) {
  const shown = useShownAfter();
  const density = shape === "thumbnail" || shape === "three-line" ? "two-line" : shape;
  return (
    <div className={className ? `loading-rows ${className}` : "loading-rows"} role="status" aria-busy="true">
      {shown && (
        <>
          <span className="sr-only">{words}</span>
          {Array.from({ length: count }, (_, n) => (
            <div key={n} className={`list-row ${density} placeholder ${shape}`} aria-hidden="true">
              <span className="placeholder-start" />
              <span className="placeholder-bars">
                <span style={{ width: `${HEADLINES[n % HEADLINES.length]}%` }} />
                {shape !== "one-line" && shape !== "compact" && <span style={{ width: `${SUPPORTING[n % SUPPORTING.length]}%` }} />}
                {shape === "three-line" && <span style={{ width: `${SUPPORTING[(n + 3) % SUPPORTING.length]}%` }} />}
              </span>
            </div>
          ))}
        </>
      )}
    </div>
  );
}

/**
 * A view whose content has not come (the app starting, a conversation opening, a room's
 * settings, the QR code): a spinner of 40 in the primary colour, across the middle and 48 below
 * the top, as an EmptyState's page, with `words` under it where they say more than "Loading"
 * ("Opening…"). `light`: white, on the picture viewer's black. `after`: how long nothing shows,
 * 0 where the user just asked for it again ("Try again" brings the spinner back at once).
 */
export function LoadingView({ words, light = false, after }: { words?: string; light?: boolean; after?: number }) {
  const shown = useShownAfter(after);
  return (
    <div className={light ? "loading view light" : "loading view"} role="status">
      {shown && (
        <>
          <span className="spinner large" aria-hidden="true" />
          {words ? <p>{words}</p> : <span className="sr-only">{t("Loading…")}</span>}
        </>
      )}
    </div>
  );
}

/**
 * Part of a view that has not come (a search's status, a picker's grid, the emails, more rows
 * at a list's end): a small spinner (20, a stroke of 2) and `words` on one line, in body-medium
 * on-surface-variant, 16 at the sides; `alone`, the spinner by itself (older messages at the
 * top of a conversation).
 */
export function LoadingInline({ words, alone = false, className }: { words?: string; alone?: boolean; className?: string }) {
  const shown = useShownAfter();
  return (
    <p className={["loading inline", alone ? "alone" : "", className ?? ""].filter(Boolean).join(" ")} role="status">
      {shown && (
        <>
          <span className="spinner small" aria-hidden="true" />
          {words && !alone ? words : <span className="sr-only">{words ?? t("Loading…")}</span>}
        </>
      )}
    </p>
  );
}

/**
 * A part of a view asked for anew while what it showed stays (the room list while the rooms of
 * a space just chosen are asked for): Material's linear indicator, indeterminate, 4 high along
 * the top of what it is about and over it, so that nothing moves: a stretch of the primary
 * colour going across its track, secondary-container (standing still in the middle under less
 * motion). After `medium`, as all of these; `after` 0 where the user just asked again ("Try
 * again"). To a screen reader a progress bar, `words`. As Android's and iOS's LoadingBar.
 */
export function LoadingBar({ words, after }: { words: string; after?: number }) {
  const shown = useShownAfter(after);
  return <div className="loading-bar">{shown && <div className="loading-bar-track" role="progressbar" aria-label={words} />}</div>;
}
