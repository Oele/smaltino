/**
 * Copies words that are still to come, such as a link that the core makes, from a click.
 *
 * Safari lets a page write to the clipboard only while it handles the click itself, not once
 * the core's worker has answered: `writeText` then fails. The clipboard is handed a promise
 * of the words at once instead, which it waits for (`ClipboardItem`, as WebKit asks pages to
 * do this). Where that is not taken, the words are copied once they are there, as before.
 * When the words do not come, what went wrong with them is what this fails with.
 */
export async function copyWhenReady(words: Promise<string>): Promise<void> {
  if (typeof ClipboardItem === "function" && typeof navigator.clipboard?.write === "function") {
    try {
      const blob = words.then((text) => new Blob([text], { type: "text/plain" }));
      // (Its failing is answered below, also where the clipboard never took it.)
      blob.catch(() => undefined);
      await navigator.clipboard.write([new ClipboardItem({ "text/plain": blob })]);
      return;
    } catch {
      // (Tried again below: as other browsers take it, or to say why the words did not come.)
    }
  }
  await navigator.clipboard.writeText(await words);
}
