/*
 * A link into Matrix that the page was opened with, from outside the app: the web app's own
 * address for a room, a message or a person. Its fragment is as matrix.to's
 * (`#/#pottery:example.org`, `#/!room:example.org/$event?via=example.org`,
 * `#/@ada:example.org`, the identifier percent-encoded or not), which makes any matrix.to
 * link one of this app by putting its address in front of the `#`; the project's link page
 * (deploy/sign-in-links) does that for "Open in the web app". Or a `matrix:` URI the
 * browser hands over (`#/matrix%3Ar%2Fpottery%3Aexample.org`), once it may open those here
 * (`openMatrixLinksHere`). As on Android and iOS, which take the same links from other apps.
 *
 * It is taken out of the address at once, which is the app's own again, and kept for this
 * tab (sessionStorage) until it is followed: through the sign-in, if there is one first, and
 * a reload. A fragment never reaches the server the page comes from.
 */

/** Where the link waits in this tab's storage. */
const KEY = "smaltino.outside-link";

/** Where matrix.to's links begin: the core reads those (crates/smaltino-core/src/links.rs). */
const MATRIX_TO = "https://matrix.to/#/";

/** The link an address's fragment (`#/…`) stands for, if it stands for one. */
export function linkOf(fragment: string): string | undefined {
  if (!fragment.startsWith("#/") || fragment.length <= 2) return undefined;
  const rest = fragment.slice(2);
  try {
    const whole = decodeURIComponent(rest);
    if (whole.startsWith("matrix:")) return whole;
  } catch {
    // Not percent-encoded as a whole: matrix.to's form, whatever is in it.
  }
  return MATRIX_TO + rest;
}

/** Takes the link out of the page's address, if it has one, and keeps it. */
function take(): boolean {
  const link = linkOf(location.hash);
  if (!link) return false;
  try {
    sessionStorage.setItem(KEY, link);
  } catch {
    // Without storage it is not followed: the app opens as it would without it.
    return false;
  }
  history.replaceState(history.state, "", location.pathname + location.search);
  return true;
}

take();

/** The link that waits to be followed, if one does; it is followed once (`followed`). */
export function waitingLink(): string | undefined {
  try {
    return sessionStorage.getItem(KEY) ?? undefined;
  } catch {
    return undefined;
  }
}

/** The waiting link was followed: it is not followed again. */
export function followed(): void {
  try {
    sessionStorage.removeItem(KEY);
  } catch {
    // Nothing was kept.
  }
}

/**
 * Calls `heard` when such a link comes while the page is open (the app's own address with
 * another fragment, given to this tab); the result stops that.
 */
export function onOutsideLink(heard: () => void): () => void {
  const changed = () => {
    if (take()) heard();
  };
  addEventListener("hashchange", changed);
  return () => removeEventListener("hashchange", changed);
}

/** Whether this browser can be asked to open `matrix:` links with the app. */
export function canOpenMatrixLinks(): boolean {
  return typeof navigator.registerProtocolHandler === "function";
}

/**
 * Asks the browser to open `matrix:` links with the app, at its own address with the link
 * in the fragment (above). The HTML standard lets a site ask for `matrix:`; the browser asks
 * the user, or does nothing where they said no before. False where it refused outright.
 */
export function openMatrixLinksHere(): boolean {
  try {
    navigator.registerProtocolHandler("matrix", `${location.origin}/#/%s`);
    return true;
  } catch (e) {
    console.warn("the browser refused to open matrix: links here:", e);
    return false;
  }
}
