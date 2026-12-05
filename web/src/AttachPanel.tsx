import { t } from "./i18n";
import { type KeyboardEvent, type PointerEvent, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { overPage } from "./ContextMenu";
import { Icon, type IconName } from "./Icon";
import { useNarrow } from "./pickerSize";

/** One of the panel's round buttons. */
export interface AttachAction {
  label: string;
  icon: IconName;
  /** For what is switched on and off (the formatting bar): whether it is on now. */
  on?: boolean;
  onSelect: () => void;
}

/** How many round buttons stand in a row, as on Android and iOS. */
const PER_ROW = 4;

/**
 * What the plus in the composer opens: a panel of round buttons with their names under
 * them, four to a row, as Signal, WhatsApp and Slack have it (asked for on 2026-12-04;
 * .lab/attach/spec.md). On a narrow window a sheet from below, across the window, over a
 * dimmed page; on a wide one the same buttons in a panel by the plus, which it grows out of.
 * Its buttons in the order of the spec (Gallery, Camera, Video, File, Poll, Location,
 * Formatting), those that apply here (`actions`). No recent photos, as on Android and iOS: a
 * browser cannot see the device's photos.
 *
 * The browser's own modal <dialog>: the focus goes into it, to its first button, and the
 * page under it cannot be reached; Escape, a click or touch beside it and (on a narrow
 * window) a swipe down on it put it away, and the focus goes back to the plus (`from`). The
 * arrow keys go from button to button, as in a grid. A button chosen puts it away first,
 * then does what it does.
 */
export function AttachPanel({ from, actions, onClose }: { from: HTMLElement; actions: AttachAction[]; onClose: () => void }) {
  const narrow = useNarrow();
  const panel = useRef<HTMLDialogElement>(null);
  const buttons = useRef<HTMLDivElement>(null);
  // By the plus on a wide window: its left edge in line with the plus, its foot a little
  // over it; moved in from the window's edges where it would not be seen whole.
  const [place, setPlace] = useState<{ left: number; bottom: number }>();
  // Open before it is measured: shut, it has no size.
  useLayoutEffect(() => {
    const dialog = panel.current;
    if (dialog && !dialog.open) dialog.showModal();
  }, []);
  useLayoutEffect(() => {
    if (narrow) return;
    const plus = from.getBoundingClientRect();
    const width = panel.current?.offsetWidth ?? 0;
    setPlace({
      left: Math.max(8, Math.min(plus.left, window.innerWidth - width - 8)),
      bottom: Math.max(8, window.innerHeight - plus.top + 8),
    });
  }, [narrow, from]);
  // The focus to its first button, once it is seen where it stands (a hidden one takes none).
  const focused = useRef(false);
  const seen = narrow || place !== undefined;
  useEffect(() => {
    if (!seen || focused.current) return;
    focused.current = true;
    buttons.current?.querySelector<HTMLElement>("button")?.focus();
  }, [seen]);
  // Put away, the focus goes back to the plus: once the panel is gone from the page, as
  // the page under an open one takes none.
  useEffect(() => () => from.focus({ preventScroll: true }), [from]);
  const close = onClose;

  // A swipe down on a sheet puts it away: it follows the finger down, and goes once it is
  // drawn down past a quarter of its height (or flicked); otherwise it comes back.
  const drag = useRef<{ id: number; from: number; at: number; when: number }>(undefined);
  const [down, setDown] = useState(0);
  const onPointerDown = (event: PointerEvent) => {
    if (!narrow || event.pointerType === "mouse") return;
    drag.current = { id: event.pointerId, from: event.clientY, at: event.clientY, when: event.timeStamp };
  };
  const onPointerMove = (event: PointerEvent) => {
    const going = drag.current;
    if (!going || going.id !== event.pointerId) return;
    going.at = event.clientY;
    setDown(Math.max(0, event.clientY - going.from));
  };
  const onPointerUp = (event: PointerEvent) => {
    const going = drag.current;
    if (!going || going.id !== event.pointerId) return;
    drag.current = undefined;
    const moved = Math.max(0, going.at - going.from);
    const flicked = moved / Math.max(1, event.timeStamp - going.when) > 0.6;
    const height = panel.current?.offsetHeight ?? 1;
    if (moved > height / 4 || (flicked && moved > 24)) {
      close();
    } else {
      setDown(0);
    }
  };

  const onKeyDown = (event: KeyboardEvent) => {
    const all = [...(buttons.current?.querySelectorAll<HTMLElement>("button") ?? [])];
    const now = all.indexOf(document.activeElement as HTMLElement);
    if (now < 0) return;
    const to = {
      ArrowRight: now + 1,
      ArrowLeft: now - 1,
      ArrowDown: now + PER_ROW,
      ArrowUp: now - PER_ROW,
      Home: 0,
      End: all.length - 1,
    }[event.key];
    if (to === undefined) return;
    event.preventDefault();
    all[Math.max(0, Math.min(all.length - 1, to))]?.focus();
  };

  return createPortal(
    <dialog
      ref={panel}
      className={narrow ? "attach-panel sheet" : "attach-panel by-plus"}
      aria-label={t("Attach")}
      style={
        narrow
          ? down > 0
            ? { transform: `translateY(${down}px)`, transition: "none" }
            : undefined
          : place
            ? { left: place.left, bottom: place.bottom }
            : { visibility: "hidden" }
      }
      // Escape (the browser's own closing of a modal dialog), and only this one's.
      onCancel={(event) => {
        event.preventDefault();
        close();
      }}
      onClick={(event) => {
        // A click beside it lands on the dialog element itself, on its backdrop.
        if (event.target === panel.current) close();
      }}
      onKeyDown={onKeyDown}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerCancel={onPointerUp}
    >
      <div className="attach-body">
        {narrow && <span className="attach-handle" aria-hidden="true" />}
        <div className="attach-buttons" ref={buttons}>
          {actions.map((action) => (
            <button
              key={action.label}
              type="button"
              className="attach-button"
              aria-pressed={action.on}
              onClick={() => {
                close();
                action.onSelect();
              }}
            >
              <span className="attach-round">
                <Icon name={action.icon} />
              </span>
              <span className="attach-label">{action.label}</span>
            </button>
          ))}
        </div>
      </div>
    </dialog>,
    overPage(),
  );
}
