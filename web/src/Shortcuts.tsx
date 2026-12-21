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
    // (Where the list stands beside the conversation: full, compact, hidden, and full again.)
    [`${MOD}+Shift+L`, t("Show the list full, compact or hidden")],
    ["↑", t("Change your latest message (in an empty box)")],
    [`${MOD}+B`, t("Bold")],
    [`${MOD}+I`, t("Italic")],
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
