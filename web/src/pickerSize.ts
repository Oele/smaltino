import { useEffect, useState } from "react";
import { watchWindowWidth, windowAtMost } from "./textSize";

// How tall the picker of emoji, GIFs and stickers stands (StickerPicker.tsx), and where it
// comes to rest once its handle is let go.
//
// On a narrow window it stands under the box, in the keyboard's place, as in the apps
// (Android's PickerSize.kt, iOS's ComposerPicker.swift): as tall as the keyboard was the last
// time it was up, and at least OPEN_SHARE of the window, but no taller than leaves the box and
// a quarter of the conversation in sight. Its handle drags it between LOW_SHARE of the window
// and all of the messages but a strip (HIGH_STRIP) over the place they keep under the latest
// (BELOW_LATEST, and their own padding), the box and what stands over the messages (the room's
// bar, the way up to what is new) staying; let go, it comes to rest at the nearest of three
// heights, low, as it opens, and nearly all. On a wider window it is a box by the
// button that opened it, over a strip of the conversation only: it opens taller there
// (POPOVER_OPEN_SHARE), and reaches at most up to the room's bar. Which of the three was
// chosen is kept in this browser, and the picker opens at it from then on.

/** The three heights the picker comes to rest at, lowest first. */
export type PickerStop = "low" | "open" | "high";
export const STOPS: PickerStop[] = ["low", "open", "high"];

/** The three heights, in pixels; low ≤ open ≤ high. */
export type PickerStops = Record<PickerStop, number>;

/** At least this share of the window, as the picker opens: the keyboard's own panels have about as much. */
export const OPEN_SHARE = 0.45;
/** As it opens by the button on a wider window, where it covers a strip of the conversation only. */
export const POPOVER_OPEN_SHARE = 0.6;
/** The lowest it is dragged to: this share of the window. */
export const LOW_SHARE = 0.3;
/** Of the conversation, at least this share stays in sight as the picker opens under the box. */
export const KEEP_SHARE = 0.25;
/** At its highest under the box, this much of the messages stays in sight over the place they keep under the latest. */
export const HIGH_STRIP = 48;
/**
 * Under the latest message, kept at the highest stop besides their own padding: the line that
 * says who has read it or whether it was sent (24), and the space over it (2). Kept while there
 * is none, so that one coming does not change the picker's height. As iOS's
 * `MessageMeasure.receipt` and `Space.xxs`.
 */
export const BELOW_LATEST = 24 + 2;
/** Under the way up to what is new, which floats over the top of the messages, as iOS keeps it: Space.s. */
export const UNDER_WAY_UP = 8;
/** A keyboard lower than this is a bar of suggestions over a keyboard of keys: not one to be as tall as. */
const KEYBOARD_LEAST = 160;
/** How fast a drag let go has to be, to go on to the next stop, in pixels a millisecond (Material's 125 a second). */
export const FLICK = 0.125;

const clamp = (n: number, low: number, high: number) => Math.min(Math.max(n, low), high);

/**
 * The stops under the box, for a window `window` high, a conversation `whole` high (from the
 * top of the messages that nothing covers, under the room's bar and the way up to what is new,
 * down to the window's foot) with a box `box` high at its foot, a keyboard that was `keyboard`
 * high, and messages that keep `padding` under the latest (the place of the line of who is
 * typing); opened at least `least` high where there is room for it (the web's picker had 400
 * pixels by its button before it stood under the box). As on Android and iOS.
 */
export function pickerStops(window: number, whole: number, box: number, keyboard: number, padding: number, least = 0): PickerStops {
  // The room for the messages and the picker together, under the bar and over the box.
  const room = Math.max(whole - box, 0);
  // Room for the line under the latest even while there is none, so that its coming cannot
  // change the picker's height. On a short window that is given up before the lowest stop is.
  const ceiling = Math.max(room - HIGH_STRIP, 0);
  const lowest = window * LOW_SHARE;
  const high = Math.max(ceiling - BELOW_LATEST - padding, Math.min(lowest, ceiling));
  // As it opens: the box and a quarter of the conversation stay in sight.
  const most = clamp(room - whole * KEEP_SHARE, 0, high);
  const low = Math.min(lowest, most);
  return { low, open: clamp(Math.max(keyboard, window * OPEN_SHARE, least), low, most), high };
}

