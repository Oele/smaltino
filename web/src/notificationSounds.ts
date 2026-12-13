import { useSyncExternalStore } from "react";
import { keepNotificationSounds } from "./core/kept";

// Like notification previews, these choices belong to the browser. The service worker
// reads the same two flags together from IndexedDB, even with no tab open (public/sw.js).
export type SoundKind = "message" | "call";
const KEY = "smaltino.silent";
const changes = new Set<() => void>();

function silentKinds(): string {
  try {
    return localStorage.getItem(KEY) ?? "";
  } catch {
    return "";
  }
}

export function silent(kind: SoundKind): boolean {
  return silentKinds().split(" ").includes(kind);
}

function subscribe(listener: () => void) {
  changes.add(listener);
  window.addEventListener("storage", listener);
  return () => {
    changes.delete(listener);
    window.removeEventListener("storage", listener);
  };
}

export function useSilent(kind: SoundKind): boolean {
  return useSyncExternalStore(subscribe, () => silent(kind));
}

// A push registration can refresh the worker's copy at the same time as a choice.
// Read the two flags only when our turn comes, after any earlier rollback.
let saving = Promise.resolve();
function inTurn(write: () => Promise<void>): Promise<void> {
  const result = saving.then(write);
  saving = result.catch(() => {});
  return result;
}

/** Restore the worker's copy after signing out removed the database. */
export function mirrorSounds(): Promise<void> {
  return inTurn(() => keepNotificationSounds(localStorage.getItem(KEY) ?? ""));
}

function store(value: string | null) {
  if (value === null) localStorage.removeItem(KEY);
  else localStorage.setItem(KEY, value);
}

export function chooseSilent(kind: SoundKind, quiet: boolean): Promise<void> {
  return inTurn(async () => {
    const previous = localStorage.getItem(KEY);
    const chosen = new Set(previous?.split(" "));
    if (quiet) chosen.add(kind);
    else chosen.delete(kind);
    const next = ["message", "call"].filter((key) => chosen.has(key)).join(" ");
    store(next || null);
    try {
      await keepNotificationSounds(next);
    } catch (error) {
      store(previous);
      throw error;
    } finally {
      for (const listener of changes) listener();
    }
  });
}
