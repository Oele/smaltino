import { useLayoutEffect, useRef } from "react";
import { Button } from "./Button";
import { ErrorText } from "./ErrorText";
import { t } from "./i18n";
import { Icon, type IconName } from "./Icon";
import { duration, easing, lessMotion } from "./motion";

/*
 * A banner (design step 7): a band of one tone over a list or a conversation, or in the
 * composer's place, that says something that holds for a while (until it changes or is dealt
 * with), with at most two actions. Not for what was just done (the Toast), not for a field's
 * error (ErrorText), not for a call (the call bars). The same thing as Android's ui/Banner.kt
 * and iOS's Banner.swift.
 *
 * Shown inside an Unfold, which opens it out as it comes and folds it away as it goes; a
 * banner whose tone or words change does so in place (styles.css, "Banners"): its ground
 * cross-fades, its words come in anew, and its height follows.
 */

/**
 * What a banner says, by how much it asks of the user: `info` something to know (catching up,
 * someone in a call here, a choice waiting); `warning` something the user should act on
 * (offline, this device not verified, no recovery); `error` something wrong now (the sync
 * failed, an identity changed since it was verified).
 */
export type BannerTone = "info" | "warning" | "error";

/** One of a banner's actions: its words, what it does, and whether it is the main one. */
export interface BannerAction {
  label: string;
  onClick: () => void;
  /** The main one stands last, at the end; filled where the banner is in the composer's place. */
  main?: boolean;
  disabled?: boolean;
}

/**
 * A banner: `text` (at most two lines, the whole of it in the page for a screen reader), under
 * an optional `title` (only where the text alone does not say what it is about); a drawing at
 * its start (`icon`, or a small spinner while `busy`, when its actions wait); "Not now"
 * (`dismiss`) and up to two `actions`, the way out first and the main one last, at the end.
 * `problem`: what went wrong with the last action, under the words (ErrorText's block).
 *
 * The words and the actions share a line where the words fit on one line beside them, 56 high;
 * else the actions take a line of their own under the words, at the end. One node to a screen
 * reader (a status, its actions in it), heard as it comes and as its words change, politely: a
 * lost connection is no reason to interrupt. `placement`: under the top bar (`top`), or in the
 * composer's place (`foot`), where its main action is filled as the conversation's own are.
 * `className` names it for the tests and the pictures; `label` names it where its words alone
 * would not (the messages chosen).
 */
export function Banner({
  tone,
  text,
  title,
  icon,
  actions = [],
  dismiss,
  busy = false,
  problem,
  placement = "top",
  label,
  className,
}: {
  tone: BannerTone;
  text: string;
  title?: string;
  icon?: IconName;
  actions?: BannerAction[];
  dismiss?: { onClick: () => void; label?: string };
  busy?: boolean;
  problem?: string;
  placement?: "top" | "foot";
  label?: string;
  className?: string;
}) {
  const box = useRef<HTMLDivElement>(null);
  // Its height follows when what it says changes in place (catching up, then offline), at
  // `medium` with the standard easing; where less motion is asked for, at once.
  const height = useRef<number>(undefined);
  useLayoutEffect(() => {
    const element = box.current;
    if (!element) return;
    const now = element.getBoundingClientRect().height;
    const was = height.current;
    height.current = now;
    if (was === undefined || Math.abs(was - now) < 1 || lessMotion()) return;
    element.animate([{ height: `${was}px`, overflow: "hidden" }, { height: `${now}px`, overflow: "hidden" }], {
      duration: duration("medium"),
      easing: easing("standard"),
    });
  }, [text, title, tone, busy, problem, actions.length, dismiss !== undefined]);
  // The way out first, the main one last.
  const ordered = [...actions].sort((a, b) => Number(Boolean(a.main)) - Number(Boolean(b.main)));
  const acts = dismiss !== undefined || ordered.length > 0;
  return (
    <div ref={box} role="status" aria-label={label} className={["banner", tone, placement === "foot" && "foot", className].filter(Boolean).join(" ")}>
      <div className="banner-main">
        {(busy || icon) && (
          <span className="banner-icon" aria-hidden="true">
            {busy ? <span className="spinner" /> : icon && <Icon name={icon} />}
          </span>
        )}
        <div className="banner-words">
          {title && <p className="banner-title">{title}</p>}
          {/* (Words that change come in anew, at `short`: styles.css.) */}
          <p key={text} className="banner-text">
            {text}
          </p>
          {problem && <ErrorText text={problem} assertive />}
        </div>
      </div>
      {acts && (
        <div className="banner-actions">
          {dismiss && (
            <Button kind="text" disabled={busy} onClick={dismiss.onClick}>
              {dismiss.label ?? t("Not now")}
            </Button>
          )}
          {ordered.map((action, index) => (
            <Button
              // (By place: an action whose words change while it works keeps its focus.)
              key={index}
              kind={action.main && placement === "foot" ? "filled" : "text"}
              disabled={busy || action.disabled}
              onClick={action.onClick}
            >
              {action.label}
            </Button>
          ))}
        </div>
      )}
    </div>
  );
}
