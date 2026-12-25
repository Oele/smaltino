import { t } from "./i18n";
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { type MenuPoint, overPage, useMenuMarks, useMenuPlace } from "./ContextMenu";
import type { Client, Notifying, RoomSummary, Tending } from "./core";
import { ConfirmDialog } from "./Dialog";
import { IconButton } from "./Icon";
import { ListRow } from "./ListRow";
import { RoomLists } from "./OwnLists";
import { SectionHeader } from "./SectionHeader";
import { ErrorText } from "./ErrorText";
import { TextInput } from "./TextInput";

export type HearingChoice = Notifying | "default";

/** No choice is marked until sync has brought the account's rules. A room can have its
 * own rule even when it gives the same notifications as the account's default. */
export function hearingOf(tending?: Tending) {
  const effective = tending?.notifying ?? undefined;
  const choice: HearingChoice | undefined = effective ? tending?.room_notifying ?? "default" : undefined;
  return { effective, choice, inherited: tending?.default_notifying ?? undefined };
}

/** The same four choices here and in the room's info, with the default for this kind of room. */
export function hearingChoices(inherited?: Notifying): [HearingChoice, string][] {
  const names = { all: t("All messages"), mentions: t("Mentions only"), mute: t("Mute") };
  return [
    ["default", inherited ? t("Default ({mode})", { mode: names[inherited] }) : t("Default")],
    ["all", names.all],
    ["mentions", names.mentions],
    ["mute", names.mute],
  ];
}

/** Told of a room (by its ID) whose hearing was chosen on this page. */
const heard = new EventTarget();

/**
 * Chooses how much to hear of a room, from this menu or from the room's info, and tells
 * whatever shows that choice (`onHeard`): the info, open beside the list, shows the choice
 * made in the menu.
 */
export async function hear(client: Client, roomId: string, how: HearingChoice): Promise<void> {
  if (how === "default") await client.resetNotifying(roomId);
  else await client.setNotifying(roomId, how);
  heard.dispatchEvent(new CustomEvent<string>("heard", { detail: roomId }));
}

/**
 * Hears of a muted room again, from the "Unmute" at the head of its info, as Element X's: as
 * the user's general settings have a room of its kind, or every message. Resolves to how much
 * is heard of it now, and tells whatever shows that, as `hear` does.
 */
export async function unmute(client: Client, roomId: string): Promise<Notifying> {
  const now = await client.unmuteRoom(roomId);
  heard.dispatchEvent(new CustomEvent<string>("heard", { detail: roomId }));
  return now;
}

/** Calls `changed` whenever how much is heard of the room is chosen on this page; returns the way to stop. */
export function onHeard(roomId: string, changed: () => void): () => void {
  const listener = (e: Event) => (e as CustomEvent<string>).detail === roomId && changed();
  heard.addEventListener("heard", listener);
  return () => heard.removeEventListener("heard", listener);
}

/** From the list or the room's info. Name the room here, as a different one may be open. */
export function ReportRoomDialog({ client, room, onClose, onSaid }: {
  client: Client;
  room: RoomSummary;
  onClose: () => void;
  onSaid: (text: string) => void;
}) {
  const [why, setWhy] = useState("");
  // Sync may withdraw membership while the question is open.
  const joined = room.membership === "joined";
  useEffect(() => {
    if (!joined) onClose();
  }, [joined, onClose]);
  if (!joined) return null;
  return (
    <ConfirmDialog
      title={t("Report this room?")}
      text={t("It is reported to those who run your server. Nobody in it is told.")}
      action={t("Report")}
      lockWhileBusy
      onConfirm={async () => {
        await client.reportRoom(room.id, why);
        onClose();
        onSaid(t("Reported."));
      }}
      onCancel={onClose}
    >
      <p className="text" dir="auto"><strong>{room.name || t("Unnamed room")}</strong></p>
      <TextInput label={t("Reason (optional)")} value={why} onChange={setWhy} limit={300} />
    </ConfirmDialog>
  );
}

