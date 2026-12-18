import { type CSSProperties, Fragment, type KeyboardEvent, type MouseEvent, type PointerEvent, type RefObject, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { IconName } from "./Icon";
import { ListRow } from "./ListRow";

/** Where a menu opens: where the pointer was, or beside what it is about. */
export interface MenuPoint {
  x: number;
  y: number;
  /** Whether it was asked for from the keyboard: the keys go through it from the start. */
  keys?: boolean;
  /**
   * Whether it opens above and to the left of the point, its corner there, as for a
   * button in the bottom right corner of something (the list's "+").
   */
  above?: boolean;
  /**
   * Whether it opens below and to the left of the point, its right edge there, as for a
   * button at the right of something (a message's "More").
   */
  end?: boolean;
  /**
   * The button it was asked for from, where the focus goes back to when it is put away, as
   * for any menu button: also where a click gave that button no focus, as in Safari on a Mac.
   */
  from?: HTMLElement;
}

/** One thing a menu offers. */
export interface MenuItem {
  label: string;
  icon?: IconName;
  /** What cannot be undone, is done to someone or tells on them: set apart by its colour. */
  danger?: boolean;
  /** Begins a group of its own: a line above it. */
  apart?: boolean;
  /** One of several of which one holds: said, and whether it is this one. */
  chosen?: boolean;
  /**
   * Something on or off by itself (the reading view): said as a box to tick
   * (`menuitemcheckbox`), and whether it is on; ticked where it is, as `chosen` is.
   */
  checked?: boolean;
  /** Out of reach for now (a change of the pins while another is on its way): drawn faded, does nothing. */
  disabled?: boolean;
  onSelect: () => void;
}

/**
 * Whether text was selected as the last press began. Safari on a Mac (and other browsers
 * there) selects the word or link under a right click before the page hears of the click:
 * a selection that was not there when the button went down is the browser's doing, not the
 * user's, and is no reason to leave the menu to the browser.
 */
let selectedAtPress = false;
if (typeof document !== "undefined") {
  document.addEventListener(
    "pointerdown",
    () => {
      const selection = window.getSelection();
      selectedAtPress = selection !== null && !selection.isCollapsed;
    },
    { capture: true },
  );
}

/**
 * Answers a right click (or a long press, or the menu key) on something that has a menu of
 * its own: where that menu is to open, and the browser's is kept away. Nothing when the
 * browser's own menu is the one wanted, which stays within reach: with Shift held, on text
 * that the user has selected (to copy it, to look it up), in what is typed into, and on what
 * plays.
 */
export function menuPoint(event: MouseEvent): MenuPoint | undefined {
  if (event.shiftKey || event.defaultPrevented) return undefined;
  const target = event.target as HTMLElement;
  if (target.closest("input, textarea, select, [contenteditable], video, audio")) return undefined;
  // From the keyboard there is no pointer.
  const fromKeys = event.clientX === 0 && event.clientY === 0;
  const selection = window.getSelection();
  if (selection && !selection.isCollapsed && selection.rangeCount > 0 && selection.getRangeAt(0).intersectsNode(target)) {
    if (fromKeys || selectedAtPress) return undefined;
    // The word the click itself selected is let go of again: not left marked under the
    // menu, nor taken next time for one the user selected.
    selection.removeAllRanges();
  }
  event.preventDefault();
  // From the keyboard: under what has the focus.
  if (fromKeys) {
    const box = target.getBoundingClientRect();
    return { x: box.left + 16, y: box.bottom, keys: true };
  }
  return { x: event.clientX, y: event.clientY };
}

/**
 * Where what opens over the page is put: within the page's main part, so that it is
 * inside a landmark, as everything on a page should be for those who go by them.
 */
export function overPage(): Element {
  return document.querySelector("main") ?? document.body;
}

/**
 * Where a menu stands: at the point it was opened for, moved in from the edges of the
 * window as far as it has to be to be seen whole. Until it has been measured it is laid
 * out unseen. `holds` is whatever its size depends on: it is measured again when that
 * changes. (Measured as it is laid out, not as it is drawn: while it grows into place it
 * is drawn smaller than it will be.)
 */
export function useMenuPlace(menu: RefObject<HTMLElement | null>, at: MenuPoint | undefined, holds?: unknown): CSSProperties {
  const [place, setPlace] = useState<{ left: number; top: number }>();
  const above = at?.above === true;
  const end = at?.end === true;
  const x = at?.x;
  const y = at?.y;
  useLayoutEffect(() => {
    const box = menu.current;
    if (!box || x === undefined || y === undefined) return;
    const left = above || end ? x - box.offsetWidth : x;
    const top = above ? y - box.offsetHeight : y;
    setPlace({
      left: Math.max(8, Math.min(left, window.innerWidth - box.offsetWidth - 8)),
      top: Math.max(8, Math.min(top, window.innerHeight - box.offsetHeight - 8)),
    });
  }, [menu, x, y, above, end, holds]);
  return place ?? { left: 0, top: 0, visibility: "hidden" };
}

/**
 * How a menu is gone through by hand, whatever lists its entries (`role="menuitem"` and its
 * kin) inside `menu`. One entry is marked at a time, as in any menu: the one the pointer is
 * on, or the one the keys have gone to. The mark is the focus, which goes with the pointer.
 * Asked for with the pointer, the menu itself has the focus and nothing is marked until
 * the pointer or a key gets to something; asked for from the keyboard (`fromKeys`), its
 * first entry is marked at once. The arrows, Home and End move through it, a letter goes
 * to the next entry that begins with it, Escape and Tab put it away. The frame that shows
 * where the keyboard is, is drawn only while the keys are what moves through it
 * (`data-keys`).
 *
 * `ready` says that the menu stands where it will be seen, and `holds` is whatever its
 * entries depend on, for a menu that gets them after it has opened. What is returned goes
 * on the menu's own element.
 */
export function useMenuMarks(
  menu: RefObject<HTMLElement | null>,
  { fromKeys, ready, holds, onClose }: { fromKeys: boolean; ready: boolean; holds?: unknown; onClose: () => void },
) {
  const [keys, setKeys] = useState(fromKeys);
  // (Not those out of reach for now, which the focus cannot go to.)
  const entries = () => [...(menu.current?.querySelectorAll<HTMLElement>('[role^="menuitem"]:not(:disabled)') ?? [])];
  // Every opening begins the way it was asked for.
  useEffect(() => {
    if (ready) setKeys(fromKeys);
  }, [ready, fromKeys]);
  useEffect(() => {
    const el = menu.current;
    if (!ready || !el) return;
    // Whoever has gone to an entry already stays there.
    if (el.contains(document.activeElement) && document.activeElement !== el) return;
    ((fromKeys && entries()[0]) || el).focus({ preventScroll: true });
    // (`holds`: entries that came later are gone to then.)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ready, fromKeys, holds]);

  const onKeyDown = (event: KeyboardEvent) => {
    const all = entries();
    // Nothing marked yet (-1): down goes to the first, up to the last.
    const now = all.indexOf(document.activeElement as HTMLElement);
    const up = now < 0 ? all.length - 1 : (now - 1 + all.length) % all.length;
    const to = { ArrowDown: (now + 1) % all.length, ArrowUp: up, Home: 0, End: all.length - 1 }[event.key];
    if (to !== undefined) {
      event.preventDefault();
      event.stopPropagation();
      setKeys(true);
      all[to]?.focus();
    } else if (event.key === "Escape" || event.key === "Tab") {
      event.preventDefault();
      event.stopPropagation();
      onClose();
    } else if (event.key.length === 1 && event.key !== " " && !event.ctrlKey && !event.metaKey && !event.altKey) {
      // A letter goes to the next thing that begins with it, as in any menu (and not into
      // the box to write in, where letters typed elsewhere on the page go).
      event.preventDefault();
      event.stopPropagation();
      const letter = event.key.toLowerCase();
      setKeys(true);
      [...all.slice(now + 1), ...all.slice(0, now + 1)].find((one) => one.textContent?.trim().toLowerCase().startsWith(letter))?.focus();
    }
  };
  return {
    tabIndex: -1,
    "data-keys": keys || undefined,
    onKeyDown,
    // (When it moves, not when it merely is there: a pointer left lying over the menu does
    // not take the mark back from the keys.)
    onPointerMove: (event: PointerEvent) => {
      const entry = (event.target as HTMLElement).closest<HTMLElement>('[role^="menuitem"]');
      if (!entry || !menu.current?.contains(entry)) return;
      setKeys(false);
      if (document.activeElement !== entry) entry.focus({ preventScroll: true });
    },
    // The pointer gone from it, nothing is marked.
    onPointerLeave: () => {
      if (!keys) menu.current?.focus({ preventScroll: true });
    },
  };
}

/**
 * A menu of the app's own, over the page where the pointer was: what can be done with the
 * one thing that was clicked. The arrow keys go through it, Escape and a click beside it
 * close it, and the focus then returns to where it was. Its entries are list rows of a
 * menu (ListRow.tsx; styles.css, "Menus"): where any has a drawing, each has one or its
 * room, and the one of several that holds is ticked there.
 */
export function ContextMenu({ at, label, items, onClose }: { at: MenuPoint; label: string; items: MenuItem[]; onClose: () => void }) {
  const menu = useRef<HTMLDivElement>(null);
  const place = useMenuPlace(menu, at, items.length);
  // The focus goes into it, once it is in its place and can be seen. It returns to where
  // it was when the menu is put away without a choice (to the button it came from, if it
  // came from one); what is chosen may want the focus for itself (a reply, in the box to
  // write in).
  const chosen = useRef(false);
  const before = useRef(at.from ?? (document.activeElement instanceof HTMLElement ? document.activeElement : undefined));
  // (Given back before the menu goes, while what had it can still be seen: a message's "More"
  // is shown only while the message is pointed at, has the focus in it, or has its menu open,
  // and as the menu goes the pointer may lie on none of it yet. And once more as it goes.)
  const putAway = () => {
    before.current?.focus({ preventScroll: true });
    onClose();
  };
  const placed = place.visibility !== "hidden";
  const marks = useMenuMarks(menu, { fromKeys: at.keys === true, ready: placed, holds: items.length, onClose: putAway });
  useEffect(
    () => () => {
      if (!chosen.current) before.current?.focus();
    },
    [],
  );
  const drawn = items.some((item) => item.icon !== undefined || item.chosen !== undefined || item.checked !== undefined);

  return createPortal(
    <div
      className="menu-backdrop"
      onClick={(event) => event.target === event.currentTarget && putAway()}
      // A right click beside it puts it away as a click does, and brings up no other menu.
      onContextMenu={(event) => {
        event.preventDefault();
        putAway();
      }}
    >
      <div ref={menu} className="menu" role="menu" aria-label={label} style={place} {...marks}>
        {items.map((item) => (
          <Fragment key={item.label}>
            {item.apart && <div role="separator" />}
            <ListRow
              role={item.chosen !== undefined ? "menuitemradio" : item.checked !== undefined ? "menuitemcheckbox" : "menuitem"}
              aria-checked={item.chosen ?? item.checked}
              headline={item.label}
              // (The one that holds, or what is on, ticked, as Android's menus have it: "save" is the tick.)
              leading={item.chosen || item.checked ? { icon: "save" } : item.icon ? { icon: item.icon } : drawn ? { icon: null } : undefined}
              density="compact"
              highlight="bleed"
              danger={item.danger}
              disabled={item.disabled}
              onClick={() => {
                if (item.disabled) return;
                chosen.current = true;
                onClose();
                item.onSelect();
              }}
            />
          </Fragment>
        ))}
      </div>
    </div>,
    overPage(),
  );
}
