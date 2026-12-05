// The emoji picked, as this browser keeps them itself: a list for each account by itself (by
// its Matrix ID), so that another account signed in here does not start from this one's.
// Each is the account's list as last read here, with what was picked here since put first:
// it stands in for the account's until that is read, a moment after what offers them opens,
// and where the account has none (EmojiPicker.tsx). Signing an account out removes its list.

const PREFIX = "smaltino.emoji-recent.";
const AT_MOST = 24;

/**
 * Where this browser once kept one list for every account. Whose it was is not known, so it
 * goes the first time a list is asked for.
 */
const DEVICE_WIDE = "smaltino.emoji-recent";
let deviceWideGone = false;

function storage(): Storage {
  if (!deviceWideGone) {
    deviceWideGone = true;
    localStorage.removeItem(DEVICE_WIDE);
  }
  return localStorage;
}

/** This browser's own list of the emoji picked by the account `userId`; without one, none. */
export function ownList(userId: string | undefined): string[] {
  if (!userId) return [];
  try {
    const kept: unknown = JSON.parse(storage().getItem(PREFIX + userId) ?? "[]");
    return Array.isArray(kept) ? kept.filter((e): e is string => typeof e === "string").slice(0, AT_MOST) : [];
  } catch {
    return [];
  }
}

/** Makes `emoji` this browser's own list for the account `userId`. */
export function keepOwnList(userId: string | undefined, emoji: string[]) {
  if (!userId) return;
  try {
    storage().setItem(PREFIX + userId, JSON.stringify(emoji.slice(0, AT_MOST)));
  } catch {
    // Without storage there is nothing kept here, which is all that is lost.
  }
}

/** Forgets this browser's own list for the account `userId`, which signed out. */
export function forgetOwnList(userId: string) {
  try {
    storage().removeItem(PREFIX + userId);
  } catch {
    // Nothing was kept.
  }
}
