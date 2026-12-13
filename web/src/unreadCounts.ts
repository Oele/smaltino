import { useSyncExternalStore } from "react";

// A choice for this browser, shared by every list and account. Keep it in memory
// too, so no room row needs to read storage as the list changes.
const KEY = "smaltino.unread-counts";
const listeners = new Set<() => void>();

function read(): boolean {
  try {
    return localStorage.getItem(KEY) !== "off";
  } catch {
    return true;
  }
}

let counts = read();

function show(on: boolean) {
  counts = on;
  for (const listener of listeners) listener();
}

window.addEventListener("storage", (event) => {
  if (event.key === KEY || event.key === null) show(read());
});

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export function useUnreadCounts(): boolean {
  return useSyncExternalStore(subscribe, () => counts);
}

export function chooseUnreadCounts(on: boolean) {
  try {
    if (on) localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, "off");
  } catch {
    // When storage is unavailable, the choice holds for this page.
  }
  show(on);
}
