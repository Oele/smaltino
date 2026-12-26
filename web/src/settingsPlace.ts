import { useCallback, useEffect, useRef, useState } from "react";

/*
 * Where in the settings one is, kept in the page's address: `#settings` for the list of
 * subjects, `#settings/notifications` for a page of them. So the browser's Back leads from a page
 * to the list and from there out of the settings, a link leads straight to a page, and a reload
 * stays where one was. (A fragment, which never reaches the server; a link into Matrix is one
 * that begins with `#/`: outsideLink.ts.)
 *
 * The browser's history holds an entry for each step in the settings, with how many of them there
 * are (`settings`), so that closing them leads back past all of them, and whether the list was the
 * step before (`list`), so that the way back on a page is the browser's own then.
 */

/** The settings' subjects, by names of their own: each a page. As on Android and iOS, which have parental control too. */
export const SETTINGS_PAGES = ["account", "devices", "security", "notifications", "privacy", "conversations", "appearance", "language", "about"] as const;
export type SettingsPage = (typeof SETTINGS_PAGES)[number];

/** Where in the settings: the list of subjects, or a page of them; `sought`: at one setting of that page. */
export interface SettingsPlace {
  page?: SettingsPage;
  /** When pictures show, from the offer of that choice (MediaOffer.tsx). */
  sought?: "pictures";
}

/** What an entry of the browser's history says of the settings. */
interface Step {
  settings: number;
  list?: boolean;
}

/** The place an address's fragment stands for, if it is one in the settings; a page that is not there is the list. */
export function placeOf(fragment: string): SettingsPlace | undefined {
  const [settings, name, ...rest] = fragment.replace(/^#/, "").split("/");
  if (settings !== "settings" || rest.length > 0) return undefined;
  const page = SETTINGS_PAGES.find((one) => one === name);
  return page ? { page } : {};
}

const fragmentOf = (place: SettingsPlace) => (place.page ? `#settings/${place.page}` : "#settings");
const stepsHere = () => (history.state as Step | null)?.settings ?? 0;
const withoutFragment = () => location.pathname + location.search;

/** The way out of the settings that is under way: the browser goes back in its own time. */
let leaving: Promise<void> | undefined;

/** Takes the settings out of the address, and their steps out of the way back; settled once the browser is there. */
export function leaveSettings(): Promise<void> {
  if (leaving) return leaving;
  if (!placeOf(location.hash)) return Promise.resolve();
  const steps = stepsHere();
  if (steps === 0) {
    history.replaceState(null, "", withoutFragment());
    return Promise.resolve();
  }
  leaving = new Promise((done) => {
    // (Told by the browser; and not waited for without end, should there be nothing to go back to.)
    const arrived = () => {
      clearTimeout(late);
      removeEventListener("popstate", arrived);
      leaving = undefined;
      done();
    };
    const late = setTimeout(arrived, 1000);
    addEventListener("popstate", arrived);
  });
  history.go(-steps);
  return leaving;
}

const same = (one: SettingsPlace | undefined, other: SettingsPlace | undefined) => one === other || (one !== undefined && other !== undefined && one.page === other.page);

/**
 * The settings, open at a place or shut (`place` undefined), in step with the page's address.
 * `onLeft` is called where the browser's own way back led out of them.
 */
export function useSettings(onLeft: () => void) {
  const [place, setPlace] = useState<SettingsPlace | undefined>(() => placeOf(location.hash));
  const here = useRef(place);
  // How many steps in the settings the entry shown last had.
  const steps = useRef(0);
  const left = useRef(onLeft);
  left.current = onLeft;
  const show = useCallback((to: SettingsPlace | undefined) => {
    here.current = to;
    setPlace(to);
  }, []);
  useEffect(() => {
    // An address with a place in the settings that this app did not go to itself (the page was
    // opened with it, or it was given to this tab): with a step out of them under it.
    const settle = () => {
      const now = placeOf(location.hash);
      if (now && stepsHere() === 0) {
        if (steps.current === 0) {
          history.replaceState(null, "", withoutFragment());
          history.pushState({ settings: 1 } satisfies Step, "", fragmentOf(now));
        } else {
          history.replaceState({ settings: steps.current + 1 } satisfies Step, "", fragmentOf(now));
        }
      }
      steps.current = now ? stepsHere() : 0;
      return now;
    };
    settle();
    const moved = () => {
      const now = settle();
      // (Closed here, and the browser has caught up: what was opened since stays.)
      if (leaving) return;
      if (same(here.current, now)) return;
      const wasOpen = here.current !== undefined;
      show(now);
      if (wasOpen && !now) left.current();
    };
    addEventListener("popstate", moved);
    return () => removeEventListener("popstate", moved);
  }, [show]);

  /** Opens the settings at `to`, or goes there where they are open: a step the browser's Back undoes. */
  const open = useCallback(
    (to: SettingsPlace = {}) => {
      const before = here.current;
      show(to);
      const step = () => {
        // (Shut again, or gone further, before the browser had left them.)
        if (here.current !== to || (before && same(before, to))) return;
        const under = placeOf(location.hash) ? stepsHere() : 0;
        history.pushState({ settings: under + 1, list: before !== undefined && before.page === undefined } satisfies Step, "", fragmentOf(to));
        steps.current = under + 1;
      };
      if (leaving) void leaving.then(step);
      else step();
    },
    [show],
  );
  /** From a page to the list of subjects: the browser's own way back where that is the step before. */
  const toList = useCallback(() => {
    if ((history.state as Step | null)?.list) return history.back();
    show({});
    history.replaceState({ settings: Math.max(stepsHere(), 1) } satisfies Step, "", fragmentOf({}));
  }, [show]);
  const close = useCallback(() => {
    if (here.current === undefined) return;
    show(undefined);
    steps.current = 0;
    void leaveSettings();
  }, [show]);
  return { place, open, toList, close };
}
