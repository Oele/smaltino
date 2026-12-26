import type { PictureForPack } from "./core";
import { errorWords } from "./ErrorText";
import { t } from "./i18n";
import { readForPack } from "./media";

/** Of how many pictures it is said why they did not go into a pack. */
const REASONS = 3;

/**
 * Puts the pictures chosen into a pack, one after the other (`put`), each named after its file.
 * One that cannot go into a pack does not keep the others out. Resolves to what is to be said
 * at the end: nothing where all are in, which shows; else how many are, and why another is not.
 */
export async function putPictures(files: File[], put: (picture: PictureForPack) => Promise<unknown>): Promise<string | undefined> {
  const problems: string[] = [];
  let added = 0;
  for (const file of files) {
    try {
      // Named after the file, without what follows its last dot.
      await put({ name: file.name.replace(/\.[^.]*$/, "") || file.name, file: file.name, bytes: await readForPack(file) });
      added += 1;
    } catch (e) {
      problems.push(errorWords(e));
      // Anything else (no connection, no longer allowed) is as wrong for the next.
      if (!(e instanceof Error && e.name === "PictureRefused")) break;
    }
  }
  if (files.length === 1 || problems.length === 0) return problems[0];
  const count = t("Pictures added: {n} of {all}.", { n: added, all: files.length });
  return [count, ...problems.slice(0, REASONS), problems.length > REASONS && "…"].filter(Boolean).join(" ");
}
