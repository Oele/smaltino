import { useState } from "react";
import { Button } from "./Button";
import type { Client, NotSent, RoomSummary, SentTo } from "./core";
import { Dialog } from "./Dialog";
import { EmptyState } from "./EmptyState";
import { t } from "./i18n";
import { pictureId } from "./hue";
import { ListRow } from "./ListRow";
import { SearchField, TextInput } from "./TextInput";

/*
 * Sending to several conversations at once (as Element X has shared to several rooms since
 * 26.12): a message forwarded, or several chosen together, go to as many conversations as are
 * ticked. As on Android (ui/SendTo.kt) and iOS (SendTo.swift): the conversations the user is
 * in, sought by name, each ticked or not; a box for words of one's own, which go before what is
 * forwarded, as a message of their own; how many on the button that sends ("Forward to 3
 * conversations"), which is the confirmation; then how it went in each, as it comes: sent, or
 * not and why, with "Try again". A click on one that has it opens it. The core sends to each
 * as a message written there goes, and one that fails holds up none of the others
 * (`several.rs`). On Android and iOS words or a file shared from another app go the same way,
 * without that box; a browser does not take them from other apps.
 */

/** The conversations something can be sent to: those the user is in, not spaces, and not `here`. */
export function destinations(rooms: RoomSummary[], here?: string): RoomSummary[] {
  return rooms.filter((r) => r.membership === "joined" && !r.is_space && r.id !== here);
}

const nameOf = (room: RoomSummary) => room.name || t("Unnamed room");

/** The words of the button that forwards to `count` conversations. */
function forwardWords(count: number): string {
  if (count === 0) return t("Forward");
  return count === 1 ? t("Forward to 1 conversation") : t("Forward to {n} conversations", { n: count });
}

/**
 * The conversations to forward to, several at once: sought by name, each ticked by a click on
 * its row; the button at the foot says how many and sends. Above it, in sight however long the
 * list is, a box for words of the user's own to go before it.
 */
export function ChooseRooms({
  client,
  rooms,
  onChosen,
  onClose,
}: {
  client: Client;
  /** The conversations to choose from (`destinations`), in the list's order. */
  rooms: RoomSummary[];
  /** Called with those chosen, in the list's order, and the words as they were written. */
  onChosen: (rooms: RoomSummary[], words: string) => void;
  onClose: () => void;
}) {
  const [sought, setSought] = useState("");
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  const [words, setWords] = useState("");
  const wanted = sought.trim().toLocaleLowerCase();
  const shown = wanted ? rooms.filter((r) => nameOf(r).toLocaleLowerCase().includes(wanted)) : rooms;
  // (One that went meanwhile is no longer among those chosen.)
  const picked = rooms.filter((r) => chosen.has(r.id));
  const choose = (id: string, on: boolean) =>
    setChosen((was) => {
      const now = new Set(was);
      if (on) now.add(id);
      else now.delete(id);
      return now;
    });
  return (
    <Dialog title={t("Forward to")} className="choose-rooms" onClose={onClose}>
      <SearchField compact autoFocus value={sought} onChange={setSought} placeholder={t("Search conversations")} />
      <ul className="forward-to outset" aria-label={t("Rooms to forward to")}>
        {shown.map((r) => {
          const name = nameOf(r);
          return (
            <li key={r.id}>
              <ListRow
                density="compact"
                headline={name}
                leading={{ avatar: { client, id: pictureId(r), url: r.avatar_url, name } }}
                trailing={{ check: { checked: chosen.has(r.id), onChange: (on) => choose(r.id, on), label: name } }}
              />
            </li>
          );
        })}
      </ul>
      {shown.length === 0 && <EmptyState text={t("No conversation has that name.")} />}
      <TextInput kind="multiline" lines={4} label={t("Add a message (optional)")} value={words} onChange={setWords} />
      <span className="dialog-actions">
        <Button kind="text" onClick={onClose}>
          {t("Cancel")}
        </Button>
        <Button kind="text" className="send-to" disabled={picked.length === 0} onClick={() => onChosen(picked, words)}>
          {forwardWords(picked.length)}
        </Button>
      </span>
    </Dialog>
  );
}

