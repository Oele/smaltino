// Keeps an open page from staying on an old version of the client.
//
// The site says which version it serves in `version.txt`, written when it is published;
// the page knows which one it was built as. Every few minutes, and whenever the page comes
// back into view or the network returns, the two are compared. When they differ the page
// loads itself again, at a moment that costs the user nothing: no words being written, no
// dialog open, nothing being recorded or played. Until then it keeps looking.
// The open conversation survives a reload (see Chat.tsx), and so does what was written in
// it and not sent, and what was laid ready to be sent with it (drafts.ts).

import { anythingUnkept } from "./drafts";
import { loadAnew } from "./sendOrder";

const BUILT_AS: string | undefined = import.meta.env.VITE_SMALTINO_VERSION;
const buildNumber: string | undefined = import.meta.env.VITE_SMALTINO_BUILD;
export const versionLabel = buildNumber && BUILT_AS ? `${buildNumber} (${BUILT_AS})` : BUILT_AS || "dev";

const LOOK_EVERY = 5 * 60_000;
const WAIT_FOR_A_GOOD_MOMENT = 5_000;
/**
 * How long words in a conversation's box must have been left alone before a reload may pass
 * over them. (The tests' build says less: scripts/check.sh.)
 */
const AT_REST_AFTER = Number(import.meta.env.VITE_SMALTINO_DRAFT_RESTS_AFTER) || 2 * 60_000;
/** When something was last written anywhere on the page. */
let writtenAt = 0;
/** The version a reload was last made for, so that a site which keeps serving the old page is not asked for ever. */
const TRIED_KEY = "smaltino.update-tried";

/** Whether loading the page again now would take something from the user. */
function busy(): boolean {
  // What stands in a conversation's box is kept as it is written and is there again after
  // a reload, so it holds one back only while it is being written: a draft forgotten in
  // the open conversation would otherwise keep the page old for as long as it lies there.
  // Not so an answer or a change that was begun: which message it is to is not kept.
  const atRest = (field: Element) =>
    field.closest(".composer") !== null && document.querySelector(".drafting") === null && Date.now() - writtenAt > AT_REST_AFTER;
  const typed = [...document.querySelectorAll<HTMLTextAreaElement | HTMLInputElement>("textarea, input")].some(
    (field) => field.type !== "checkbox" && field.type !== "radio" && field.type !== "file" && field.value.trim() !== "" && !atRest(field),
  );
  const open = document.querySelector("dialog[open], [role=dialog], [aria-busy=true]") !== null;
  const playing = [...document.querySelectorAll<HTMLMediaElement>("audio, video")].some((media) => !media.paused);
  const recording = document.querySelector(".recording") !== null;
  // Sent, and not on its way yet: a file being read, or a conversation that is still opening.
  const going = document.querySelector(".composer .preparing") !== null;
  // Files laid ready to be sent, here or in a conversation that is not open, are kept as
  // they are laid ready and are there again after a reload (drafts.ts): they hold one back
  // only while they are being written, or where they could not be kept (past the cap, or in
  // a browser that keeps nothing).
  const unkept = anythingUnkept();
  return typed || open || playing || recording || going || unkept;
}

async function served(): Promise<string | undefined> {
  try {
    const answer = await fetch(`/version.txt?${Date.now()}`, { cache: "no-store" });
    if (!answer.ok) return undefined;
    const version = (await answer.text()).trim();
    // A site that answers every address with its page is not telling a version.
    return /^[0-9a-f]{7,40}$/.test(version) || version.startsWith("test-") ? version : undefined;
  } catch {
    return undefined;
  }
}

/** Starts looking. Does nothing in a build that was given no version, such as a developer's. */
export function keepUpToDate() {
  if (!BUILT_AS) return;
  let waiting: ReturnType<typeof setInterval> | undefined;
  const look = async () => {
    if (waiting !== undefined) return;
    const now = await served();
    if (!now || now === BUILT_AS || sessionStorage.getItem(TRIED_KEY) === now) return;
    const load = () => {
      if (busy()) return;
      sessionStorage.setItem(TRIED_KEY, now);
      loadAnew();
    };
    waiting = setInterval(load, WAIT_FOR_A_GOOD_MOMENT);
    load();
  };
  setInterval(look, LOOK_EVERY);
  document.addEventListener("input", () => (writtenAt = Date.now()), true);
  document.addEventListener("visibilitychange", () => document.visibilityState === "visible" && void look());
  window.addEventListener("online", () => void look());
  void look();
}
