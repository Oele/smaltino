import type { ButtonHTMLAttributes, ReactNode } from "react";
import { Icon, type IconName } from "./Icon";

/**
 * The design system's buttons, Material 3's, each for its own kind of action (as Android's
 * ui/Buttons.kt and iOS's button styles):
 *
 * - `filled`: the one thing a view, or a row of a list, is for (Join, Accept, Create room).
 *   Never among a dialog's answers.
 * - `tonal`: a pill over the content, on the secondary container (Jump to first unread).
 * - `outlined`: what matters beside or below the main thing, or a page's action that is not
 *   why the user is there (Verify, Send this place, Sign out).
 * - `text`: the way out (Cancel, Not now, Decline), every answer of a dialog, small actions in
 *   rows, cards and bars, and the ways to more. With `danger`, in the error colour, for what
 *   cannot be had back, takes from others or tells on someone: a danger action is red words,
 *   never a red button.
 *
 * All are 40 high and fully round, with Material's label-large; `icon` puts a drawing of 18
 * before the words. A button that is a drawing alone is an IconButton (Icon.tsx).
 */
export function Button({
  kind,
  danger,
  icon,
  className,
  type = "button",
  children,
  ...button
}: ({ kind: "filled" | "tonal" | "outlined"; danger?: never } | { kind: "text"; danger?: boolean }) & {
  icon?: IconName;
  children: ReactNode;
} & ButtonHTMLAttributes<HTMLButtonElement>) {
  const classes = [KINDS[kind], danger && "danger", icon && "with-icon", className].filter(Boolean).join(" ");
  return (
    // (A plain button unless it is said to send its form: one in a form sent it by default.)
    <button type={type} {...button} className={classes}>
      {icon && <Icon name={icon} />}
      {children}
    </button>
  );
}

/** Each kind's class in styles.css ("link" is the text button's, from before it had a name). */
const KINDS = { filled: "filled", tonal: "tonal", outlined: "outlined", text: "link" } as const;
