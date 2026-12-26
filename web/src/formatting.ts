// The formatting bar over the box: Markdown marks put around what is selected (or at the
// caret), which the core makes into formatting when the message goes. A mark already around
// the selection is taken away again. As on Android (Formatting.kt), mark for mark. Markdown
// has none for underlining: that is the element Matrix has for it, which the core leaves out
// of the message's plain text (underline.rs). Nor for hiding something (a spoiler): how that is
// written the core says (`hideSelected`, hide_selected.rs), which can tell whether it is hidden.

import type { MarkedText } from "./core/generated/MarkedText";

/** What the bar offers besides hiding something. */
export type Mark = "bold" | "italic" | "underline" | "strike" | "code" | "link" | "quote" | "bullets" | "numbers";

/** The marks put around words. */
const AROUND: Partial<Record<Mark, string | [string, string]>> = { bold: "**", italic: "_", underline: ["<u>", "</u>"], strike: "~~", code: "`" };

/** The marks put before each line. */
const BEFORE: Partial<Record<Mark, (line: number) => string>> = { quote: () => "> ", bullets: () => "- ", numbers: (n) => `${n + 1}. ` };

/** `text` with `mark` applied to what lies between `start` and `end`. */
export function marked(text: string, start: number, end: number, mark: Mark): MarkedText {
  const around = AROUND[mark];
  if (around !== undefined) {
    // Code over several lines is a block of its own.
    const fence = mark === "code" && text.slice(start, end).includes("\n");
    const [before, after] = typeof around === "string" ? [around, around] : around;
    const open = fence ? "```\n" : before;
    const close = fence ? "\n```" : after;
    if (text.slice(start - open.length, start) === open && text.slice(end, end + close.length) === close) {
      return { text: text.slice(0, start - open.length) + text.slice(start, end) + text.slice(end + close.length), start: start - open.length, end: end - open.length };
    }
    return { text: text.slice(0, start) + open + text.slice(start, end) + close + text.slice(end), start: start + open.length, end: end + open.length };
  }
  if (mark === "link") {
    // The words as the link's, and the address to be typed: selected, to type over.
    const words = text.slice(start, end);
    const address = "https://";
    const before = `${text.slice(0, start)}[${words}](`;
    return { text: `${before}${address})${text.slice(end)}`, start: before.length, end: before.length + address.length };
  }
  const before = BEFORE[mark]!;
  const from = text.lastIndexOf("\n", start - 1) + 1;
  const toBreak = text.indexOf("\n", end);
  const to = toBreak < 0 ? text.length : toBreak;
  const lines = text.slice(from, to).split("\n");
  const pattern = mark === "numbers" ? /^\d+\. / : new RegExp(`^${before(0).replace(/[.*+?^${}()|[\]\\-]/g, "\\$&")}`);
  const all = lines.every((line) => pattern.test(line));
  const changed = lines.map((line, n) => (all ? line.replace(pattern, "") : before(n) + line)).join("\n");
  return { text: text.slice(0, from) + changed + text.slice(to), start: from, end: from + changed.length };
}