/**
 * What a conversation it was not sent to says of why, in the same words as on Android and iOS:
 * the kinds the core tells apart (`NotSent`, several.rs); what the server said goes to the logs.
 */
export function notSentWords(why: NotSent | null): string {
  switch (why) {
    case "not_allowed":
      return t("Not sent: you may not send there, or you left it.");
    case "too_large":
      return t("Not sent: it is too large for the server.");
    case "too_many":
      return t("Not sent: too many at once. Try again in a moment.");
    case "no_connection":
      return t("Not sent: no connection to the server.");
    case "room_gone":
      return t("Not sent: the conversation is gone or was replaced.");
    case "suspended":
      return t("Not sent: your account is suspended.");
    case "identity_changed":
      return t("Not sent: someone's identity there has changed since you verified them. Open the conversation to settle that.");
    case "unreadable":
      return t("What was shared could not be read.");
    case "not_fetched":
      return t("Not sent: the file could not be fetched.");
    case "too_large_here":
      return t("Not sent: too large to forward from this device.");
    default:
      return t("Could not be sent.");
  }
}

/** Where something is being sent: the conversations, and how it went in each so far, by room ID. */
export type Sending = { rooms: RoomSummary[]; outcomes: ReadonlyMap<string, SentTo> };

/** What the dialog that says how it went is headed with. */
function headed({ rooms, outcomes }: Sending): string {
  const total = rooms.length;
  const done = rooms.filter((r) => outcomes.has(r.id));
  const failed = done.filter((r) => !outcomes.get(r.id)?.sent).length;
  if (done.length < total) return total === 1 ? t("Sending…") : t("Sending to {n} conversations…", { n: total });
  if (failed > 0) return total === 1 ? t("Not sent") : t("Not sent to {n} of {total} conversations", { n: failed, total });
  return total === 1 ? t("Sent") : t("Sent to {n} conversations", { n: total });
}

/**
 * How sending to several conversations went, in each, as it comes: "Sending…", "Sent", or
 * "Not sent" and why, with "Try again". A click on one that has it opens it.
 */
export function SentSummary({
  client,
  sending,
  onAgain,
  onOpen,
  onClose,
}: {
  client: Client;
  sending: Sending;
  onAgain: (room: RoomSummary) => void;
  onOpen: (roomId: string) => void;
  onClose: () => void;
}) {
  const title = headed(sending);
  return (
    <Dialog title={title} onClose={onClose}>
      <ul className="forward-to outset sent-to" aria-label={title} aria-live="polite">
        {sending.rooms.map((r) => {
          const name = nameOf(r);
          const leading = { avatar: { client, id: pictureId(r), url: r.avatar_url, name } };
          const outcome = sending.outcomes.get(r.id);
          if (outcome && !outcome.sent) {
            return (
              <li key={r.id}>
                <ListRow
                  headline={name}
                  supporting={notSentWords(outcome.why)}
                  wrap
                  leading={leading}
                  trailing={{
                    control: (
                      <Button kind="text" onClick={() => onAgain(r)}>
                        {t("Try again")}
                      </Button>
                    ),
                  }}
                />
              </li>
            );
          }
          return (
            <li key={r.id}>
              <ListRow
                headline={name}
                supporting={outcome ? t("Sent") : t("Sending…")}
                leading={leading}
                title={t("Open {room}", { room: name })}
                onClick={() => onOpen(r.id)}
              />
            </li>
          );
        })}
      </ul>
      <span className="dialog-actions">
        <Button kind="text" onClick={onClose}>
          {t("Done")}
        </Button>
      </span>
    </Dialog>
  );
}
