import { t } from "./i18n";
import { Dialog } from "./Dialog";

// The keys that do things in smaltino on the web, as Element Web's (where it has the same), and
// the list of them that Ctrl+/ shows. On a Mac, ⌘ stands for Ctrl.

/** Whether this browser runs on a Mac, where ⌘ does what Ctrl does elsewhere. */
const MAC = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);
const MOD = MAC ? "⌘" : "Ctrl";

/** What each key does, in the order shown. */
export function shortcuts(): [string, string][] {
  return [
    [`${MOD}+K`, t("Find a conversation")],
    ["Alt+↑ / Alt+↓", t("The conversation above or below in the list")],
    ["Alt+Shift+↑ / Alt+Shift+↓", t("The unread conversation above or below")],
    // (Where the list stands beside the conversation: full, compact, hidden, and full again.
    // As Notion folds its sidebar; `foldKeys`.)
    [`${MOD}+\\`, t("Show the list full, compact or hidden")],
    ["↑", t("Change your latest message (in an empty box)")],
    [`${MOD}+B`, t("Bold")],
    [`${MOD}+I`, t("Italic")],
    [`${MOD}+U`, t("Underline")],
    [`${MOD}+E`, t("Code")],
    ["Page Up / Page Down", t("Scroll the conversation from the box")],
    ["Esc", t("Close what is open; stop answering or changing")],
    [`${MOD}+/`, t("These keyboard shortcuts")],
  ];
}

/** The keyboard shortcuts, listed. */
export function ShortcutsDialog({ onClose }: { onClose: () => void }) {
  return (
    <Dialog title={t("Keyboard shortcuts")} onClose={onClose}>
      <dl className="shortcuts">
        {shortcuts().map(([keys, does]) => (
          <div key={keys}>
            <dt>
              <kbd>{keys}</kbd>
            </dt>
            <dd>{does}</dd>
          </div>
        ))}
      </dl>
    </Dialog>
  );
}

/** Whether a key press is the platform's own modifier with `key` (Ctrl, or ⌘ on a Mac), and nothing else. */
export function withMod(event: KeyboardEvent, key: string): boolean {
  const mod = MAC ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
  return mod && !event.altKey && !event.shiftKey && event.key.toLowerCase() === key;
}

/** Whether a key press is the platform's own modifier with Shift and `key` (Ctrl+Shift, or ⌘+Shift on a Mac), and nothing else. */
export function withModShift(event: KeyboardEvent, key: string): boolean {
  const mod = MAC ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
  return mod && !event.altKey && event.shiftKey && event.key.toLowerCase() === key;
}

/**
 * Whether a key press goes from one way of the list beside the conversation to the next:
 * Ctrl+\ (⌘+\ on a Mac), which no browser takes for itself on a page (Safari, Chrome, Firefox
 * and Edge, on macOS, Windows and Linux; Edge only in a PDF). By the key's place as well as by
 * what it types, for the layouts where "\" takes another key held with it (the key beside
 * Enter, or left of it). Ctrl+Shift+L, which it was first, still does where it comes to the
 * page: Safari shows its sidebar with ⌘+Shift+L, Edge on Windows pastes and goes with it.
 */
export function foldKeys(event: KeyboardEvent): boolean {
  const mod = MAC ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
  return (mod && !event.altKey && !event.shiftKey && (event.key === "\\" || event.code === "Backslash")) || withModShift(event, "l");
}
