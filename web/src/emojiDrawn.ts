// Which of the newer emoji this browser draws, so that the picker offers no empty boxes.
// (Android and iOS ask the device's font about each emoji; a browser has no such question.)
//
// A single emoji is drawn where one of its version is: one face of each version since
// Emoji 13.0 is drawn on a canvas in the page's own typeface, which ends in the app's emoji
// font (emoji-font.css), and the versions count up to the first that comes out without
// colour. Chrome, Edge and Firefox draw them all, from that font where the device has not;
// Safari does not draw that kind of font, and goes as far as Apple's own.
//
// A sequence (a face in clouds: a face, a joiner, a cloud) is drawn as one only where a font
// joins it, which no version says; where none does it comes out as its parts, side by side.
// So each newer sequence is measured: no wider than one emoji and a half, or it is left out.

import type { EmojiGroup } from "./emoji-data";

/** One face of each version of Emoji since 13.0, in colour wherever it is drawn. */
const SAMPLES: [version: number, emoji: string][] = [
  [13, "🥲"],
  [14, "🫠"],
  [15, "🫨"],
  [16, "🫩"],
  [17, "🫪"],
  [18, "🫫"],
];

const SIZE = 32;

/** The groups with what this browser cannot draw left out; all of them where it cannot tell. */
export async function drawnOnly(groups: EmojiGroup[], since: Record<string, number>, family: string): Promise<EmojiGroup[]> {
  const font = `${SIZE}px ${family}`;
  // (Fetches the app's emoji font where the device lacks them. Refused when a face of the
  // family is not on this device, as other systems' emoji fonts are not: that says nothing.)
  await document.fonts.load(font, SAMPLES.map(([, emoji]) => emoji).join("")).catch(() => undefined);
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = SIZE * 2;
  const drawing = canvas.getContext("2d", { willReadFrequently: true });
  if (!drawing) return groups;
  drawing.font = font;
  drawing.textBaseline = "top";
  const coloured = (emoji: string) => {
    drawing.clearRect(0, 0, canvas.width, canvas.height);
    drawing.fillText(emoji, 0, 0);
    const { data } = drawing.getImageData(0, 0, canvas.width, canvas.height);
    let count = 0;
    for (let i = 0; i < data.length; i += 4) {
      const [r, g, b, a] = [data[i]!, data[i + 1]!, data[i + 2]!, data[i + 3]!];
      if (a > 128 && Math.max(r, g, b) - Math.min(r, g, b) > 60) count++;
    }
    return count > 30;
  };
  // What every system of the last years draws.
  let drawn = 12.1;
  let one = drawing.measureText("😀").width;
  for (const [version, emoji] of SAMPLES) {
    if (!coloured(emoji)) break;
    drawn = version;
    one = drawing.measureText(emoji).width;
  }
  const single = (emoji: string) => [...emoji].filter((c) => c !== "️").length === 1;
  const kept = (emoji: string) => {
    const version = since[emoji];
    if (version === undefined) return true;
    return single(emoji) ? version <= drawn : drawing.measureText(emoji).width <= one * 1.5;
  };
  return groups.map((group) => ({ ...group, emoji: group.emoji.filter(([emoji]) => kept(emoji)) })).filter((group) => group.emoji.length > 0);
}
