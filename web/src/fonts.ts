// The typefaces to choose from, one for the interface and one for the conversation (the
// messages and the box they are written in). All of them come with the app, from this
// site itself; a browser fetches the files of a typeface when it is first used.
//
// The choice is kept in this browser. The Android app has the same list (ui/Fonts.kt).

/** A typeface on offer: what it is kept as, what it is called, and how CSS asks for it. */
export interface Typeface {
  id: string;
  name: string;
  family: string;
  /**
   * How it is set where it differs from Material's measures: the size and the line of what
   * is read in a conversation, and the space between its letters (anywhere).
   */
  set?: { size?: string; line?: string; spacing?: string };
}

const SANS = 'system-ui, -apple-system, "Segoe UI", "Helvetica Neue", sans-serif';
const MONO = 'ui-monospace, "SF Mono", Menlo, Consolas, monospace';

/** The first is the one used when nothing was chosen. */
export const TYPEFACES: Typeface[] = [
  { id: "roboto", name: "Roboto", family: `"Roboto Variable", Roboto, ${SANS}` },
  { id: "roboto-flex", name: "Roboto Flex", family: `"Roboto Flex Variable", ${SANS}` },
  { id: "roboto-serif", name: "Roboto Serif", family: `"Roboto Serif Variable", Georgia, serif` },
  { id: "roboto-mono", name: "Roboto Mono", family: `"Roboto Mono Variable", ${MONO}` },
  // Inter as Element sets it, which is what one who chooses it knows it from: 15px on 22px
  // lines, its letters a trace closer together.
  { id: "inter", name: "Inter", family: `"Inter Variable", Inter, ${SANS}`, set: { size: "0.9375rem", line: "1.375rem", spacing: "-0.0088em" } },
  { id: "vt323", name: "VT323", family: `"VT323", ${MONO}` },
  { id: "fixedsys", name: "Fixedsys Excelsior", family: `"Fixedsys Excelsior", ${MONO}` },
];

/** What a typeface is chosen for. */
export type FontUse = "interface" | "chat";

const KEYS: Record<FontUse, string> = { interface: "smaltino.font-interface", chat: "smaltino.font-chat" };
/** What each is set in when nothing was chosen: conversations in Inter, the interface in Material's own Roboto. */
const UNCHOSEN: Record<FontUse, string> = { interface: "roboto", chat: "inter" };
const PROPERTIES: Record<FontUse, string> = { interface: "--md-ref-typeface", chat: "--chat-typeface" };

/**
 * Last in every family: the newer emoji, from the device's own emoji font where it has them
 * and from one that comes with the app where it does not (emoji-font.css, made by
 * scripts/emoji-font.py, which says why).
 */
const EMOJI = '"Smaltino Emoji"';

/** Puts one typeface to use for one thing: its family, and how it is set. */
function put(use: FontUse, face: Typeface) {
  const style = document.documentElement.style;
  style.setProperty(PROPERTIES[use], `${face.family}, ${EMOJI}`);
  const set = (property: string, value?: string) => (value ? style.setProperty(property, value) : style.removeProperty(property));
  if (use === "chat") {
    set("--chat-size", face.set?.size);
    set("--chat-line", face.set?.line);
    set("--chat-spacing", face.set?.spacing);
  } else {
    set("--interface-spacing", face.set?.spacing);
  }
}

/** The typeface chosen for a use, by its id; the one it comes with if none was. */
export function chosenFont(use: FontUse): string {
  let kept: string | null = null;
  try {
    kept = localStorage.getItem(KEYS[use]);
  } catch {
    // Without storage there is only the one that comes first.
  }
  return TYPEFACES.some((face) => face.id === kept) ? kept! : UNCHOSEN[use];
}

/** Puts the chosen typefaces to use on this page. */
export function applyFonts(): void {
  for (const use of ["interface", "chat"] as const) {
    put(use, TYPEFACES.find((one) => one.id === chosenFont(use))!);
  }
}

/** Chooses a typeface for a use, keeps the choice, and puts it to use at once. */
export function chooseFont(use: FontUse, id: string): void {
  try {
    if (id === UNCHOSEN[use]) localStorage.removeItem(KEYS[use]);
    else localStorage.setItem(KEYS[use], id);
  } catch {
    // Not kept, then: it holds for this page.
    put(use, TYPEFACES.find((one) => one.id === id) ?? TYPEFACES[0]!);
    return;
  }
  applyFonts();
}
