import { Button } from "./Button";
import { t } from "./i18n";
import { Icon } from "./Icon";

/** The names of the core's errors for one of the account's own actions (`account_js_error`). */
export const NO_CONNECTION = "NoConnection";
export const REFUSED = "Refused";

/**
 * What went wrong, in words for the user, as it is to be shown in an ErrorText: the core's own,
 * except where one of the account's own actions (its password, deleting it, signing devices
 * out, its email addresses, its recovery) or joining a room did not reach the server, or the
 * server refused it, which the core tells apart by the error's name (`NoConnection`, `Refused`). Those are said in
 * the page's own plain words: never the core's, which name the request's address and the
 * system's words for a broken connection ("error sending request for url (…/account/deactivate):
 * … os error 54"), and which the core puts in the console. A refusal says what the server said
 * in its own words, where it said something. As Android's `errorWords` and iOS's `said`.
 */
export function errorWords(e: unknown): string {
  if (!(e instanceof Error)) return String(e);
  switch (e.name) {
    case NO_CONNECTION:
      return t("Smaltino could not reach your server. Try again.");
    case REFUSED:
      return e.message ? t("Your server refused this. It said: {words}", { words: e.message }) : t("Your server refused this.");
    default:
      return e.message;
  }
}

/*
 * What went wrong (design step 7), in Material's error role, heard by a screen reader as it
 * appears: assertively where the user just pressed what failed, politely otherwise. The same
 * thing as Android's ErrorText and ErrorView (ui/States.kt) and iOS's States.swift.
 *
 * - `field`: under the field it is about (two passwords that differ, a wrong code), in
 *   Material's supporting text (body-small), starting where the field's words start. `id` is
 *   for the field's `aria-describedby`; the field says `aria-invalid` itself.
 * - `block`: in a dialog, a sheet, a form, a page or a banner, about what the user just did or
 *   a part that could not be had, in body-medium. `onRetry` puts "Try again" (a text button)
 *   after the words, for a part that could not be loaded.
 *
 * A whole view that could not be had is an ErrorView; a problem with a whole list or
 * conversation that stays usable is a Banner of the error tone.
 */
export function ErrorText({
  text,
  kind = "block",
  assertive = false,
  id,
  onRetry,
  className,
}: {
  text: string;
  kind?: "field" | "block";
  /** Whether the user just pressed what failed: then it interrupts. */
  assertive?: boolean;
  id?: string;
  onRetry?: () => void;
  /** Where it stands, as the place needs it (`outset`, the side of a list's rows). */
  className?: string;
}) {
  const said = (
    <p id={id} className={["error-text", kind === "field" ? "field" : "", onRetry ? "" : (className ?? "")].filter(Boolean).join(" ")} role={assertive ? "alert" : "status"}>
      {text}
    </p>
  );
  if (!onRetry) return said;
  return (
    <div className={className ? `error-text-retry ${className}` : "error-text-retry"}>
      {said}
      <Button kind="text" onClick={onRetry}>
        {t("Try again")}
      </Button>
    </div>
  );
}

/**
 * A whole view that could not be had (a conversation that does not open, the QR code): an
 * EmptyState's page with a drawing in the error colour, `title`, the `reason` in two lines (the
 * whole of it in the page for a screen reader), and "Try again", outlined: a failure is not
 * the view's main action. `heading`: the title as the page's heading, where the view is all
 * the page has (the app that could not go on); `words`: what to do, before the reason, not cut
 * short; `retryLabel`: other words for "Try again" ("Load again").
 */
export function ErrorView({
  title,
  reason,
  onRetry,
  assertive = false,
  heading = false,
  words,
  retryLabel,
}: {
  title: string;
  reason?: string;
  onRetry?: () => void;
  assertive?: boolean;
  heading?: boolean;
  words?: string;
  retryLabel?: string;
}) {
  return (
    <div className="empty-state page error-view" role={assertive ? "alert" : "status"}>
      <span className="empty-state-icon" aria-hidden="true">
        <Icon name="warning" />
      </span>
      {heading ? <h1 className="empty-state-title">{title}</h1> : <p className="empty-state-title">{title}</p>}
      {words && <p className="empty-state-words">{words}</p>}
      {reason && (
        <p className="empty-state-words reason" title={reason}>
          {reason}
        </p>
      )}
      {onRetry && (
        <Button kind="outlined" onClick={onRetry}>
          {retryLabel ?? t("Try again")}
        </Button>
      )}
    </div>
  );
}
