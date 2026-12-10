// How large the text is: as it comes, or larger, for whoever reads better that way. Kept in
// this browser and put on the page as the size everything else is measured against (nearly
// every size here is in rem). As it comes is the browser's own size of text (styles.css's root),
// as Android and iOS take the system's; larger is that much over it. The Android app has the
// same choice (TextSize in ui/Theme.kt).
//
// Text at the accessibility sizes: where the page's size of text (that choice, on the
// browser's own size of text, or its zoom of text alone) comes to 1.45 times the usual 16 px
// or more, the page is marked (`data-large-text` on its root). There, words that the design
// holds to a line or two (a name, a title, a banner, a setting) wrap, as many lines as they
// need, rather than being cut short (styles.css, "At an accessibility size of text"); a
// preview of what was said keeps three lines. Below it nothing changes. The same line as
// Android's font scale of 1.45 (ui/LargeText.kt) and iOS's accessibility sizes, AX1 to AX5
// (LargeText.swift); the rule for all three is in docs/STYLE.md.

export type TextSize = "normal" | "larger" | "largest";

/** How much larger each is than as it comes. */
export const TEXT_SCALES: Record<TextSize, number> = { normal: 1, larger: 1.125, largest: 1.25 };

const KEY = "smaltino.text-size";

export function chosenTextSize(): TextSize {
  try {
    const kept = localStorage.getItem(KEY);
    if (kept === "larger" || kept === "largest") return kept;
  } catch {
    // Without storage, as it comes.
  }
  return "normal";
}

function put(size: TextSize) {
  const scale = TEXT_SCALES[size];
  if (scale === 1) document.documentElement.style.removeProperty("font-size");
  else document.documentElement.style.fontSize = `${scale * 100}%`;
  markLarge();
}

/** How many times the usual 16 px the page's text is at least at an accessibility size. */
export const LARGE_TEXT_SCALE = 1.45;

/** Marks the page while its text is at an accessibility size (see the top of this file). */
function markLarge(): void {
  const root = document.documentElement;
  root.toggleAttribute("data-large-text", parseFloat(getComputedStyle(root).fontSize) >= 16 * LARGE_TEXT_SCALE);
}

/**
 * Puts the chosen size to use on this page, and keeps the page marked while its text is at an
 * accessibility size: also as the browser's own size of text or its zoom of text changes, which
 * a stand-in 1rem wide (out of sight and out of the way) tells.
 */
export function applyTextSize(): void {
  put(chosenTextSize());
  if (typeof ResizeObserver === "undefined") return;
  const rem = document.createElement("div");
  rem.setAttribute("aria-hidden", "true");
  rem.style.cssText = "position: fixed; top: 0; left: 0; width: 1rem; height: 0; visibility: hidden; pointer-events: none;";
  document.body.append(rem);
  new ResizeObserver(markLarge).observe(rem);
  oneRem = rem;
}

/** The stand-in 1rem wide, once the page has one (`applyTextSize`). */
let oneRem: HTMLElement | undefined;

/**
 * Whether the window is `rem` wide or narrower in the page's own size of text: where the layout
 * changes (styles.css, `container: window`), as a media query in rem cannot tell, whose rem is
 * the browser's size alone, before the app's Larger or a zoom of text alone.
 */
export function windowAtMost(rem: number): boolean {
  return document.body.getBoundingClientRect().width <= rem * parseFloat(getComputedStyle(document.documentElement).fontSize);
}

/** Calls `changed` as the window's width or the page's size of text changes; returns its end. */
export function watchWindowWidth(changed: () => void): () => void {
  if (typeof ResizeObserver === "undefined") {
    window.addEventListener("resize", changed);
    return () => window.removeEventListener("resize", changed);
  }
  const observer = new ResizeObserver(() => changed());
  observer.observe(document.body);
  if (oneRem) observer.observe(oneRem);
  return () => observer.disconnect();
}

/** Chooses how large the text is; keeps the choice, and puts it to use at once. */
export function chooseTextSize(size: TextSize): void {
  try {
    if (size === "normal") localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, size);
  } catch {
    // Not kept, then: it holds for this page.
  }
  put(size);
}
