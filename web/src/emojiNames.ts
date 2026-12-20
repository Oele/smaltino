// The emoji's names in the app's language, and the words a search in the picker finds them
// by: from Unicode's CLDR (scripts/make-emoji-names.py, src/emoji-names), in English from
// Unicode's emoji-test.txt as the list itself (emoji-data.ts). Each language's table is
// fetched only where the app speaks it, and only once something asks for an emoji's name.
// As on Android (Emoji.kt) and iOS (EmojiPicker.swift).

import { language } from "./i18n";
import type { EmojiGroup } from "./emoji-data";

/** The tables of names and words, each its own part of the app, fetched where it is spoken. */
const TABLES: Record<string, () => Promise<{ default: string }>> = {
  en: () => import("./emoji-names/en"),
  nl: () => import("./emoji-names/nl"),
  es: () => import("./emoji-names/es"),
};

/** The five skin tones, U+1F3FB to U+1F3FF. */
const TONE = /[\u{1F3FB}-\u{1F3FF}]/u;

/** An emoji with and without its variation selector is the same emoji. */
export const plain = (emoji: string) => emoji.replaceAll("\uFE0F", "");

/** Words as a search compares them: in small letters, without accents ("corazón" is found by "corazon"). */
export const folded = (words: string) => words.toLowerCase().normalize("NFD").replace(/\p{M}/gu, "");

/** What is known of the emoji in the app's language. */
export type EmojiWords = {
  /** An emoji's name in the app's language (Unicode's English where it has none); one in a skin tone by its emoji's and its tone's. */
  name: (emoji: string) => string | undefined;
  /** Whether each of the words sought (`folded`) is part of the emoji's name or of a word it is known by, in the app's language or in English. */
  found: (emoji: string, words: string[]) => boolean;
};

/** Lines of `emoji<TAB>name<TAB>words|words`, by the emoji without variation selectors. */
function read(table: string): Map<string, [name: string, words: string]> {
  const read = new Map<string, [string, string]>();
  for (const line of table.split("\n")) {
    const [emoji, name = "", words = ""] = line.split("\t");
    if (emoji) read.set(plain(emoji), [name, words]);
  }
  return read;
}

let reading: Promise<EmojiWords> | undefined;

/** The emoji's names and words in the app's language, read once. */
export function emojiWords(): Promise<EmojiWords> {
  reading ??= Promise.all([
    import("./emoji-data"),
    TABLES.en!(),
    language === "en" ? undefined : TABLES[language]?.(),
  ]).then(([data, english, own]) => words(data.EMOJI, english.default, own?.default));
  return reading;
}

/** What `emojiWords` gives, from the list (with Unicode's English names) and the tables. */
export function words(groups: EmojiGroup[], englishTable: string, ownTable?: string): EmojiWords {
  const english = read(englishTable);
  const own = ownTable === undefined ? undefined : read(ownTable);
  const names = new Map<string, string>();
  const sought = new Map<string, string>();
  for (const group of groups) {
    for (const [emoji, unicodeName] of group.emoji) {
      const key = plain(emoji);
      const [ownName, ownWords] = own?.get(key) ?? ["", ""];
      const [, englishWords] = english.get(key) ?? ["", ""];
      names.set(key, ownName || unicodeName);
      sought.set(key, folded([ownName, ownWords, unicodeName, englishWords].join("\n")));
    }
  }
  // The tones, by their names in the app's language (English's in its own table).
  for (const [key, [name]] of english) if (TONE.test(key)) names.set(key, own?.get(key)?.[0] || name);
  const name = (emoji: string): string | undefined => {
    const key = plain(emoji);
    const known = names.get(key);
    if (known !== undefined || !TONE.test(key)) return known;
    // In a skin tone (or two, as people holding hands): as CLDR names those, "thumbs up:
    // medium skin tone".
    const tones = [...key].filter((c) => TONE.test(c));
    const bare = names.get([...key].filter((c) => !TONE.test(c)).join(""));
    return bare && `${bare}: ${tones.map((tone) => names.get(tone) ?? tone).join(", ")}`;
  };
  return {
    name,
    found: (emoji, wanted) => {
      const haystack = sought.get(plain(emoji));
      return haystack !== undefined && wanted.every((word) => haystack.includes(word));
    },
  };
}
