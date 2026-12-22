// SVG drawings, shown as pictures made of dots.
//
// An SVG drawing is a document: it can hold scripts and name files elsewhere to be fetched. A
// browser runs and fetches none of that for a drawing shown as an image (an <img>, or a canvas
// drawn from one), but does for one opened as a page of its own, which a `blob:` address of
// its bytes becomes in a tab of its own ("Open image in new tab"): as a page of this site. So
// a drawing is never given an address that anything shows (media.ts gives its bytes no type a
// browser shows): it is drawn here, from an address of its own that lives only while it is
// drawn, onto a canvas, and what is shown and kept is the PNG that comes of that. Never its
// markup in the page, nor an <object> or <iframe> of it.
//
// A drawing sent from here goes with such a PNG as its small version (media.ts, `readFile`):
// servers make none of SVG (Synapse and Asaroton refuse to), and other apps show that one. One
// that came without (from another app, or from before) is drawn here when it is shown.
//
// Its size is read from its first element (`svgSize`) as on Android (Svg.kt) and iOS
// (Svg.swift): the width and height it gives in pixels or in lengths that are pixels (pt,
// pc, in, cm, mm); one of them with its viewBox's shape; neither, its viewBox's shape at
// UNSIZED_SIDE on its longer side; no viewBox either, a square of UNSIZED_SIDE.

import type { Thumbnail } from "./core";

export const SVG = "image/svg+xml";

/** Whether `mime` names an SVG drawing. */
export function isSvg(mime?: string | null): boolean {
  return (mime ?? "").split(";")[0]!.trim().toLowerCase() === SVG;
}

/** The longer side, in pixels, of a drawing that does not say how large it is. */
const UNSIZED_SIDE = 512;

/** The most a side is said to be, in pixels: what a drawing says beyond that is no size. */
const LARGEST_SIDE = 2_147_483_647;

/** A side in whole pixels, from 1 to `LARGEST_SIDE`. */
function sideOf(pixels: number): number {
  return Math.min(LARGEST_SIDE, Math.max(1, Math.round(pixels) || 1));
}

/** Drawings larger than this many bytes are not drawn here. */
export const MOST_DRAWN = 10 * 1024 * 1024;

/** Pixels in one of each unit a drawing may give its size in. */
const UNITS: Record<string, number> = { "": 1, px: 1, pt: 4 / 3, pc: 16, in: 96, cm: 96 / 2.54, mm: 96 / 25.4 };

/** A length in pixels; nothing for one in a unit that is no length by itself (%, em) or none above 0. */
function length(value: string | undefined): number | undefined {
  const found = value?.trim().match(/^\+?(\d+(?:\.\d*)?|\.\d+)(e[+-]?\d+)?(px|pt|pc|in|cm|mm)?$/i);
  if (!found) return undefined;
  const pixels = Number(`${found[1]}${found[2] ?? ""}`) * UNITS[(found[3] ?? "").toLowerCase()]!;
  return Number.isFinite(pixels) && pixels > 0 ? pixels : undefined;
}

/** The width and height of a viewBox, if it is one. */
function viewBox(value: string | undefined): { width: number; height: number } | undefined {
  const numbers = value?.trim().split(/[\s,]+/).map(Number);
  if (numbers?.length !== 4 || !numbers.every(Number.isFinite)) return undefined;
  const [, , width, height] = numbers as [number, number, number, number];
  return width > 0 && height > 0 ? { width, height } : undefined;
}

/** The first element of a drawing: where its start tag begins and ends, its name, and its attributes as written. */
interface Root {
  start: number;
  /** Where `>` or `/>` closes the start tag. */
  end: number;
  name: string;
  attributes: { name: string; value: string; text: string }[];
}

/**
 * The first element of `text`, past what may come before it (the XML declaration, comments,
 * a DOCTYPE with declarations of its own), if it is an `svg`.
 */
