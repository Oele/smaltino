// How large the text is: as it comes, or larger, for whoever reads better that way. Kept in
// this browser and put on the page as the size everything else is measured against (nearly
// every size here is in rem). The Android app has the same choice (TextSize in ui/Theme.kt).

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
}

/** Puts the chosen size to use on this page. */
export function applyTextSize(): void {
  put(chosenTextSize());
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
