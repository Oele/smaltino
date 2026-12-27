import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { Avatar } from "./Avatar";
import { overPage } from "./ContextMenu";
import type { Client, Ring } from "./core";
import { IconButton } from "./Icon";
import { localpart } from "./format";
import { t } from "./i18n";
import { attending, heardRings, notificationShows, notifyState } from "./notify";
import { ring as soundTheRing } from "./ringtone";
import { useSilent } from "./notificationSounds";

/**
 * Being called: someone started a call and asked for the user to be rung, or to be told.
 * Shown over the page, whatever is on it, with the way into the call and the way to be
 * left alone; a ring also sounds, and is put on the desktop when the page is not being
 * looked at and notifications are on. The core takes it away when it is over: answered
 * (here or on another device), given up, or run out.
 */
export function Ringing({ client, onAnswer }: { client: Client; onAnswer: (roomId: string) => void }) {
  const [rings, setRings] = useState<Ring[]>([]);
  useEffect(
    () =>
      client.onRings((now) => {
        heardRings(now);
        setRings(now);
      }),
    [client],
  );
  const quiet = useSilent("call");
  const ringing = !quiet && rings.some((one) => one.rings);
  // One sound, however many are calling.
  useEffect(() => (ringing ? soundTheRing() : undefined), [ringing]);
  // And one notice on the desktop for each that rings, for as long as it does.
  const told = rings.filter((one) => one.rings).map((one) => `${one.room_id} ${one.event_id}`).join("\n");
  useEffect(() => {
    if (!told || notifyState() !== "on" || attending()) return;
    const shown = rings
      .filter((one) => one.rings)
      .map((one) => {
        // Who is calling, also where a notification shows names only; where it shows nothing, that someone is.
        const nothing = notificationShows() === "nothing";
        const notice = new Notification(nothing ? t("Incoming call") : saying(one), { body: nothing ? undefined : kindOf(one), tag: `ring ${one.room_id}`, requireInteraction: true, silent: quiet || undefined });
        notice.onclick = () => {
          window.focus();
          notice.close();
        };
        return notice;
      });
    return () => shown.forEach((notice) => notice.close());
    // (What is told is in `told`: the list itself is new with every word from the core.)
  }, [told]);
  if (rings.length === 0) return null;
  return createPortal(
    <div className="ringing">
      {rings.map((one) => {
        const name = one.caller.display_name ?? localpart(one.caller.user_id);
        return (
          <div key={one.event_id} className="ring" role="alert" data-rings={one.rings ? "true" : undefined}>
            <Avatar client={client} id={one.caller.user_id} url={one.caller.avatar_url} name={name} />
            <p>
              {saying(one)} {one.rings && <span className="ring-kind">{kindOf(one)}</span>}
            </p>
            {/* Drawn as a telephone's, without words; the words are
                what a screen reader says, and what shows under the pointer. (Held together, to go
                under the words together at a large size of text: styles.css.) */}
            <span className="ring-answers">
              <IconButton
                icon="phone"
                label={one.rings ? t("Answer") : t("Join the call")}
                className="answer"
                onClick={() => {
                  void client.dismissRing(one.room_id);
                  onAnswer(one.room_id);
                }}
              />
              <IconButton
                icon={one.rings ? "hang-up" : "close"}
                label={one.rings ? t("Decline") : t("Not now")}
                className={one.rings ? "decline" : "not-now"}
                onClick={() => void client.declineRing(one.room_id).catch((e: unknown) => console.warn("could not decline the call", e))}
              />
            </span>
          </div>
        );
      })}
    </div>,
    overPage(),
  );
}

/** Whether a ring is for a voice or a video call, said under who is calling; not where the caller's app does not say. */
function kindOf(one: Ring): string {
  if (one.video == null) return t("Incoming call");
  return one.video ? t("Incoming video call") : t("Incoming voice call");
}

/** What a ring says, in one line: who, and where if that is not said by who. */
function saying(one: Ring): string {
  const name = one.caller.display_name ?? localpart(one.caller.user_id);
  const room = one.room_name;
  // A conversation of two is named after the other: saying it twice says nothing.
  const elsewhere = room !== "" && room !== name;
  if (one.rings) return elsewhere ? t("{name} is calling, in {room}", { name, room }) : t("{name} is calling", { name });
  return elsewhere ? t("{name} started a call in {room}", { name, room }) : t("{name} started a call", { name });
}
