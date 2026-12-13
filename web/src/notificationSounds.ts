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

/** Restore the worker's copy after signing out removed the database. */
export function mirrorSounds(): Promise<void> {
  return keepNotificationSounds(silentKinds());
}

export async function chooseSilent(kind: SoundKind, quiet: boolean): Promise<void> {
  const kinds = (["message", "call"] as const).filter((key) => key === kind ? quiet : silent(key));
  if (kinds.length) localStorage.setItem(KEY, kinds.join(" "));
  else localStorage.removeItem(KEY);
  for (const listener of changes) listener();
  await mirrorSounds();
}
