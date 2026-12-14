import { createContext, useCallback, useEffect, useRef, useState } from "react";
import { duration, lessMotion } from "./motion";

// A word on what was just done ("Link copied.", "Forwarded to …"), said for a moment over
// the foot of the conversation and gone by itself: Material's snackbar without an action,
// as the Android and iOS apps have it. One at a time: a new one takes the place of the one
// that is showing. It lies over the messages and takes no room among them, so nothing in
// the conversation moves when it comes or goes.

/** How long one stays: 4 seconds, as in the other two apps. */
export const TOAST_STAYS_MS = 4000;

/** Says a word for a moment at the foot of the conversation it is said in. */
export const Toasts = createContext<(text: string) => void>(() => undefined);

export interface Toasted {
  text: string;
  /** Which saying this is: one said again is a new toast, which comes in anew. */
  key: number;
  /** On its way out: fading. */
  going: boolean;
}

/** What is being said, and the way to say something. */
export function useToasts(): { shown?: Toasted; say: (text: string) => () => void } {
  const [shown, setShown] = useState<Toasted>();
  const said = useRef(0);
  const say = useCallback((text: string) => {
    const key = ++said.current;
    setShown({ text, key, going: false });
    // The caller can dismiss just this toast, even if a later one has the same words.
    return () => setShown((current) => current?.key === key ? undefined : current);
  }, []);
  useEffect(() => {
    if (!shown) return;
    // Where less motion is asked for, it is simply gone after its time.
    const still = lessMotion();
    // (Going takes the motion token "medium", as styles.css has it fade.)
    const next = setTimeout(() => {
      setShown((current) => {
        if (current !== shown) return current;
        return shown.going || still ? undefined : { ...shown, going: true };
      });
    }, shown.going ? duration("medium") : TOAST_STAYS_MS);
    return () => clearTimeout(next);
  }, [shown]);
  return { shown, say };
}

/** The toast itself, laid over the foot of whatever positioned box it is put in. */
export function Toast({ shown }: { shown?: Toasted }) {
  if (!shown) return null;
  return (
    <div className="toast-place">
      <p key={shown.key} className={shown.going ? "toast going" : "toast"} role="status">
        {shown.text}
      </p>
    </div>
  );
}
