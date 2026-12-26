import { t } from "./i18n";
import { useContext } from "react";
import type { Client, LatestEvent, RoomSummary } from "./core";
import { inCallLine, localpart, machineTime, oneLine, recency } from "./format";
import { Avatar } from "./Avatar";
import { pictureId } from "./hue";
import { Icon } from "./Icon";
import { ListRow } from "./ListRow";
import { PictureRulesContext } from "./pictures";
import { useUnreadCounts } from "./unreadCounts";

/** A room or folded section. The whole count is always read aloud. A mention
 * keeps its @ even without a number, so colour alone never has to say it.
 * `drawn`: what it stands on says it already (the rail). */
export function UnreadBadge({ unread, named = false, section = false, drawn = false }: { unread: number; named?: boolean; section?: boolean; drawn?: boolean }) {
  const counts = useUnreadCounts();
  return (
    <span
      className={named ? "badge mention" : counts ? "badge" : "badge dot"}
      role={drawn ? undefined : "img"}
      aria-hidden={drawn || undefined}
      aria-label={drawn ? undefined : named ? t("{unread} unread, with a mention of you", { unread }) : t("{unread} unread", { unread })}
    >
      {named && "@"}
      {counts && (!section && unread > 99 ? "99+" : unread)}
    </span>
  );
}

/**
 * Whose words the preview says it has, for what the user did not write: nobody's in a
 * conversation of two, whose name is on the row already. (Who called is still said: "Call" has
 * no words of theirs.)
 */
const named = (room: RoomSummary, latest: LatestEvent) =>
  room.direct_with && room.member_count <= 2 && latest.text !== "Call" ? undefined : latest.sender;

/**
 * A room, in the list and wherever else conversations are listed (the search's): a row of two
 * lines (ListRow.tsx, 72px with a picture of 40) with its picture, its name, and what was said
 * in it last or why it is there; two lines high also while nothing is said in it yet, so that
 * it keeps its height as its first message comes. Its name in weight 600 while something in
 * it waits to be read, as in Element. At its end when that was, and under it a call going on
 * in it and how much waits to be read, side by side, as on Android; a room marked as unread
 * with nothing new in it has a dot there instead of a number, as on iOS. A count of what names
 * the user is red and begins with "@", so that it reads apart from a plain count without its
 * colour (as Element X marks one); a room the user muted has a bell struck through first.
 * `current`: the one that is open, lit as chosen.
 */
export function RoomRow({ client, room, current, onSelect }: { client: Client; room: RoomSummary; current?: boolean; onSelect: () => void }) {
  const pictureRules = useContext(PictureRulesContext);
  const unread = room.unread_notifications || room.unread_messages;
  const invited = room.membership === "invited";
  const waiting = unread > 0 || room.marked_unread || invited;
  const name = room.name || t("Unnamed room");
  const said =
    room.membership === "knocked"
      ? t("Asked to join")
      : invited
        ? room.inviter
          ? t("Invitation from {name}", { name: room.inviter.display_name ?? localpart(room.inviter.user_id) })
          : t("Invitation")
        : room.latest
          ? [room.latest.is_failed ? t("Not sent") : room.latest.is_own ? t("You") : named(room, room.latest), oneLine(room.latest.text)].filter(Boolean).join(": ")
          : "";
  const calling = room.in_call.length > 0;
  // Marked as unread, with nothing new in it to count.
  const dotted = unread === 0 && room.marked_unread;
  const muted = room.is_muted;
  const mentioned = room.unread_mentions > 0;
  // Muted, a call going on, then what waits: as on Android, side by side under the time.
  const marks =
    muted || calling || unread > 0 || dotted ? (
      <span className="room-marks">
        {muted && (
          <span className="muted-mark" role="img" title={t("Muted")} aria-label={t("Muted")}>
            <Icon name="muted" />
          </span>
        )}
        {calling && (
          <span className="in-call" role="img" title={inCallLine(room.in_call, client.userId)} aria-label={t("A call is going on")}>
            <Icon name="call" />
          </span>
        )}
        {unread > 0 && <UnreadBadge unread={unread} named={mentioned} />}
        {dotted && <span className="badge dot" role="img" aria-label={t("Marked as unread")} />}
      </span>
    ) : undefined;
  const time = room.latest && <time dateTime={machineTime(room.latest.timestamp)}>{recency(room.latest.timestamp)}</time>;
  return (
    <ListRow
      className="room-row"
      density="two-line"
      emphasized={waiting}
      selected={current}
      aria-current={current ? "page" : undefined}
      headline={name}
      supporting={said || undefined}
      // Who invited, by their Matrix ID too, which a look-alike name cannot borrow (as on iOS).
      thirdLine={invited ? room.inviter?.user_id : undefined}
      // (What was said last: three lines of it at an accessibility size of text. Who invited
      // the user, or that they asked to join, wraps whole.)
      preview={!invited && room.membership !== "knocked" && !!room.latest}
      // An invitation's picture is someone else's choice: shown as the user wants (pictures.ts).
      leading={{ avatar: { client, id: pictureId(room), url: invited && !pictureRules.invite_pictures ? null : room.avatar_url, name } }}
      trailing={time || marks ? { meta: time, badge: marks } : undefined}
      onClick={onSelect}
    />
  );
}

/**
 * A room in the list folded to a rail (Chat.tsx, "Compact list"): its picture alone, with what
 * waits in it on the picture's top end as on its row (how many, "@" before a count that names
 * the user, a dot where it is only marked as unread or is an invitation) and a call going on at
 * its foot. The open one is lit as a chosen row is. Its name shows while the pointer rests on
 * it; a screen reader hears the name and what the row's marks say, in the row's words.
 */
export function RailRoom({ client, room, current, onSelect }: { client: Client; room: RoomSummary; current?: boolean; onSelect: () => void }) {
  const pictureRules = useContext(PictureRulesContext);
  const unread = room.unread_notifications || room.unread_messages;
  const invited = room.membership === "invited";
  const name = room.name || t("Unnamed room");
  const named = room.unread_mentions > 0;
  const dotted = unread === 0 && (room.marked_unread || invited);
  const calling = room.in_call.length > 0;
  const said = [
    name,
    unread > 0 && (named ? t("{unread} unread, with a mention of you", { unread }) : t("{unread} unread", { unread })),
    unread === 0 && room.marked_unread && t("Marked as unread"),
    calling && t("A call is going on"),
    room.is_muted && t("Muted"),
    invited && t("Invitation"),
  ].filter(Boolean).join(", ");
  return (
    <button type="button" className={current ? "rail-room current" : "rail-room"} aria-current={current ? "page" : undefined} aria-label={said} title={name} onClick={onSelect}>
      <Avatar client={client} id={pictureId(room)} url={invited && !pictureRules.invite_pictures ? null : room.avatar_url} name={name} />
      {unread > 0 && <UnreadBadge unread={unread} named={named} drawn />}
      {dotted && <span className="badge dot" aria-hidden="true" />}
      {calling && (
        <span className="in-call" aria-hidden="true">
          <Icon name="call" />
        </span>
      )}
    </button>
  );
}
