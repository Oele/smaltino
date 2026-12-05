import { type RefObject, useLayoutEffect, useRef } from "react";

// The design system's motion (tokens.css) for what moves by script rather than by a rule in
// styles.css: a message that comes into the conversation, a reaction that comes under it, and
// the rows of a list that move to their new places. How long and how are the tokens' own, read
// from the page; and nothing moves where the system asks for less motion. Every movement here
// is a transform or a fading: what is around the thing that moves, and where a list or the
// conversation is scrolled to, stay as they are, and it ends where it would have stood at once.

type Duration = "short" | "medium" | "long";
type Easing = "standard" | "enter" | "exit";

/** Whether whoever uses the page has asked their system for less motion. */
export function lessMotion(): boolean {
  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

const read = new Map<string, string>();
/** A token as tokens.css writes it, read once (and again while the page has none yet). */
function token(name: string): string {
  let value = read.get(name);
  if (!value) {
    value = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
    if (value) read.set(name, value);
  }
  return value;
}

/** What the tokens say, for a page that has none of them yet. */
const DURATIONS: Record<Duration, number> = { short: 150, medium: 300, long: 400 };

/** How long a motion token is, in milliseconds. */
export function duration(name: Duration): number {
  const value = token(`--motion-${name}`);
  const amount = Number.parseFloat(value);
  if (Number.isNaN(amount)) return DURATIONS[name];
  return value.endsWith("ms") ? amount : amount * 1000;
}

/** An easing token. */
export function easing(name: Easing): string {
  return token(`--ease-${name}`) || "ease";
}

/**
 * A message that has just come into the conversation, someone else's or one's own: it fades
 * in and rises into its place from the spacing token `s` (8 px) lower, at `medium` with the
 * easing of what comes in. (The conversation keeps more room than that under its last message,
 * so the message lower down does not make it any longer: a reader at the end stays there.)
 */
export function arrive(element: Element) {
  if (lessMotion()) return;
  element.animate([{ opacity: 0, transform: `translateY(${token("--space-s") || "0.5rem"})` }, { opacity: 1, transform: "none" }], {
    duration: duration("medium"),
    easing: easing("enter"),
  });
}

/** A chip that has just come (a reaction under a message): it grows from 0.8 and fades in, at `short`. */
export function grow(element: Element) {
  if (lessMotion()) return;
  element.animate([{ opacity: 0, transform: "scale(0.8)" }, { opacity: 1, transform: "none" }], {
    duration: duration("short"),
    easing: easing("enter"),
  });
}

/** How far down a transform has moved an element just now, in pixels. */
function shifted(element: Element): number {
  const transform = getComputedStyle(element).transform;
  return transform && transform !== "none" ? new DOMMatrixReadOnly(transform).m42 : 0;
}

/**
 * The rows of a list go to their new places rather than jump, when rows come, go or change
 * places (the design system's lists: `medium`, `standard`). Each row carries `data-flip`, a key
 * of its own; after every drawing the rows are measured, and one that stands elsewhere than the
 * last time is moved back to where it was and slides from there to where it is now (a FLIP),
 * from where it was seen if it was still on its way. A row that is new fades in. Nothing moves
 * the first time the list has rows, and nothing that is out of sight before and after.
 *
 * `list` is the element the rows are in, or the one that scrolls them.
 */
export function useListMotion(list: RefObject<HTMLElement | null>) {
  // Where each row stood after the last drawing, from the top of the list's content.
  const stood = useRef<Map<string, number>>(undefined);
  const sliding = useRef(new WeakMap<Element, Animation>());
  useLayoutEffect(() => {
    const element = list.current;
    if (!element) {
      stood.current = undefined;
      return;
    }
    const before = stood.current;
    const rows = element.querySelectorAll<HTMLElement>("[data-flip]");
    const now = new Map<string, number>();
    const box = element.getBoundingClientRect();
    const origin = box.top - element.scrollTop;
    const moving = before !== undefined && before.size > 0 && !lessMotion();
    // Whether a place in the content is in sight, or nearly: in the list's box and in the
    // window, with half a window to spare.
    const spare = window.innerHeight / 2;
    const seen = { from: Math.max(box.top, 0) - spare, to: Math.min(box.bottom, window.innerHeight) + spare };
    const inSight = (at: number) => at + origin >= seen.from && at + origin <= seen.to;
    for (const row of rows) {
      const key = row.dataset.flip!;
      const running = sliding.current.get(row);
      const shift = running?.playState === "running" ? shifted(row) : 0;
      const at = row.getBoundingClientRect().top - origin - shift;
      now.set(key, at);
      if (!moving) continue;
      const was = before.get(key);
      if (was === undefined) {
        if (inSight(at)) row.animate([{ opacity: 0 }, { opacity: 1 }], { duration: duration("medium"), easing: easing("standard") });
        continue;
      }
      const by = was + shift - at;
      if (Math.abs(by) < 1 || !(inSight(at) || inSight(was + shift))) continue;
      running?.cancel();
      sliding.current.set(
        row,
        row.animate([{ transform: `translateY(${by}px)` }, { transform: "none" }], { duration: duration("medium"), easing: easing("standard") }),
      );
    }
    stood.current = now;
  });
}