/**
 * What the user can do about a room from the list, behind the dots on its row: keep it
 * among the favourites, mark it as unread or read, choose how much to hear of it, and
 * report or leave it, after saying so once more in a dialog.
 * `onLeft` is called once it is left.
 * All of it is there at once, from what the list knows, as on Android; how the room is
 * kept now is asked when the menu opens, and followed while it is open, and only the choice
 * of how much is heard waits for it. A right click on the row opens
 * the same menu where the pointer is: `pointer`, a new one for every such click. It is gone
 * through as every menu here is (`useMenuMarks`), and the focus returns to where it was
 * when it closes. As Android's sheet of it: the room's picture and name at its head, a
 * drawing by each thing it does, how much is heard a choice of four under its header, and
 * reporting and leaving in the error colour (styles.css, "Menus").
 */
export function RoomMenu({
  client,
  room,
  pointer,
  onLeft,
  onSaid,
}: {
  client: Client;
  room: RoomSummary;
  pointer?: MenuPoint;
  onLeft?: () => void;
  onSaid: (text: string) => void;
}) {
  const [at, setAt] = useState<DOMRect>();
  // Whether it was asked for from the keyboard, and what had the focus then.
  const [fromKeys, setFromKeys] = useState(false);
  const before = useRef<HTMLElement>(undefined);
  const open = (where: DOMRect, keys: boolean) => {
    before.current = document.activeElement instanceof HTMLElement ? document.activeElement : undefined;
    setFromKeys(keys);
    setAt(where);
  };
  useEffect(() => {
    if (pointer) open(new DOMRect(pointer.x, pointer.y, 0, 0), pointer.keys === true);
  }, [pointer]);
  useEffect(() => {
    if (at) return;
    before.current?.focus();
    before.current = undefined;
  }, [at]);
  const [tending, setTending] = useState<Tending>();
  const [problem, setProblem] = useState<string>();
  const [asking, setAsking] = useState<"lists" | "report" | "leave">();
  const name = room.name || t("Unnamed room");
  // Asked as it opens, and again whenever what holds may have changed while it is open: a
  // choice made in the room's info beside it, the account's rules as sync brings them (a
  // choice made a moment ago, which the core may learn of only after the menu has asked; one
  // made on another device). Asked once, it showed what held when it opened: "All messages"
  // for good, after "Mentions only" had been chosen in the info, in Safari's engine, where the
  // rules came 50 ms after the menu had asked.
  useEffect(() => {
    if (!at) return;
    let current = true;
    // (Only the latest question's answer is taken: an older one may come after it.)
    let asked = 0;
    setTending(undefined);
    setProblem(undefined);
    const ask = () => {
      const question = ++asked;
      client.tending(room.id).then(
        (now) => {
          if (!current || question !== asked) return;
          // (The same as before is no change: the menu is not measured and gone through anew.)
          setTending((was) => (was && JSON.stringify(was) === JSON.stringify(now) ? was : now));
          setProblem(undefined);
        },
        (e) => current && question === asked && setProblem(e instanceof Error ? e.message : String(e)),
      );
    };
    ask();
    const offHeard = onHeard(room.id, ask);
    const offRules = client.onHearing(ask);
    return () => {
      current = false;
      offHeard();
      offRules();
    };
  }, [client, room.id, room.group_notifications, room.is_encrypted, at]);
  // Escape closes it, wherever the keys go.
  useEffect(() => {
    if (!at) return;
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && setAt(undefined);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [at]);

  /** Does it, and closes the menu; a refusal is said in the menu, which then stays. */
  const act = (doing: Promise<void>) =>
    doing.then(
      () => setAt(undefined),
      (e) => setProblem(e instanceof Error ? e.message : String(e)),
    );
  const favourite = tending?.favourite ?? room.is_favourite;
  const hearing = hearingOf(tending);
  const low = tending?.low_priority ?? room.is_low_priority;
  const unread = (tending?.marked_unread ?? room.marked_unread) || room.unread_messages > 0 || room.unread_notifications > 0;
  // What each of its entries is: a row of a menu (styles.css, "Menus").
  const item = { density: "compact", highlight: "bleed" } as const;
  // Under the dots, or where the pointer was; and wholly within the window either way,
  // also once what it holds has come and it has grown.
  const menu = useRef<HTMLDivElement>(null);
  // (What it holds now, by which it is placed and gone through anew when that changes.)
  const holds = tending ?? problem;
  const place = useMenuPlace(menu, at && { x: at.left, y: at.bottom + (at.height > 0 ? 4 : 0) }, holds);
  const marks = useMenuMarks(menu, {
    fromKeys,
    ready: at !== undefined && place.visibility !== "hidden",
    holds,
    onClose: () => setAt(undefined),
  });
  return (
    <>
      <IconButton
        icon="more"
        className="room-more"
        label={t("More about {name}", { name })}
        aria-haspopup="menu"
        aria-expanded={at !== undefined}
        // (A click that no pointer made comes from the keyboard.)
        onClick={(e) => open(e.currentTarget.getBoundingClientRect(), e.detail === 0)}
      />
      {at &&
        createPortal(
          <div
            className="menu-backdrop"
            onClick={(e) => e.target === e.currentTarget && setAt(undefined)}
            // A right click beside it puts it away as a click does.
            onContextMenu={(e) => {
              e.preventDefault();
              setAt(undefined);
            }}
          >
            <div ref={menu} className="menu" role="menu" aria-label={name} style={place} {...marks}>
              {/* Whose it is, on top, as Android's sheet has it: a row
                  with the room's picture, its name in weight 600. */}
              <ListRow
                aria-hidden="true"
                headline={name}
                leading={{ avatar: { client, id: room.id, url: room.avatar_url, name } }}
                density="one-line"
                highlight="bleed"
                emphasized
              />
              <div role="separator" />
              {problem && <ErrorText text={problem} assertive />}
              <ListRow
                role="menuitem"
                headline={favourite ? t("Remove from favourites") : t("Add to favourites")}
                leading={{ icon: "favourite" }}
                {...item}
                onClick={() => act(client.setFavourite(room.id, !favourite))}
              />
              {/* Put aside, last in the list; a favourite no more (and the other way round). */}
              <ListRow
                role="menuitem"
                headline={low ? t("Remove from low priority") : t("Mark as low priority")}
                leading={{ icon: "low-priority" }}
                {...item}
                onClick={() => act(client.setLowPriority(room.id, !low))}
              />
              {/* Which of the user's own lists it is in (OwnLists.tsx). */}
              {room.membership === "joined" && (
                <ListRow
                  role="menuitem"
                  headline={t("Lists…")}
                  leading={{ icon: "bullets" }}
                  {...item}
                  onClick={() => {
                    setAt(undefined);
                    setAsking("lists");
                  }}
                />
              )}
              <ListRow
                role="menuitem"
                headline={unread ? t("Mark as read") : t("Mark as unread")}
                leading={{ icon: unread ? "read" : "unread" }}
                {...item}
                onClick={() => act(client.markRoomUnread(room.id, !unread))}
              />
              <div role="separator" />
              <div role="group" aria-label={t("Notifications")}>
                {/* (Named by its label: the header is for the eye.) */}
                <div aria-hidden="true">
                  <SectionHeader title={t("Notifications")} />
                </div>
                {/* (None ticked while the core does not know: before sync has brought the
                    account's rules, which it is asked again for as they come.) */}
                {hearingChoices(hearing.inherited).map(([how, says]) => (
                  <ListRow
                    key={how}
                    role="menuitemradio"
                    aria-checked={hearing.choice === how}
                    headline={says}
                    wrap={how === "default"}
                    leading={{ radio: { checked: hearing.choice === how } }}
                    {...item}
                    onClick={() => act(hear(client, room.id, how))}
                  />
                ))}
              </div>
              <div role="separator" />
              {room.membership === "joined" && (
                <ListRow
                  role="menuitem"
                  headline={t("Report room")}
                  leading={{ icon: "report" }}
                  danger
                  {...item}
                  onClick={() => {
                    setAt(undefined);
                    setAsking("report");
                  }}
                />
              )}
              <ListRow
                role="menuitem"
                headline={t("Leave room")}
                leading={{ icon: "leave" }}
                danger
                {...item}
                onClick={() => {
                  setAt(undefined);
                  setAsking("leave");
                }}
              />
            </div>
          </div>,
          overPage(),
        )}
      {asking === "lists" && <RoomLists client={client} room={room} onClose={() => setAsking(undefined)} />}
      {asking === "report" && (
        <ReportRoomDialog client={client} room={room} onClose={() => setAsking(undefined)} onSaid={onSaid} />
      )}
      {asking === "leave" && (
        <ConfirmDialog
          title={t("Leave {name}?", { name })}
          text={t("You will stop receiving its messages.")}
          action={t("Leave")}
          busyAction={t("Leaving…")}
          onConfirm={() => client.leaveRoom(room.id).then(() => (setAsking(undefined), onLeft?.()))}
          onCancel={() => setAsking(undefined)}
        />
      )}
    </>
  );
}
