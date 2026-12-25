// One tab at a time.
//
// The session's keys, room state and message cache live in IndexedDB databases that the
// core reads and writes all the time. Two tabs on them at once would overwrite each
// other's state, so a tab uses the session only while it holds a browser lock; a second
// tab says so and offers to take over, at which the first one lets go by reloading.

import { loadAnew } from "./sendOrder";

const LOCK = "smaltino.tab";
const CHANNEL = "smaltino.tab";
/** Set in a tab that gave way, so that its reload does not grab the session straight back. */
const GAVE_WAY = "smaltino.gave-way";

function hold(lock: Lock | null, held: (holding: boolean) => void): Promise<void> | undefined {
  if (!lock) {
    held(false);
    return undefined;
  }
  // From now on another tab may ask for the session. Giving way means reloading: that
  // stops everything the core has running, and the lock goes with the page.
  new BroadcastChannel(CHANNEL).onmessage = (event) => {
    if (event.data !== "release") return;
    sessionStorage.setItem(GAVE_WAY, "1");
    loadAnew();
  };
  held(true);
  // The lock is held for as long as this promise stays pending: until the page goes away.
  return new Promise(() => {});
}

/** Whether this tab may use the session: true unless another tab has it. */
export function claimTab(): Promise<boolean> {
  // Browsers without the Web Locks API get no protection, and no obstacle either.
  if (!("locks" in navigator)) return Promise.resolve(true);
  if (sessionStorage.getItem(GAVE_WAY)) return Promise.resolve(false);
  return new Promise((resolve) => {
    void navigator.locks.request(LOCK, { ifAvailable: true }, (lock) => hold(lock, resolve));
  });
}

/** Asks the tab that has the session to give way, and resolves once this tab has it. */
export function takeOverTab(): Promise<void> {
  sessionStorage.removeItem(GAVE_WAY);
  new BroadcastChannel(CHANNEL).postMessage("release");
  return new Promise((resolve) => {
    void navigator.locks.request(LOCK, (lock) => hold(lock, () => resolve()));
  });
}
