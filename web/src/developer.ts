// Developer mode, as Element has its /devtools: read-only. With it on,
// a message's menu offers "View source" and a room's info "Developer tools" (Sources.tsx).
// Kept on this device, off unless switched on in the settings; the same on Android
// (ui/Sources.kt) and iOS (Sources.swift).

import { useSyncExternalStore } from "react";

const KEY = "smaltino.developer";
const listeners = new Set<() => void>();

/** Whether developer mode is switched on here. */
export function developerMode(): boolean {
  try {
    return localStorage.getItem(KEY) === "on";
  } catch {
    return false;
  }
}

export function chooseDeveloperMode(on: boolean): void {
  try {
    if (on) localStorage.setItem(KEY, "on");
    else localStorage.removeItem(KEY);
  } catch {
    // Not kept, then.
  }
  for (const listener of listeners) listener();
}

/** Whether developer mode is on, for a view that is drawn again when it is switched. */
export function useDeveloperMode(): boolean {
  return useSyncExternalStore((changed) => {
    listeners.add(changed);
    return () => listeners.delete(changed);
  }, developerMode);
}