function root(text: string): Root | undefined {
  let at = 0;
  for (;;) {
    at = text.indexOf("<", at);
    if (at < 0) return undefined;
    if (text.startsWith("<!--", at)) {
      const end = text.indexOf("-->", at + 4);
      if (end < 0) return undefined;
      at = end + 3;
    } else if (text.startsWith("<?", at)) {
      const end = text.indexOf("?>", at + 2);
      if (end < 0) return undefined;
      at = end + 2;
    } else if (text.startsWith("<!", at)) {
      // A DOCTYPE: to its `>`, past what is quoted and the declarations between [ and ].
      let quote = "";
      let inside = false;
      let i = at + 2;
      for (; i < text.length; i++) {
        const c = text[i];
        if (quote) {
          if (c === quote) quote = "";
        } else if (c === '"' || c === "'") quote = c;
        else if (c === "[") inside = true;
        else if (c === "]") inside = false;
        else if (c === ">" && !inside) break;
      }
      if (i >= text.length) return undefined;
      at = i + 1;
    } else {
      break;
    }
  }
  const name = /^<([^\s/>]+)/.exec(text.slice(at, at + 256))?.[1];
  if (!name || name.slice(name.indexOf(":") + 1) !== "svg") return undefined;
  const attributes: Root["attributes"] = [];
  let i = at + 1 + name.length;
  const NAME = /[^\s=/>]+/y;
  for (;;) {
    while (i < text.length && /\s/.test(text[i]!)) i++;
    if (i >= text.length) return undefined;
    if (text[i] === ">" || text.startsWith("/>", i)) return { start: at, end: i, name, attributes };
    NAME.lastIndex = i;
    const attribute = NAME.exec(text)?.[0];
    if (!attribute) return undefined;
    const from = i;
    i += attribute.length;
    while (i < text.length && /\s/.test(text[i]!)) i++;
    if (text[i] !== "=") return undefined;
    i++;
    while (i < text.length && /\s/.test(text[i]!)) i++;
    const quote = text[i];
    if (quote !== '"' && quote !== "'") return undefined;
    const close = text.indexOf(quote, i + 1);
    if (close < 0) return undefined;
    attributes.push({ name: attribute, value: text.slice(i + 1, close), text: text.slice(from, close + 1) });
    i = close + 1;
  }
}

/** The size a drawing's first element gives it, in pixels, read as the comment at the top says. */
function sizeOf(at: Root): { width: number; height: number } {
  const said = (name: string) => at.attributes.find((a) => a.name === name)?.value;
  const box = viewBox(said("viewBox"));
  let width = length(said("width"));
  let height = length(said("height"));
  if (width && !height) height = box ? (width * box.height) / box.width : width;
  else if (height && !width) width = box ? (height * box.width) / box.height : height;
  else if (!width || !height) {
    const shape = box ?? { width: 1, height: 1 };
    const scale = UNSIZED_SIDE / Math.max(shape.width, shape.height);
    width = shape.width * scale;
    height = shape.height * scale;
  }
  return { width: sideOf(width), height: sideOf(height!) };
}

function text(bytes: Uint8Array): string {
  return new TextDecoder().decode(bytes);
}

/** How large a drawing is, in pixels, as it says (see the top); nothing for what is no drawing. */
export function svgSize(bytes: Uint8Array): { width: number; height: number } | undefined {
  const at = root(text(bytes));
  return at && sizeOf(at);
}

/**
 * A drawing as a PNG `side` pixels on its longer side, larger or smaller than it says it is;
 * nothing where it cannot be drawn (no drawing, too large, or refused by the browser).
 * Scripts in it do not run and what it names elsewhere is not fetched: it is drawn as an image.
 */
export async function svgPng(bytes: Uint8Array, side: number): Promise<Thumbnail | undefined> {
  if (bytes.length > MOST_DRAWN) return undefined;
  const markup = text(bytes);
  const at = root(markup);
  if (!at) return undefined;
  const size = sizeOf(at);
  const scale = side / Math.max(size.width, size.height);
  const width = Math.max(1, Math.round(size.width * scale));
  const height = Math.max(1, Math.round(size.height * scale));
  // Drawn at that size by the drawing itself: its first element says so, and says what of it
  // that is (its viewBox, or the size it gave), so that browsers draw it alike, also one that
  // gave no size (which each would draw at its own).
  // (A viewBox that is none is left out for the one it is given then.)
  const boxed = at.attributes.some((a) => a.name === "viewBox" && viewBox(a.value));
  const kept = at.attributes
    .filter((a) => a.name !== "width" && a.name !== "height" && (boxed || a.name !== "viewBox"))
    .map((a) => ` ${a.text}`)
    .join("");
  const box = boxed ? "" : ` viewBox="0 0 ${size.width} ${size.height}"`;
  const tag = `<${at.name}${kept} width="${width}" height="${height}"${box}`;
  const sized = markup.slice(0, at.start) + tag + markup.slice(at.end);
  const url = URL.createObjectURL(new Blob([sized], { type: SVG }));
  try {
    const image = new Image();
    image.src = url;
    await image.decode();
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    const ctx = canvas.getContext("2d");
    if (!ctx) return undefined;
    ctx.drawImage(image, 0, 0, width, height);
    image.removeAttribute("src");
    const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/png"));
    if (!blob) return undefined;
    return { mime: "image/png", bytes: new Uint8Array(await blob.arrayBuffer()), width, height };
  } catch {
    // Not a drawing the browser can draw, or one it will not let be read back.
    return undefined;
  } finally {
    URL.revokeObjectURL(url);
  }
}
