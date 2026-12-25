// The app in the user's language. Every text is written in English where it is used and
// looked up here by that wording: `t("Leave")`, or with what varies in braces,
// `t("{n} replies", { n })`. A language that has no word for a text shows the English.
//
// The tables are in src/i18n, one file for each language, and are the Android app's too
// (android/app/build.gradle.kts takes that folder among its assets). scripts/check-i18n.py
// fails the check when a text that is used has no translation.

import { createElement, type ReactNode } from "react";
import es from "./i18n/es.json";
import nl from "./i18n/nl.json";
import { loadAnew } from "./sendOrder";

export type Language = "en" | "nl" | "es";

/** The languages there are, each by its own name. */
export const LANGUAGES: [Language, string][] = [
  ["en", "English"],
  ["nl", "Nederlands"],
  ["es", "Español"],
];

const TABLES: Record<string, Record<string, string>> = { nl, es };
const KEY = "smaltino.language";

/** The language the user chose here, if they chose one. */
export function chosenLanguage(): Language | undefined {
  try {
    const kept = localStorage.getItem(KEY);
    return LANGUAGES.some(([code]) => code === kept) ? (kept as Language) : undefined;
  } catch {
    return undefined;
  }
}

/** The first of the browser's languages that the app speaks; English if none. */
function browserLanguage(): Language {
  for (const wanted of navigator.languages ?? [navigator.language]) {
    const code = wanted.toLowerCase().split("-")[0];
    if (LANGUAGES.some(([known]) => known === code)) return code as Language;
  }
  return "en";
}

/** The language the app speaks now: decided when the page loads. */
export const language: Language = chosenLanguage() ?? browserLanguage();

/**
 * What dates and times are said in: the language the app speaks, in the kind of it the
 * browser's user reads where the browser says (British or American, say). Not simply the
 * browser's own: that can be English in a browser whose user reads Dutch first, and the
 * page then spoke Dutch with English dates in it.
 */
export const locale: string =
  (navigator.languages ?? [navigator.language]).find((wanted) => wanted.toLowerCase().split("-")[0] === language) ?? language;

/**
 * Chooses a language, or with none goes back to the browser's. The page is loaded again:
 * every text on it was written in the language it was loaded in.
 */
export function chooseLanguage(wanted: Language | undefined) {
  try {
    if (wanted) localStorage.setItem(KEY, wanted);
    else localStorage.removeItem(KEY);
  } catch {
    // Without storage the choice cannot be kept, and the page would come back as it was.
    return;
  }
  loadAnew();
}

/**
 * What could turn the words around it: a letter of a language written from right to left,
 * or one of the characters that tell text which way to run.
 */
const TURNS = /[\u0590-\u08FF\uFB1D-\uFDFF\uFE70-\uFEFF\u061C\u200E\u200F\u202A-\u202E\u2066-\u2069\u{10800}-\u{10FFF}\u{1E800}-\u{1EFFF}]/u;

/**
 * A value put into a sentence (a name, a file's name), kept apart from the sentence's own
 * words where it could turn them around: between FSI and PDI, which isolate it. A name in
 * Hebrew before "joined the room" otherwise made the whole line run right to left, and an
 * override left open in a name reversed the words after it. A value that could not do that
 * is left as it is: all of the app's languages run left to right.
 */
export function isolated(value: string | number): string {
  return typeof value === "string" && TURNS.test(value) ? `\u2068${value}\u2069` : String(value);
}

/**
 * The table of the language the page speaks, by English wording; empty for English. For the
 * core, which says some things itself (why something could not be done) and looks them up
 * in it (crates/smaltino-core/src/words.rs).
 */
export function spokenWords(): Record<string, string> {
  return TABLES[language] ?? {};
}

/** A text in the user's language, with `{name}` in it replaced by `values.name` (isolated). */
export function t(text: string, values?: Record<string, string | number>): string {
  const found = TABLES[language]?.[text] ?? text;
  // In one pass: a name that holds "{room}" stays as it is.
  return values ? found.replace(/\{(\w+)\}/g, (whole, name: string) => (Object.hasOwn(values, name) ? isolated(values[name]!) : whole)) : found;
}

/**
 * As `t`, for a text with something in it that is more than words: a name in bold, a
 * link. What stands for `{name}` is put where the language has it.
 */
export function tx(text: string, parts: Record<string, ReactNode>): ReactNode[] {
  const found = TABLES[language]?.[text] ?? text;
  return found.split(/(\{\w+\})/).map((piece, n) => {
    const name = /^\{(\w+)\}$/.exec(piece)?.[1];
    // (Each part in a <bdi>, HTML's isolate: see `isolated`.)
    return name !== undefined && Object.hasOwn(parts, name) ? createElement("bdi", { key: n }, parts[name]) : piece;
  });
}