/** The stops of the box by the button, with `above` pixels between the room's bar and where it stands on. */
export function popoverStops(window: number, above: number, least: number): PickerStops {
  const high = Math.max(above, 0);
  const low = Math.min(window * LOW_SHARE, high);
  return { low, open: clamp(Math.max(least, window * POPOVER_OPEN_SHARE), low, high), high };
}

/**
 * Where a drag let go at `height` comes to rest: at the nearest stop, or, after a flick
 * (`speed` in pixels a millisecond, growing above 0), at the next one in its direction.
 */
export function settle(stops: PickerStops, height: number, speed: number): PickerStop {
  if (speed > FLICK) return STOPS.find((one) => stops[one] > height + 1) ?? "high";
  if (speed < -FLICK) return [...STOPS].reverse().find((one) => stops[one] < height - 1) ?? "low";
  return STOPS.reduce((best, one) => (Math.abs(stops[one] - height) < Math.abs(stops[best] - height) ? one : best));
}

const STOP_KEY = "smaltino.picker-size";
const KEYBOARD_KEY = "smaltino.picker-keyboard";

/** The stop chosen last in this browser; as it opens, where none was. */
export function keptStop(): PickerStop {
  try {
    const kept = localStorage.getItem(STOP_KEY);
    return kept === "low" || kept === "high" ? kept : "open";
  } catch {
    return "open";
  }
}

export function keepStop(stop: PickerStop) {
  try {
    localStorage.setItem(STOP_KEY, stop);
  } catch {
    // Not kept, then: it holds while the picker is open.
  }
}

/** How high the keyboard was the last time it was up, in pixels: 0 where it never was. */
export function keptKeyboard(): number {
  try {
    return Number(localStorage.getItem(KEYBOARD_KEY)) || 0;
  } catch {
    return 0;
  }
}

/**
 * Keeps how high the device's keyboard stands while it is up, for the picker under the box
 * to open as tall: what it covers of the page, once it has stood still for a moment. (On a
 * computer there is none, and nothing is kept.)
 */
export function useKeyboardKept() {
  useEffect(() => {
    const view = window.visualViewport;
    if (!view) return;
    let still: ReturnType<typeof setTimeout> | undefined;
    const moved = () => {
      clearTimeout(still);
      still = setTimeout(() => {
        const covered = Math.round(window.innerHeight - view.height);
        // (A page zoomed in by two fingers is smaller in view too, with no keyboard.)
        if (covered < KEYBOARD_LEAST || Math.abs(view.scale - 1) > 0.01) return;
        try {
          localStorage.setItem(KEYBOARD_KEY, String(covered));
        } catch {
          // Not kept: the picker opens at its share of the window.
        }
      }, 600);
    };
    view.addEventListener("resize", moved);
    return () => {
      clearTimeout(still);
      view.removeEventListener("resize", moved);
    };
  }, []);
}

/**
 * A window as narrow as a device's held upright: one pane at a time (styles.css, 44rem), in the
 * page's own size of text.
 */
export const ONE_PANE = 44;

/**
 * Whether the window is narrow, one pane at a time (the picker then standing under the box), or at
 * most `rem` wide; as it changes.
 */
export function useNarrow(rem = ONE_PANE): boolean {
  const [narrow, setNarrow] = useState(() => windowAtMost(rem));
  useEffect(() => watchWindowWidth(() => setNarrow(windowAtMost(rem))), [rem]);
  return narrow;
}

/** The window's height, as it changes. */
export function useWindowHeight(): number {
  const [height, setHeight] = useState(window.innerHeight);
  useEffect(() => {
    const resized = () => setHeight(window.innerHeight);
    window.addEventListener("resize", resized);
    return () => window.removeEventListener("resize", resized);
  }, []);
  return height;
}
