import { createContext, useCallback, useContext, useEffect, useRef, useState } from "react";
import { errorWords } from "./ErrorText";
import { t } from "./i18n";
import { LoadingView } from "./Loading";

// Joining a room, the same from wherever one is joined: "Join a room", a link to one, the rooms
// of a space. To join a large room on another server the user's own server can need minutes.
// So after a few seconds it is said that this can take long and need not be waited for, and
// closing what asked for it leaves the join going: the room then comes into the list by itself,
// and a join that fails after all is said in a toast. As Android's ui/Joins.kt and iOS's
// Joins.swift; what counts as failed is the core's to say (joins.rs).

/** How long a join goes on before it is said that it can take minutes, in milliseconds. */
export const JOIN_TAKES_LONG_MS = 5000;

/**
 * How long those words stand in a list's row before the room is no longer gone to by itself, in
 * milliseconds: until they can have been read, the user still waits.
 */
const JOIN_WORDS_READ_MS = 3000;

/** Says why a join failed that nothing on the screen waits for any more (Chat.tsx: in a toast). */
export const JoinFailedLater = createContext<(words: string) => void>(() => undefined);

export interface Joining {
  /** Whether it has gone on for long enough to say so. */
  long: boolean;
}

/**
 * Joining from one place: a dialog, or (`inList`) a row of a list. `join` asks for it, by what
 * the room is called there. `onJoined` and `onFailed` are called while that place still waits:
 * until it is closed; and in a list, where there is nothing to close, until it was said that
 * nobody needs to wait, and there was time to read that.
 */
export function useJoin({ inList = false, onJoined, onFailed }: { inList?: boolean; onJoined: (roomId: string) => void; onFailed: (words: string) => void }) {
  const failedLater = useContext(JoinFailedLater);
  const [joining, setJoining] = useState<Joining>();
  const open = useRef(true);
  useEffect(() => {
    open.current = true;
    return () => {
      open.current = false;
    };
  }, []);
  const told = useRef({ onJoined, onFailed, failedLater });
  told.current = { onJoined, onFailed, failedLater };
  const join = useCallback(
    (room: string, ask: () => Promise<string>) => {
      let read = false;
      setJoining({ long: false });
      const saying = setTimeout(() => setJoining({ long: true }), JOIN_TAKES_LONG_MS);
      const reading = setTimeout(() => {
        read = true;
      }, JOIN_TAKES_LONG_MS + JOIN_WORDS_READ_MS);
      // (A list's row goes as soon as sync brings the room, before the join is answered.)
      const waitedFor = () => (inList ? !read : open.current);
      ask()
        .then(
          (roomId) => {
            if (waitedFor()) told.current.onJoined(roomId);
          },
          (e) => {
            const problem = errorWords(e);
            if (waitedFor()) told.current.onFailed(problem);
            else told.current.failedLater(t("Could not join {room}: {problem}", { room, problem }));
          },
        )
        .finally(() => {
          clearTimeout(saying);
          clearTimeout(reading);
          setJoining(undefined);
        });
    },
    [inList],
  );
  return { joining, join };
}

/** What a dialog shows while a room is joined. */
export function JoiningView({ joining }: { joining: Joining }) {
  return (
    <>
      <LoadingView words={t("Joining…")} />
      <p className="muted joining-long" role="status">
        {joining.long && t("Joining a large room can take minutes. You can close this: the room comes into your list by itself.")}
      </p>
    </>
  );
}
