// How the app looks. Light or dark: as the browser (or the system under it) is set, or always
// the one, chosen in the settings, kept in this browser. And the theme:
// smaltino's own with one of its accents, or a known colour scheme (the design lead,
// 2026-11-28), kept with the account so that every device of it shows the same (the core's
// theme choice); kept in this browser too, to start in it before the account is there.
//
// On the page: data-theme on <html> says light or dark where it is not as the browser is
// (theme.css and styles.css heed it), data-black black, data-palette a known scheme and
// data-accent another of smaltino's accents (theme.css). A scheme that comes in dark only is
// dark whatever was chosen, and only smaltino's own has black. The Android app and the iOS
// app have the same choices (Appearance in ui/Theme.kt, Look in Looks.swift).

import { THEMES } from "./themes";

export type Appearance = "system" | "light" | "dark" | "black";

/** The theme: a known scheme, or smaltino's own with one of its accents. */
export interface Theme {
  theme: string;
  accent: string;
}

const KEY = "smaltino.appearance";
const THEME_KEY = "smaltino.theme";
const SMALTINO: Theme = { theme: "smaltino", accent: "gold" };

/** What was chosen: as the browser has it, unless light or dark was. */
export function chosenAppearance(): Appearance {
  try {
    const kept = localStorage.getItem(KEY);
    if (kept === "light" || kept === "dark" || kept === "black") return kept;
  } catch {
    // Without storage, as the browser has it.
  }
  return "system";
}

/** The theme this page is in: the account's as it was last heard of here, else smaltino's own. */
export function chosenTheme(): Theme {
  try {
    const kept = JSON.parse(localStorage.getItem(THEME_KEY) ?? "null");
    if (typeof kept?.theme === "string" && typeof kept?.accent === "string") return { theme: kept.theme, accent: kept.accent };
  } catch {
    // Without storage, or with something else in it: smaltino's own.
  }
  return SMALTINO;
}

/** Whether a theme comes in dark only (one not known is smaltino's own, which does not). */
export function darkOnly(theme: string): boolean {
  return THEMES.find((offered) => offered.id === theme)?.light === false;
}

let appearance: Appearance = "system";
let theme: Theme = SMALTINO;
const watchers = new Set<() => void>();

function put() {
  const root = document.documentElement;
  const known = THEMES.some((offered) => offered.id === theme.theme && offered.id !== "smaltino");
  // Black is smaltino's: dark, with surfaces of pure black (for screens that light no black
  // pixel). A known scheme is dark in its place.
  const shown = known && darkOnly(theme.theme) ? "dark" : known && appearance === "black" ? "dark" : appearance;
  if (shown === "system") delete root.dataset.theme;
  else root.dataset.theme = shown === "black" ? "dark" : shown;
  if (shown === "black") root.dataset.black = "";
  else delete root.dataset.black;
  if (known) root.dataset.palette = theme.theme;
  else delete root.dataset.palette;
  if (!known && theme.accent !== "gold") root.dataset.accent = theme.accent;
  else delete root.dataset.accent;
  for (const watcher of watchers) watcher();
}

/** Puts the chosen appearance and theme to use on this page. */
export function applyAppearance(): void {
  appearance = chosenAppearance();
  theme = chosenTheme();
  put();
}

/** Chooses light, dark, black, or as the browser has it; keeps the choice, and puts it to use at once. */
export function chooseAppearance(chosen: Appearance): void {
  try {
    if (chosen === "system") localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, chosen);
  } catch {
    // Not kept, then: it holds for this page.
  }
  appearance = chosen;
  put();
}

/** Puts the account's theme to use at once (chosen here, or heard of from another device), and keeps it here for the next start. */
export function showTheme(chosen: Theme): void {
  try {
    localStorage.setItem(THEME_KEY, JSON.stringify({ theme: chosen.theme, accent: chosen.accent }));
  } catch {
    // Not kept, then: it holds for this page.
  }
  theme = { theme: chosen.theme, accent: chosen.accent };
  put();
}

/** The theme on the page now. */
export function shownTheme(): Theme {
  return theme;
}

/** Calls `watcher` whenever the theme or the appearance changes; returns how to stop. */
export function watchLook(watcher: () => void): () => void {
  watchers.add(watcher);
  return () => watchers.delete(watcher);
}
