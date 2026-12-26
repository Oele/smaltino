import { t } from "./i18n";
import { type ToggleEvent, useEffect, useId, useRef, useState } from "react";
import type { Client, Member, RoomSummary } from "./core";
import { Icon } from "./Icon";
import { ListRow } from "./ListRow";

// Whether a room is end-to-end encrypted, as a browser's address bar shows whether a page's
// connection is secure: a small lock before the room's name, open where
// it is not encrypted, in the name's colour; a button, whose click shows a small panel beside
// it with what that means, as the browser's "Connection is secure". As Android's RoomLock.kt
// and iOS's RoomLock.swift.

/**
 * Whether the line under a room's name begins with "Not encrypted", as a browser says "Not
 * secure" before an address: in a conversation of two and in a room not open to all that are
 * not encrypted. In a public room that is how it is meant: the open lock, and no word.
 */
export function warnsUnencrypted(room: RoomSummary): boolean {
  return room.membership === "joined" && !room.is_encrypted && (room.is_direct || !room.is_public);
}

/**
 * Who in the room is verified, in a line: everyone, or how many are not. Nothing while nothing
 * can be said of anyone (on a device that is not verified itself, which cannot vouch for
 * anyone), nor where the user is alone. Someone whose keys are not known is not verified.
 */
export function verifiedLine(members: Member[]): { text: string; all: boolean } | undefined {
  const others = members.filter((m) => !m.is_own);
  if (others.length === 0 || others.every((m) => m.verified === null)) return undefined;
  const not = others.filter((m) => m.verified !== true).length;
  if (not === 0) return { text: t("Everyone here is verified."), all: true };
  return { text: not === 1 ? t("1 person here is not verified.") : t("{n} people here are not verified.", { n: not }), all: false };
}

/** Whether the other one of a conversation of two is verified, kept up to date. */
export function useVerified(client: Client, roomId: string, other: string | undefined): boolean {
  const [verified, setVerified] = useState(false);
  useEffect(() => {
    setVerified(false);
    if (!other) return;
    return client.onRoomDetails(roomId, (details) => setVerified(details.members.some((m) => m.user_id === other && m.verified === true)));
  }, [client, roomId, other]);
  return verified;
}

/**
 * The lock and its panel. The panel is a popover (the browser's own: over everything, put
 * away by Escape or a click beside it, and next after the lock to the keyboard), placed under
 * the lock, its start in line with it.
 */
export function RoomLock({ client, room, onPeople, onSettings }: { client: Client; room: RoomSummary; onPeople: () => void; onSettings: () => void }) {
  const panel = useId();
  const heading = useId();
  const lock = useRef<HTMLButtonElement>(null);
  const shown = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const encrypted = room.is_encrypted;
  const words = encrypted ? t("Encrypted") : t("Not encrypted");
  // Who is verified, asked while the panel is open; and whether the user may switch encryption
  // on (in the room's settings: never from here, as it cannot be undone).
  const [members, setMembers] = useState<Member[]>();
  const [mayEncrypt, setMayEncrypt] = useState(false);
  useEffect(() => {
    if (!open || !encrypted) return;
    return client.onRoomDetails(room.id, (details) => setMembers(details.members));
  }, [client, room.id, open, encrypted]);
  useEffect(() => {
    if (!open || encrypted) return;
    let current = true;
    client.roomSettings(room.id).then(
      (settings) => current && setMayEncrypt(settings.may_encrypt),
      () => undefined,
    );
    return () => {
      current = false;
    };
  }, [client, room.id, open, encrypted]);
  const line = members && verifiedLine(members);

  // Under the bar, its start in line with the lock's, before it shows; the rest is in
  // styles.css (kept within the window).
  function place(event: ToggleEvent<HTMLDivElement>) {
    const at = lock.current?.getBoundingClientRect();
    if (event.newState !== "open" || !at) return;
    const bar = lock.current?.closest("header")?.getBoundingClientRect();
    event.currentTarget.style.setProperty("--lock-x", `${at.left}px`);
    event.currentTarget.style.setProperty("--lock-y", `${bar?.bottom ?? at.bottom}px`);
  }
  function away(then: () => void) {
    shown.current?.hidePopover();
    then();
  }

  return (
    <>
      <button
        ref={lock}
        type="button"
        className="room-lock"
        popoverTarget={panel}
        aria-label={words}
        title={words}
        aria-expanded={open}
        aria-controls={panel}
      >
        <Icon name={encrypted ? "lock" : "lock-open"} />
      </button>
      <div
        ref={shown}
        id={panel}
        popover="auto"
        // (A dialog while it is shown: one in the page, shown or not, says to the page that
        // something is open, and keeps it from loading a new version: update.ts.)
        role={open ? "dialog" : undefined}
        aria-labelledby={heading}
        className="lock-panel"
        onBeforeToggle={place}
        onToggle={(event) => setOpen(event.newState === "open")}
      >
        <h3 id={heading}>{words}</h3>
        <p className="muted">{encrypted ? t("Only the people in this room can read its messages.") : t("The server can read these messages.")}</p>
        {encrypted && (
          <>
            {line && <ListRow density="compact" wrap leading={{ icon: line.all ? "verified" : "unverified" }} headline={line.text} />}
            <ListRow density="compact" leading={{ icon: "people" }} headline={t("People")} trailing="chevron" onClick={() => away(onPeople)} />
          </>
        )}
        {!encrypted && mayEncrypt && (
          <ListRow density="compact" title={t("Show who may join and read")} leading={{ icon: "lock" }} headline={t("Security & privacy")} trailing="chevron" onClick={() => away(onSettings)} />
        )}
      </div>
    </>
  );
}
