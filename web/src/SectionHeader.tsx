import { t } from "./i18n";
import type { ReactNode } from "react";
import { Icon } from "./Icon";

// The header over a part of a list, the same wherever a list has parts, as the Android app's
// SectionHeader.kt: title-small, in the on-surface-variant (a group of settings has it in the
// primary), 16px in from the sides, 16 above it and 4 under it, so that it stands with what
// it heads. It may say how many it heads ("Admins (2)", in the same words), fold its part
// away and back (a button as tall as a touch, with a chevron that turns, at `short`), and
// carry a badge at its end, where the badges of the rows under it end (a folded part of the
// room list: what waits in it). A heading of the level it is given, so that it takes its
// place in the page's outline. The look is in styles.css ("Section headers").

/** The level of a heading: below the page's or panel's own title. */
type Level = 2 | 3 | 4 | 5 | 6;

export function SectionHeader({
  title,
  count,
  level = 3,
  tone = "quiet",
  expanded = true,
  onFold,
  badge,
  atTop,
  id,
  className,
  "data-flip": flip,
}: {
  /** Its words; or more than words (a reaction, which may be a picture). */
  title: ReactNode;
  /** How many it heads, said after the title as "(n)". */
  count?: number;
  level?: Level;
  /** Quiet, as a list's parts have it, or the primary, as a group of settings has it. */
  tone?: "quiet" | "primary";
  /** With `onFold`: whether its part is open. */
  expanded?: boolean;
  /** Folds its part away and back: the header is then a button, which says whether it is open. */
  onFold?: () => void;
  badge?: ReactNode;
  /** The first thing in a dialog or a card, whose own padding (or title) stands above it already: without its own room above. */
  atTop?: boolean;
  id?: string;
  className?: string;
  /** Its key among what moves to new places in its list (`useListMotion`, motion.ts). */
  "data-flip"?: string;
}) {
  const Heading = `h${level}` as const;
  const words = count === undefined ? title : typeof title === "string" ? `${title} (${count})` : <>{title} ({count})</>;
  const classes = ["section-header", tone === "primary" && "primary", atTop && "at-top", onFold && "folds", className].filter(Boolean).join(" ");
  if (!onFold) {
    return (
      <Heading id={id} className={classes} data-flip={flip}>
        <span className="section-header-title">{words}</span>
        {badge}
      </Heading>
    );
  }
  const named = typeof title === "string" ? title : undefined;
  return (
    <Heading id={id} className={classes} data-flip={flip}>
      <button
        type="button"
        aria-expanded={expanded}
        title={named === undefined ? undefined : expanded ? t("Hide {title}", { title: named }) : t("Show {title}", { title: named })}
        onClick={onFold}
      >
        <Icon name="down" />
        <span className="section-header-title">{words}</span>
        {badge}
      </button>
    </Heading>
  );
}
