import { t } from "./i18n";
import { createContext, useContext, useEffect, useState } from "react";
import { ContextMenu, type MenuItem, type MenuPoint } from "./ContextMenu";
import type { Client, Member, RoomDetails, Role, Standing } from "./core";
import { KnownRooms } from "./known-rooms";
import { inOrder } from "./sendOrder";

/** What the person's panel is opened to ask at once: whether to take them out, ban them, report them. */
export type PersonAsk = "remove" | "ban" | "report";

/**
 * What a person's menu in a conversation does beyond the core's calls, which the
 * conversation around it provides: show them in the panel beside it (with a question asked
 * there for what is asked first), name them in the box to write in (only where there is
 * one), and open another room (the conversation of two with them).
 */
export const PersonWays = createContext<{
  show: (userId: string, ask?: PersonAsk) => void;
  mention?: (person: Member, among: Member[]) => void;
  openRoom?: (roomId: string) => void;
}>({ show: () => undefined });

/**
 * Someone's menu, where their name or picture beside a message was right-clicked (long
 * pressed, or the menu key): what the panel about them offers, in its order, as on Android
 * and iOS. Each is done at once, but taking them out of the room, banning them and reporting
 * them, which are asked about first: those open the panel with the question asked there.
 * Shown once the room has said what the user may do about them, or after a moment without.
 */
export function PersonMenu({
  client,
  roomId,
  userId,
  name,
  at,
  onClose,
  onProblem,
}: {
  client: Client;
  roomId: string;
  userId: string;
  /** The name they go by here, as the conversation shows it. */
  name: string;
  at: MenuPoint;
  onClose: () => void;
  /** Called with what went wrong, where something chosen could not be done. */
  onProblem: (problem: string) => void;
}) {
  const ways = useContext(PersonWays);
  const direct = useContext(KnownRooms).find((r) => r.id === roomId)?.is_direct ?? false;
  const [details, setDetails] = useState<RoomDetails>();
  useEffect(() => client.onRoomDetails(roomId, setDetails), [client, roomId]);
  // (null: it could not be asked.)
  const [standing, setStanding] = useState<Standing | null>();
  const [mayGiveRoles, setMayGiveRoles] = useState<boolean>();
  useEffect(() => {
    let current = true;
    client.standing(roomId, userId).then(
      (now) => current && setStanding(now),
      () => current && setStanding(null),
    );
    client.roomSettings(roomId).then(
      (settings) => current && setMayGiveRoles(settings.may_set_levels),
      () => current && setMayGiveRoles(false),
    );
    return () => {
      current = false;
    };
  }, [client, roomId, userId]);
  const [waited, setWaited] = useState(false);
  useEffect(() => {
    const enough = setTimeout(() => setWaited(true), 1500);
    return () => clearTimeout(enough);
  }, []);
  if (!waited && (details === undefined || standing === undefined || mayGiveRoles === undefined)) return null;

  const member = details?.members.find((m) => m.user_id === userId);
  const isOwn = userId === client.userId;
  const invited = member?.membership === "invited";
  const attempt = (action: Promise<unknown>) => void action.catch((e) => onProblem(e instanceof Error ? e.message : String(e)));
  const items: MenuItem[] = [{ label: t("About {name}", { name }), icon: "person", onSelect: () => ways.show(userId) }];
  const mention = ways.mention;
  if (!isOwn && mention) {
    const person: Member = member ?? { user_id: userId, display_name: name, avatar_url: null, membership: "joined", role: "member", is_own: false, removable: false, verified: null };
    items.push({ label: t("Mention"), icon: "edit", onSelect: () => mention(person, details?.members ?? []) });
  }
  // In a conversation between two, this is that conversation already.
  const openRoom = ways.openRoom;
  if (!isOwn && !direct && openRoom) items.push({ label: t("Message"), icon: "send", onSelect: () => attempt(client.startDirectChat(userId).then(openRoom)) });
  // Someone whose keys are known and who has not been verified yet: the comparing follows
  // in a dialog of its own.
  if (member?.verified === false && !isOwn && !invited) {
    items.push({ label: t("Verify"), icon: "verified", onSelect: () => attempt(client.requestVerificationOfPerson(userId)) });
  }
  // The trout, for someone who is in this room to feel it.
  if (!isOwn && member && !invited) items.push({ label: t("Slap"), icon: "react", onSelect: () => attempt(inOrder(roomId, () => client.slap(roomId, userId))) });
  // Their role, for those who may give roles: not one's own, and not the creator's.
  if (member && !isOwn && !invited && member.role !== "creator" && mayGiveRoles) {
    const roles: [Role, string][] = [
      ["member", t("Member")],
      ["moderator", t("Moderator")],
      ["admin", t("Admin")],
    ];
    roles.forEach(([role, label], at) =>
      items.push({
        label,
        chosen: member.role === role,
        apart: at === 0,
        onSelect: () => member.role !== role && attempt(client.setRole(roomId, userId, role)),
      }),
    );
  }
  const keeping: MenuItem[] = [];
  if (member?.removable) keeping.push({ label: invited ? t("Take back invitation") : t("Remove from room"), icon: "leave", danger: true, onSelect: () => ways.show(userId, "remove") });
  // Also for someone who has left: banned, they cannot come back.
  if (standing?.can_ban) keeping.push({ label: t("Ban from room"), icon: "lock", danger: true, onSelect: () => ways.show(userId, "ban") });
  if (standing?.can_unban) keeping.push({ label: t("Unban"), icon: "lock", onSelect: () => attempt(client.unbanMember(roomId, userId)) });
  // Nothing they write is shown any more, in any room; they are not told.
  if (!isOwn && standing) {
    const ignored = standing.ignored;
    keeping.push({ label: ignored ? t("Stop ignoring") : t("Ignore"), icon: "minus", onSelect: () => attempt(client.setIgnored(userId, !ignored)) });
  }
  // To those who run the server, with why; asked in the panel, as there.
  if (!isOwn) keeping.push({ label: t("Report"), icon: "report", danger: true, onSelect: () => ways.show(userId, "report") });
  const [first] = keeping;
  if (first) first.apart = true;
  return <ContextMenu at={at} label={t("Actions for {name}", { name })} items={[...items, ...keeping]} onClose={onClose} />;
}
