// The project's addresses, as About gives them (Security.tsx), and as Android's
// ui/CommunityRules.kt and iOS's CommunityRules.swift have them.
//
// The community rules are linked, not asked for: the web app shows the rooms right after the
// sign-in. Only the store builds (iOS, Android's Google Play build) have each account agree
// to them once, in the app, as the stores require of an app where people write to each other.

/** The community rules in full, on the project's site. */
export const RULES_PAGE = "https://smaltino.org/terms/";
/** Help with the app, on the project's site. */
export const HELP_PAGE = "https://smaltino.org/help/";
/** Where to write to the project. */
export const CONTACT_ADDRESS = "hello@smaltino.org";

/** The public app invitation contains no information about the sender or their conversations. */
export const APP_LINK = "https://smaltino.org/";

export const shareApp = (signal: AbortSignal) => shareLink(APP_LINK, signal);

/** Open the native sheet during the click. Cancellation leaves the clipboard alone. */
export async function shareLink(url: string, signal: AbortSignal): Promise<"copied" | "failed" | undefined> {
  if (signal.aborted) return;
  const data = { url };
  try {
    if (typeof navigator.share === "function" && (!navigator.canShare || navigator.canShare(data))) {
      await navigator.share(data);
      return;
    }
  } catch (e) {
    if (e && typeof e === "object" && "name" in e && e.name === "AbortError") return;
  }
  if (signal.aborted) return;
  try {
    await navigator.clipboard.writeText(url);
    return "copied";
  } catch {
    return "failed";
  }
}
