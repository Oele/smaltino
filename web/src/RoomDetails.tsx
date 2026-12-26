import { t } from "./i18n";
import { useSuspended } from "./account";
import { RoomSettingsSection } from "./RoomSettings";
import { JoinRequestsDialog } from "./Knocking";
import { type FormEvent, Fragment, useCallback, useContext, useEffect, useId, useRef, useState } from "react";
import { Dialog } from "./Dialog";
import type { RoomCallAction } from "./CallBar";
import { ExportDialog } from "./Export";
import { OwnPicture } from "./OwnPicture";
import type { Banned, Client, EventBody, JoinRequest, Member, RoomDetails, RoomFile, RoomPoll, RoomSummary, RoomThread } from "./core";
import { dayLabel, fileTitle, localpart, monthOf, oneLine } from "./format";
import { copyWhenReady } from "./clipboard";
import { pictureId } from "./hue";
import { Icon, IconButton, type IconName } from "./Icon";
import { ListRow } from "./ListRow";
import { download, fileSize, readFile, useMedia } from "./media";
import { SectionHeader } from "./SectionHeader";
import { Gallery, type GalleryItem } from "./Viewer";
import { MediaAskedContext, useMediaHidden } from "./pictures";
import { MediaOffer, useMediaOffered } from "./MediaOffer";
import { useListMotion } from "./motion";
import { EmptyState } from "./EmptyState";
import { ErrorText } from "./ErrorText";
import { LostMark, useLostVerification } from "./LostVerification";
import { LoadingInline, LoadingRows } from "./Loading";
import { MessageText } from "./MessageText";
import { type HearingChoice, hear, hearingChoices, hearingOf, onHeard, ReportRoomDialog, unmute } from "./RoomMenu";
import { SearchField, TextInput } from "./TextInput";
import { DeveloperPage } from "./Sources";
import { PacksPage, useRoomPacks } from "./RoomPacks";
import { useDeveloperMode } from "./developer";

/** How many placeholder rows stand for a list while it comes (the people: by the room's count). */
const LIST_WAITING = 3;
const PEOPLE_WAITING = 8;

const ROLES = { creator: t("Creator"), admin: t("Admin"), moderator: t("Moderator"), member: undefined };

/** Someone in the room's list of people: whom a touch opens, and the word at the row's right. */
interface Row {
  user_id: string;
  display_name: string | null;
  avatar_url: string | null;
  /** What they are here besides a member, or why they were banned. */
  note?: string;
}

/** What someone is in a room besides a member, in a few words, as on Android: "You · Admin · Verified". */
function marksOf(member: Member): string | undefined {
  const marks = [
    member.is_own ? t("You") : undefined,
    ROLES[member.role],
    member.membership === "invited" ? t("Invited") : undefined,
    member.verified ? t("Verified") : undefined,
  ].filter(Boolean);
  return marks.length > 0 ? marks.join(" · ") : undefined;
}

/**
 * The people of a room in groups, as Element lists them and Android here: those who run
 * it, those who keep order, everyone else, those invited, and those banned. Only who
 * matches `sought`, in their name or their Matrix ID; a group nobody is in is left out.
 */
function groupsOf(members: Member[], banned: Banned[], sought: string): [string, Row[]][] {
  const words = sought.trim().toLowerCase();
  const matches = (name: string | null, id: string) => !words || (name ?? "").toLowerCase().includes(words) || id.toLowerCase().includes(words);
  const present = members.filter((m) => matches(m.display_name, m.user_id));
  const joined = present.filter((m) => m.membership === "joined");
  const rows = (inIt: Member[]): Row[] => inIt.map((m) => ({ ...m, note: marksOf(m) }));
  const groups: [string, Row[]][] = [
    [t("Admins"), rows(joined.filter((m) => m.role === "creator" || m.role === "admin"))],
    [t("Moderators"), rows(joined.filter((m) => m.role === "moderator"))],
    [t("Members"), rows(joined.filter((m) => m.role === "member"))],
    [t("Invited"), rows(present.filter((m) => m.membership !== "joined"))],
    [t("Banned"), banned.filter((b) => matches(b.display_name, b.user_id)).map((b) => ({ ...b, note: b.reason ?? undefined }))],
  ];
  return groups.filter(([, inIt]) => inIt.length > 0);
}

type Page = "info" | "people" | "files" | "polls" | "settings" | "roles" | "threads" | "developer" | "packs";
/** A page the info can open on, rather than on the info itself: where the lock's panel leads (RoomLock.tsx). */
export type InfoStart = "people" | "settings";

/**
 * A room looked at closely, in a panel beside the conversation, as Element has it:
 * its picture, name and topic, inviting someone, a link to give
 * others, how much to hear of it, and leaving it; and behind those, pages of their own for
 * its people, the files sent into it, and how it is run.
 */
export function RoomInfoPanel({
  client,
  room,
  onClose,
  onInvite,
  callActions,
  onLeave,
  onJump,
  onForward,
  onPerson,
  onThread,
  onOpenRoom,
  onSaid,
  start,
  pinned,
  onPinned,
  onMarkedUnread,
}: {
  client: Client;
  room: RoomSummary;
  /** The page to open on, each time a new one is given; the info where none is. */
  start?: { page: InfoStart };
  /** Says what was done from here ("Link copied.", "Reported.") in the room's toast. */
  onSaid: (text: string) => void;
  onClose: () => void;
  onInvite: () => void;
  callActions: RoomCallAction[];
  onLeave: () => void;
  /** Called to look at someone of the room closely, where what can be done about them is. */
  onPerson: (userId: string) => void;
  /** Called to go to the message a file came with, in the conversation. */
  onJump: (eventId: string) => void;
  /** Asks where a picture or video of the room's files is to be forwarded to. */
  onForward: (file: GalleryItem) => void;
  /** Called to open a thread of the room, by the message it hangs under. */
  onThread?: (eventId: string) => void;
  /** Opens another room: the one an upgrade made. */
  onOpenRoom?: (roomId: string) => void;
  /** How many messages the room keeps pinned, as the conversation's bar counts them. */
  pinned?: number;
  /** Shows them, in the info's place beside the conversation. */
  onPinned?: () => void;
  /**
   * Called once the room was marked as unread from here: the conversation is left, as a mail
   * app leaves a mail marked so, where it would be read again as it is looked at.
   */
  onMarkedUnread?: () => void;
}) {
  // Suspended: what changes the room for others (its name, an invitation) is not offered.
  const suspended = useSuspended();
  const [details, setDetails] = useState<RoomDetails>();
  useEffect(() => client.onRoomDetails(room.id, setDetails), [client, room.id]);
  const [page, setPageNow] = useState<Page>(start?.page ?? "info");
  // Whether a page was gone to since it opened: only then does one slide in.
  const [moved, setMoved] = useState(false);
  const setPage = (next: Page) => {
    setMoved(true);
    setPageNow(next);
  };
  useEffect(() => {
    setMoved(false);
    setPageNow(start?.page ?? "info");
  }, [room.id, start]);
  const [editing, setEditing] = useState(false);
  const [reporting, setReporting] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [problem, setProblem] = useState<string>();
  // Whether the other person of a conversation of two is being asked to verify.
  const [verifying, setVerifying] = useState(false);
  const hearing = useHearing(client, room);
  const hearingHead = useId();
  const developer = useDeveloperMode();
  const name = room.name || t("Unnamed room");
  const topic = details ? details.topic : room.topic;
  const titles: Record<Page, string> = {
    info: t("Room info"),
    people: t("People"),
    files: t("Files"),
    polls: t("Polls"),
    settings: t("Security & privacy"),
    roles: t("Roles & permissions"),
    threads: t("Threads"),
    developer: t("Developer tools"),
    packs: t("Emoji and stickers"),
  };
  // The packs of pictures the room holds, for the row that leads to them: where it holds
  // any, or the user may make one. (Asked again whenever the info is back from a page.)
  const { held: packs } = useRoomPacks(client, room.id, page === "info" ? 1 : 0);
  // As on Android: everyone in it and invited, once all are known.
  const people = !details ? t("People") : !details.members_complete ? t("People (loading…)") : t("People ({size})", { size: details.members.length });
  // A conversation of two is about the other person, as Element X has it: their Matrix ID
  // under the name, where a room has its address, and a row to them.
  const other = room.is_direct ? (room.direct_with ?? undefined) : undefined;
  const otherMember = other ? details?.members.find((m) => m.user_id === other) : undefined;
  const lost = useLostVerification(client, room.id, other);
  const under = other ?? details?.address ?? undefined;
  // Whether it is among the favourites: as chosen here, until the list says the same.
  const [favouriteNow, setFavouriteNow] = useState<boolean>();
  const [favouriteProblem, setFavouriteProblem] = useState<string>();
  useEffect(() => setFavouriteNow(undefined), [room.id, room.is_favourite]);
  const favourite = favouriteNow ?? room.is_favourite;
  function chooseFavourite(on: boolean) {
    setFavouriteProblem(undefined);
    setFavouriteNow(on);
    client.setFavourite(room.id, on).catch((e) => {
      setFavouriteNow(undefined);
      setFavouriteProblem(e instanceof Error ? e.message : String(e));
    });
  }

  // Who asks to join, where anyone may ask: for those who may let them in, a row with how
  // many, which opens them as the bar over the conversation does (Knocking.tsx).
  const [requests, setRequests] = useState<JoinRequest[]>([]);
  const [requestsOpen, setRequestsOpen] = useState(false);
  useEffect(() => {
    setRequests([]);
    setRequestsOpen(false);
    return client.onJoinRequests(room.id, setRequests);
  }, [client, room.id]);
  const mayLetIn = (details?.joining === "asking" || details?.joining === "asking_or_space_members") && details.can_invite && !suspended;
  // Marked as unread, to come back to; or read, where something waits in it: as the room's
  // menu in the list has it, in the same words.
  const unread = room.marked_unread || room.unread_messages > 0 || room.unread_notifications > 0;
  function markUnread() {
    setProblem(undefined);
    client.markRoomUnread(room.id, !unread).then(
      () => !unread && onMarkedUnread?.(),
      (e) => setProblem(e instanceof Error ? e.message : String(e)),
    );
  }

  /** Copies words as they are (the room's address, its ID), and says so. */
  function copy(words: string, said: string) {
    setProblem(undefined);
    copyWhenReady(Promise.resolve(words)).then(
      () => onSaid(said),
      (e) => setProblem(e instanceof Error ? e.message : t("The text could not be copied.")),
    );
  }

  function copyLink() {
    setProblem(undefined);
    // (Handed to the clipboard while the click is still being answered, for Safari.)
    copyWhenReady(client.roomLink(room.id)).then(
        () => onSaid(t("Link copied.")),
        (e) => setProblem(e instanceof Error ? e.message : t("The link could not be copied.")),
      );
  }

  // The link to the room, made as the info opens: the browser's sharing must be asked while
  // the click is answered, not once the core's worker has made it (Safari).
  const [link, setLink] = useState<string>();
  useEffect(() => {
    let current = true;
    setLink(undefined);
    client.roomLink(room.id).then((made) => current && setLink(made), () => undefined);
    return () => {
      current = false;
    };
  }, [client, room.id]);
  // Shared as Element X's "Share" does: through what the browser or the device offers for it,
  // where it offers something; else copied, as there is nowhere else to hand it.
  function share() {
    setProblem(undefined);
    if (link && typeof navigator.share === "function") {
      navigator.share({ title: name, url: link }).catch((e: unknown) => {
        // (Put away again by the user: nothing to say.)
        if (e instanceof DOMException && e.name === "AbortError") return;
        copyLink();
      });
      return;
    }
    copyLink();
  }

  return (
    <aside className={`side room-info ${page}`} aria-label={titles[page]}>
      <div className="side-head">
        {page !== "info" && <IconButton icon="back" label={t("Back to the room info")} onClick={() => setPage("info")} />}
        <h3>{titles[page]}</h3>
        {/* Changing its name and topic, and copying a link to it, at the header's end, as Element
            X has editing in the bar over its room details: the row of round buttons under the
            room's name is for what Element X has there. */}
        {page === "info" && (
          <span className="side-head-tools">
            {(details?.can_rename || details?.can_change_topic) && !suspended && <IconButton icon="edit" label={t("Edit")} onClick={() => setEditing(true)} />}
            <IconButton icon="link" label={t("Copy link")} onClick={copyLink} />
          </span>
        )}
      </div>
      <IconButton icon="close" label={t("Close")} className="side-close" onClick={onClose} />
      {/* Each page slides in from the side when it is gone to, as on Android; back slides
          the info in again. Not where less motion is asked for (styles.css). */}
      <div key={page} className={["room-info-page", moved ? (page === "info" ? "back" : "deeper") : ""].join(" ")}>
      {page === "info" && (
        <>
          {/* As on Android: the picture with the way to change it, the name and topic, and
              under them Edit, Invite and Copy link. */}
          <div className="room-info-head">
            <OwnPicture client={client} id={pictureId(room)} url={room.avatar_url} name={name} />
            {details?.can_set_picture && <ChangePicture client={client} roomId={room.id} />}
            <h4>{name}</h4>
            {/* The address the room goes by, under its name, as Element X has it (in a
                conversation of two, the other person's Matrix ID): a click copies it, and
                says so. A room without one has no line. */}
            {under && (
              <button
                type="button"
                className="muted small room-info-address"
                title={t("Copy")}
                onClick={() => copy(under, other ? t("Matrix ID copied.") : t("Address copied."))}
              >
                {under}
              </button>
            )}
            {topic && <FoldedTopic topic={topic} />}
            {/* What kind of room it is, in small marks as Element X's: encrypted or not, and
                whether anyone may join. */}
            <span className="room-info-marks">
              {room.is_encrypted ? (
                <span className="mark good">
                  <Icon name="lock" /> {t("End-to-end encrypted")}
                </span>
              ) : (
                <span className="mark">
                  <Icon name="lock-open" /> {t("Not encrypted")}
                </span>
              )}
              {room.is_public && (
                <span className="mark">
                  <Icon name="public" /> {t("Public room")}
                </span>
              )}
              {/* Encrypted, and its members read all that was said in it: whoever invites
                  someone hands them the keys to it as well (MSC4268), as Element X says
                  under the name. */}
              {room.is_encrypted && (details?.history === "everything" || details?.history === "anyone") && (
                <span className="mark" title={t("Whoever invites someone shares the earlier messages with them.")}>
                  <Icon name="history" /> {t("New members see history")}
                </span>
              )}
              {/* In a conversation of two, whether the other person is verified, as Element X's
                  profile has it under their name; or that they were, until an identity changed. */}
              {otherMember?.verified ? (
                <span className="mark good">
                  <Icon name="verified" /> {t("Verified")}
                </span>
              ) : (
                lost && <LostMark change={lost} />
              )}
            </span>
          </div>
          {/* What Element X has at once under the room's name, in a row of round buttons with
              their names under them, in its order: how much is heard of it, its call, inviting,
              and sharing it. (Round as the attach panel's are.) */}
          <div className="room-info-actions" role="group" aria-label={t("Room actions")}>
            {hearing.effective === "mute" ? (
              <HeadAction icon="bell-off" label={t("Unmute")} disabled={hearing.unmuting} onClick={hearing.unmute} />
            ) : (
              <HeadAction icon="bell" label={t("Mute")} onClick={() => hearing.choose("mute")} />
            )}
            {callActions.map(({ icon, label, short, onSelect }) => (
              <HeadAction key={label} icon={icon} label={short ?? label} title={label} onClick={() => {
                if (onSelect()) onClose();
              }} />
            ))}
            {details?.can_invite && !suspended && <HeadAction icon="invite" label={t("Invite")} onClick={onInvite} />}
            <HeadAction icon="share" label={t("Share")} onClick={share} />
          </div>
          {/* (Said where the call would be among them, else it would only seem forgotten.) */}
          {room.membership === "joined" && !room.may_call && !suspended && (
            <p className="muted small room-info-note">{t("You don’t have permission to start a call in this room.")}</p>
          )}
          {problem && <ErrorText text={problem} assertive />}
          {/* The pages behind it, each a row with its drawing that ends in a chevron (the
              people's after how many are banned), as on Android; under them what is done
              from here, leaving and reporting in the error colour. */}
          <nav className="room-info-rows" aria-label={t("Room info")}>
            {/* In a conversation of two, the other person first, as Element X's profile: who
                they are, whether they are verified, and what can be done about them. */}
            {other && (
              <ListRow
                headline={t("About {name}", { name: otherMember?.display_name ?? localpart(other) })}
                leading={{ icon: "person" }}
                trailing={otherMember?.verified ? { chevron: t("Verified") } : "chevron"}
                onClick={() => onPerson(other)}
              />
            )}
            {/* And, where they are not verified yet (their keys known, and this device able to
                vouch for them), the way to verify them, as Element X's profile has it: asked
                here, compared in a dialog of its own (Security.tsx), as from their page. */}
            {other && otherMember?.verified === false && otherMember.membership === "joined" && (
              <ListRow
                headline={verifying ? t("Asking…") : lost ? t("Verify again") : t("Verify {name}", { name: otherMember.display_name ?? localpart(other) })}
                leading={{ icon: "unverified" }}
                disabled={verifying}
                onClick={() => {
                  setProblem(undefined);
                  setVerifying(true);
                  client
                    .requestVerificationOfPerson(other)
                    .catch((e) => setProblem(e instanceof Error ? e.message : String(e)))
                    .finally(() => setVerifying(false));
                }}
              />
            )}
            <ListRow
              title={t("Show the people")}
              headline={people}
              leading={{ icon: "people" }}
              trailing={details && details.banned.length > 0 ? { chevron: t("{n} banned", { n: details.banned.length }) } : "chevron"}
              onClick={() => setPage("people")}
            />
            {/* Who asks to join, where anyone may ask, for those who may let them in: how many
                at the row's end, as Element X has it. */}
            {mayLetIn && (
              <ListRow
                title={t("Show who asks to join")}
                headline={t("Requests to join")}
                leading={{ icon: "invite" }}
                trailing={requests.length > 0 ? { chevron: String(requests.length) } : "chevron"}
                onClick={() => setRequestsOpen(true)}
              />
            )}
            {/* What the room keeps pinned, how many at the row's end, as in Element X: the list
                the conversation's pin opens. Only where something is. */}
            {onPinned && pinned !== undefined && pinned > 0 && (
              <ListRow title={t("Show the pinned messages")} headline={t("Pinned messages")} leading={{ icon: "pin" }} trailing={{ chevron: String(pinned) }} onClick={onPinned} />
            )}
            {/* The polls asked here, ongoing and ended, as Element X lists them. */}
            <ListRow title={t("Show the polls")} headline={t("Polls")} leading={{ icon: "poll" }} trailing="chevron" onClick={() => setPage("polls")} />
            <ListRow title={t("Show the files")} headline={t("Files")} leading={{ icon: "file" }} trailing="chevron" onClick={() => setPage("files")} />
            {onThread && (
              <ListRow title={t("Show the threads")} headline={t("Threads")} leading={{ icon: "thread" }} trailing="chevron" onClick={() => setPage("threads")} />
            )}
            {/* The room's own emoji and stickers (MSC2545), how many packs at the row's end:
                where it holds any, or for who may make one (RoomPacks.tsx). */}
            {packs && (packs.packs.length > 0 || packs.may_change) && (
              <ListRow
                title={t("Show the emoji and stickers")}
                headline={t("Emoji and stickers")}
                leading={{ icon: "sticker" }}
                trailing={{ chevron: String(packs.packs.length) }}
                onClick={() => setPage("packs")}
              />
            )}
            {/* A conversation between two goes by the other person's name, and is not run. */}
            {!room.is_direct && (
              <>
                <ListRow title={t("Show who may join and read")} headline={t("Security & privacy")} leading={{ icon: "lock" }} trailing="chevron" onClick={() => setPage("settings")} />
                <ListRow title={t("Show who may do what")} headline={t("Roles & permissions")} leading={{ icon: "shield" }} trailing="chevron" onClick={() => setPage("roles")} />
              </>
            )}
            {/* With developer mode on: what the room is made of, read-only (Sources.tsx). */}
            {developer && <ListRow title={t("Show the developer tools")} headline={t("Developer tools")} leading={{ icon: "code" }} trailing="chevron" onClick={() => setPage("developer")} />}
          </nav>
          {/* The account's default and the three choices for this room, as in its menu.
              Each row is a button that chooses at once. */}
          <div className="room-info-rows">
            <SectionHeader id={hearingHead} title={t("Notifications")} level={4} />
            <div role="radiogroup" aria-labelledby={hearingHead} className="room-info-choices">
              {hearingChoices(hearing.inherited).map(([how, says]) => (
                <ListRow
                  key={how}
                  role="radio"
                  aria-checked={hearing.choice === how}
                  headline={says}
                  wrap={how === "default"}
                  leading={{ radio: { checked: hearing.choice === how } }}
                  onClick={() => hearing.choose(how)}
                />
              ))}
            </div>
            {hearing.problem && <ErrorText className="inset" text={hearing.problem.text} assertive={!hearing.problem.retry} onRetry={hearing.problem.retry} />}
          </div>
          <div className="room-info-rows">
            {/* Kept among the favourites, as in Element X: a switch, as in the room's menu in
                the list an entry. */}
            <ListRow headline={t("Favourite")} leading={{ icon: "favourite" }} trailing={{ switch: { on: favourite, onChange: chooseFavourite } }} />
            {favouriteProblem && <ErrorText className="inset" text={favouriteProblem} assertive />}
            <ListRow headline={unread ? t("Mark as read") : t("Mark as unread")} leading={{ icon: unread ? "read" : "unread" }} onClick={markUnread} />
            <ListRow headline={t("Export conversation")} leading={{ icon: "download" }} onClick={() => setExporting(true)} />
            {/* To those who run the server, as Element X has it; nobody in it is told. */}
            {room.membership === "joined" && (
              <ListRow headline={t("Report room")} leading={{ icon: "report" }} danger onClick={() => setReporting(true)} />
            )}
            <ListRow headline={t("Leave room")} leading={{ icon: "leave" }} danger onClick={onLeave} />
          </div>
          {/* What the room is to the server, for those who need it (a bug report, a bot): its
              ID, which a click copies, as Element's advanced settings have it. */}
          <div className="room-info-rows">
            <SectionHeader title={t("Advanced")} level={4} />
            <ListRow title={t("Copy")} headline={t("Room ID")} supporting={<span className="room-id">{room.id}</span>} leading={{ icon: "hash" }} onClick={() => copy(room.id, t("Room ID copied."))} />
          </div>
          {requestsOpen && mayLetIn && <JoinRequestsDialog client={client} roomId={room.id} requests={requests} keptWhenEmpty onClose={() => setRequestsOpen(false)} />}
          {exporting && <ExportDialog client={client} roomId={room.id} roomName={room.name || t("Unnamed room")} onClose={() => setExporting(false)} />}
          {reporting && <ReportRoomDialog client={client} room={room} onClose={() => setReporting(false)} onSaid={onSaid} />}
          {editing && details && <EditRoom client={client} roomId={room.id} details={details} onDone={() => setEditing(false)} />}
        </>
      )}
      {/* The people before the room's details: as many rows as the room counts. (Threads and
          the settings wait in their own way.) */}
      {page === "people" && !details && (
        <LoadingRows className="outset" count={Math.min(Math.max(room.member_count, 1), PEOPLE_WAITING)} words={t("Loading people…")} />
      )}
      {page === "people" && details && <PeoplePage client={client} details={details} onPerson={onPerson} />}
      {page === "files" && <FilesPage client={client} room={room} onJump={onJump} onForward={onForward} />}
      {page === "polls" && <PollsPage client={client} room={room} onJump={onJump} />}
      {page === "threads" && onThread && <ThreadsPage client={client} roomId={room.id} onThread={onThread} />}
      {/* How the room is run: the name, topic and picture are changed on its info, as on Android. */}
      {page === "settings" && <RoomSettingsSection client={client} roomId={room.id} onOpenRoom={onOpenRoom} />}
      {page === "roles" && <RoomSettingsSection client={client} roomId={room.id} part="roles" />}
      {page === "developer" && <DeveloperPage client={client} roomId={room.id} />}
      {page === "packs" && <PacksPage client={client} roomId={room.id} onShare={share} />}
      </div>
    </aside>
  );
}

/**
 * How much is heard of a room, once the core has said (`now`), and the way to choose it: the
 * choice shown at once and kept by the server, what holds asked for again once it is,
 * whenever it is chosen in the room's menu in the list, and whenever sync brings the
 * account's rules (a choice made on another device; one made here that the core learnt of
 * only later). What could not be had is said, with "Try again" where the asking failed.
 */
function useHearing(client: Client, room: RoomSummary) {
  const roomId = room.id;
  const [now, setNow] = useState(() => hearingOf());
  const [problem, setProblem] = useState<{ text: string; retry?: () => void }>();
  // Asked again by "Try again".
  const [retried, setRetried] = useState(0);
  // (An answer about a room that is no longer the one shown is dropped.)
  const about = useRef<string | null>(null);
  // Which question was asked last: only its answer is taken, and a choice made since makes
  // every answer still on its way an old one.
  const asked = useRef(0);
  // How many choices made here are on their way to the server. Meanwhile what sync brings is
  // not asked about: a choice can take the rules through a step between the two (mute, say,
  // is taken away before mentions are put in), which would show for a moment.
  const choosing = useRef(0);
  const ask = useCallback(() => {
    const question = ++asked.current;
    return client.tending(roomId).then(
      (tending) => {
        if (question !== asked.current || about.current !== roomId) return;
        // Keep a failed choice visible even when the lookup succeeds.
        setNow(hearingOf(tending));
        setProblem((last) => last?.retry ? undefined : last);
      },
      (e) => {
        if (question !== asked.current || about.current !== roomId) return;
        const text = e instanceof Error ? e.message : String(e);
        setProblem((last) => last && !last.retry ? last : { text, retry: () => setRetried((n) => n + 1) });
      },
    );
  }, [client, roomId]);
  useEffect(() => {
    about.current = roomId;
    setNow(hearingOf());
    setProblem(undefined);
    void ask();
    const off = onHeard(roomId, () => {
      setProblem(undefined);
      void ask();
    });
    const offRules = client.onHearing(() => choosing.current === 0 && void ask());
    return () => {
      about.current = null;
      asked.current++;
      off();
      offRules();
    };
  }, [ask, client, roomId, room.group_notifications, room.is_encrypted, retried]);
  const save = async (change: Promise<unknown>) => {
    asked.current++;
    choosing.current++;
    setProblem(undefined);
    try {
      await change;
    } catch (e) {
      if (about.current !== roomId || choosing.current !== 1) return;
      setNow(now);
      setProblem({ text: e instanceof Error ? e.message : String(e) });
      // Sync may have brought a new default while the change was on its way.
      // A failure has no onHeard to ask for it.
      void ask();
    } finally {
      choosing.current--;
    }
  };
  const choose = (how: HearingChoice) => {
    if (how === now.choice) return;
    setNow({ ...now, choice: how, effective: how === "default" ? now.inherited : how });
    void save(hear(client, roomId, how));
  };
  // An unmute can return to the default or set a room rule. As for any choice, onHeard
  // asks which one the server kept.
  const [unmuting, setUnmuting] = useState(false);
  const unmuteNow = () => {
    if (now.effective !== "mute") return;
    setUnmuting(true);
    void save(unmute(client, roomId)).finally(() => {
      if (about.current === roomId) setUnmuting(false);
    });
  };
  return { ...now, problem, choose, unmute: unmuteNow, unmuting };
}

/**
 * One of the round buttons at the head of a room's info, as Element X has them: its drawing on
 * a tonal circle, its name under it, the two one button (the attach panel's, AttachPanel.tsx).
 * `title` says more of what it does where its name is short ("Call": "Join the call").
 */
export function HeadAction({ icon, label, title, disabled, onClick }: { icon: IconName; label: string; title?: string; disabled?: boolean; onClick: () => void }) {
  return (
    <button type="button" className="attach-button head-action" title={title} disabled={disabled} onClick={onClick}>
      <span className="attach-round">
        <Icon name={icon} />
      </span>
      <span className="attach-label">{label}</span>
    </button>
  );
}

/**
 * The room's threads, those with the latest answers first, as Element has them: each by the
 * message it hangs under, with how many answers it holds and the latest of them where that
 * can be read; a row of three lines with the picture of who began it, as on Android. A click
 * opens it beside the conversation.
 */
function ThreadsPage({ client, roomId, onThread }: { client: Client; roomId: string; onThread: (eventId: string) => void }) {
  const [threads, setThreads] = useState<RoomThread[]>();
  const [problem, setProblem] = useState<string>();
  // Asked again by "Try again" after a failure.
  const [asked, setAsked] = useState(0);
  useEffect(() => {
    let current = true;
    setThreads(undefined);
    setProblem(undefined);
    client.roomThreads(roomId).then(
      (all) => current && setThreads(all),
      (e) => {
        if (!current) return;
        setProblem(e instanceof Error ? e.message : String(e));
        setThreads([]);
      },
    );
    return () => {
      current = false;
    };
  }, [client, roomId, asked]);
  if (!threads) return <LoadingRows className="outset" shape="three-line" count={LIST_WAITING} words={t("Loading threads…")} />;
  return (
    <>
      {problem && <ErrorText text={problem} onRetry={() => setAsked((n) => n + 1)} />}
      {threads.length === 0 && !problem && <EmptyState size="page" icon="thread" text={t("No threads in this room yet.")} />}
      {/* (Reaching over the panel's padding, as the people's list does.) */}
      <ul className="room-threads outset" aria-label={t("Threads")}>
        {threads.map((thread) => {
          const sender = thread.sender.display_name ?? localpart(thread.sender.user_id);
          const by = thread.latest_sender ? (thread.latest_sender.display_name ?? localpart(thread.latest_sender.user_id)) : undefined;
          const said = thread.latest_text ? oneLine(thread.latest_text) : undefined;
          const latest = said && by ? `${by}: ${said}` : said;
          return (
            <li key={thread.root_event_id}>
              <ListRow
                title={t("Open the thread")}
                headline={sender}
                supporting={oneLine(thread.text)}
                thirdLine={[thread.replies === 1 ? t("1 reply") : t("{n} replies", { n: thread.replies }), latest].filter(Boolean).join(" · ")}
                leading={{ avatar: { client, id: thread.sender.user_id, url: thread.sender.avatar_url, name: sender } }}
                preview
                onClick={() => onThread(thread.root_event_id)}
              />
            </li>
          );
        })}
      </ul>
    </>
  );
}

/**
 * The people of a room, found by name, in groups by what they may do here and with those
 * banned, as on Android: a click on someone shows them, with what can be done about them.
 */
export function PeoplePage({ client, details, space = false, onPerson }: { client: Client; details: RoomDetails; space?: boolean; onPerson: (userId: string) => void }) {
  const [sought, setSought] = useState("");
  const groups = groupsOf(details.members, details.banned, sought);
  // Someone who comes, goes or is found by name: the rest go to their new places (motion.ts).
  const listed = useRef<HTMLUListElement>(null);
  useListMotion(listed);
  return (
    <section className="members">
      <SearchField value={sought} onChange={setSought} placeholder={space ? t("Find someone") : t("Find someone in this room")} />
      {/* Reaching over the panel's padding, so that the pictures and the headers' words
          stand in line with the search field's edge. */}
      <ul className="outset" aria-label={t("People")} ref={listed}>
        {groups.map(([group, rows]) => (
          <Fragment key={group}>
            <li data-flip={`group ${group}`}>
              <SectionHeader title={group} count={rows.length} level={4} />
            </li>
            {rows.map((row) => {
              const name = row.display_name ?? localpart(row.user_id);
              return (
                <li key={`${group} ${row.user_id}`} data-flip={row.user_id}>
                  <ListRow
                    title={t("About {name}", { name })}
                    headline={name}
                    supporting={row.user_id}
                    leading={{ avatar: { client, id: row.user_id, url: row.avatar_url, name } }}
                    trailing={row.note ? { meta: row.note } : undefined}
                    onClick={() => onPerson(row.user_id)}
                  />
                </li>
              );
            })}
          </Fragment>
        ))}
      </ul>
      {/* A list that is not whole yet ends in a loader, as more rows will come there. */}
      {!details.members_complete && <LoadingInline className="outset" words={t("Fetching the full list…")} />}
      {sought.trim() && groups.length === 0 && <EmptyState className="outset" text={t("Nobody here by that name.")} />}
    </section>
  );
}

/**
 * The room's topic under its name: a long one folded to its first lines (three, styles.css),
 * with the way to the rest and back under it, as Element X has it. One that fits shows whole,
 * with no way.
 */
export function FoldedTopic({ topic }: { topic: string }) {
  const [unfolded, setUnfolded] = useState(false);
  // Whether it is longer than the lines it is folded to: measured as it is laid out folded,
  // and again as the panel's width changes.
  const [long, setLong] = useState(false);
  const shown = useRef<HTMLParagraphElement>(null);
  useEffect(() => {
    setUnfolded(false);
  }, [topic]);
  useEffect(() => {
    const element = shown.current;
    if (!element || unfolded) return;
    const measure = () => setLong(element.scrollHeight > element.clientHeight + 1);
    measure();
    const watching = new ResizeObserver(measure);
    watching.observe(element);
    return () => watching.disconnect();
  }, [topic, unfolded]);
  return (
    <>
      {/* The addresses in it are links, as in a message: each shows where it leads. (The keys
          can reach one below the fold: then all of it is shown.) */}
      <p
        ref={shown}
        className={unfolded ? "muted room-info-topic" : "muted room-info-topic folded"}
        onFocus={(e) => long && e.target.matches(":focus-visible") && setUnfolded(true)}
      >
        <MessageText text={topic} />
      </p>
      {long && (
        <button type="button" className="link room-info-topic-fold" aria-expanded={unfolded} onClick={() => setUnfolded((now) => !now)}>
          {unfolded ? t("Show less") : t("Show more")}
        </button>
      )}
    </>
  );
}

/**
 * The polls asked in the room, as Element X lists them: those still open, then those that have
 * ended, each the latest first, with who asked and when; a click goes to the poll in the
 * conversation. As the files are found: a page of history at a time, and further back when
 * asked, with a way to that at the end while there is more.
 */
function PollsPage({ client, room, onJump }: { client: Client; room: RoomSummary; onJump: (eventId: string) => void }) {
  const [polls, setPolls] = useState<RoomPoll[]>();
  const [more, setMore] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  // An answer about a room that is no longer the one shown is dropped.
  const asking = useRef(room.id);
  asking.current = room.id;
  const load = useCallback(
    (from?: string) => {
      const about = room.id;
      setBusy(true);
      setProblem(undefined);
      client
        .roomPolls(about, from)
        .then(
          (found) => {
            if (asking.current !== about) return;
            setPolls((now) => (from ? [...(now ?? []), ...found.polls] : found.polls));
            setMore(found.more);
          },
          (e) => asking.current === about && setProblem(e instanceof Error ? e.message : String(e)),
        )
        .finally(() => asking.current === about && setBusy(false));
    },
    [client, room.id],
  );
  useEffect(() => {
    setPolls(undefined);
    setMore(null);
    load();
  }, [load]);
  // What is found further back comes in under what was there (motion.ts).
  const listed = useRef<HTMLUListElement>(null);
  useListMotion(listed);
  const groups: [string, RoomPoll[]][] = [
    [t("Ongoing"), (polls ?? []).filter((poll) => !poll.ended)],
    [t("Ended"), (polls ?? []).filter((poll) => poll.ended)],
  ];
  return (
    <>
      {/* (What could not be had at first is asked for again; further back, from where it was.) */}
      {problem && <ErrorText text={problem} assertive onRetry={!busy && (!polls || more) ? () => load(polls ? (more ?? undefined) : undefined) : undefined} />}
      {!polls && !problem && <LoadingRows className="outset" count={LIST_WAITING} words={t("Looking for polls…")} />}
      {polls && polls.length === 0 && (
        <EmptyState
          size="page"
          icon="poll"
          text={more ? t("No polls among the latest messages.") : t("No polls in this room yet.")}
          action={more ? { label: busy ? t("Looking…") : t("Look further back"), disabled: busy, onClick: () => load(more) } : undefined}
        />
      )}
      {polls && polls.length > 0 && (
        // (Reaching over the panel's padding, as the people's list does.)
        <ul className="room-polls outset" aria-label={t("Polls")} ref={listed}>
          {groups.map(
            ([group, inIt]) =>
              inIt.length > 0 && (
                <Fragment key={group}>
                  <li data-flip={`group ${group}`}>
                    <SectionHeader title={group} count={inIt.length} level={4} />
                  </li>
                  {inIt.map((poll) => (
                    <li key={poll.event_id} data-flip={poll.event_id}>
                      <ListRow
                        title={t("Show in conversation")}
                        headline={poll.question}
                        supporting={`${poll.sender.display_name ?? localpart(poll.sender.user_id)} · ${dayLabel(poll.timestamp)}`}
                        leading={{ icon: "poll" }}
                        onClick={() => onJump(poll.event_id)}
                      />
                    </li>
                  ))}
                </Fragment>
              ),
          )}
        </ul>
      )}
      {polls && polls.length > 0 && more && (
        <button type="button" className="link" disabled={busy} onClick={() => load(more)}>
          {busy ? t("Looking…") : t("Look further back")}
        </button>
      )}
    </>
  );
}

type MediaBody = Extract<EventBody, { type: "media" }>;

/** The files of a list the other way round: the oldest message first, and several of one message in the order they were sent in. */
function oldestFirst(files: RoomFile[]): RoomFile[] {
  const messages: RoomFile[][] = [];
  for (const file of files) {
    const last = messages.at(-1);
    if (last?.[0]?.event_id === file.event_id) last.push(file);
    else messages.push([file]);
  }
  return messages.reverse().flat();
}

const KIND = { image: t("Picture"), video: t("Video"), audio: t("Sound"), file: t("File") };

/**
 * Every picture, video, sound and file sent into the room, latest first, as the core finds
 * them: a page of history at a time, and further back when asked. By the month they were sent
 * in; all of them in a list, or the pictures and videos alone in a grid.
 */
function FilesPage({ client, room, onJump, onForward }: { client: Client; room: RoomSummary; onJump: (eventId: string) => void; onForward: (file: GalleryItem) => void }) {
  const [grid, setGrid] = useState(false);
  const panel = useId();
  const allTab = useId();
  const mediaTab = useId();
  const [viewing, setViewing] = useState<string>();
  // Others' pictures and videos that wait to be asked for: listed without their small picture
  // until asked for, here or in the conversation (one list for the account, pictures.ts).
  const { asked, ask } = useContext(MediaAskedContext);
  const hideOthers = useMediaHidden(room.id, false);
  const hidden = (file: RoomFile) =>
    hideOthers && file.sender.user_id !== client.userId && !asked.has((file.body as MediaBody).source);
  // The choice of when pictures show, offered once by the latest picture or video listed that
  // waits, until it is made (MediaOffer.tsx), as in the conversation.
  const offered = useMediaOffered();
  const [files, setFiles] = useState<RoomFile[]>();
  const [more, setMore] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  // An answer about a room that is no longer the one shown is dropped.
  const asking = useRef(room.id);
  asking.current = room.id;
  const load = useCallback(
    (from?: string) => {
      const about = room.id;
      setBusy(true);
      setProblem(undefined);
      client
        .roomFiles(about, from)
        .then(
          (found) => {
            if (asking.current !== about) return;
            setFiles((now) => (from ? [...(now ?? []), ...found.files] : found.files));
            setMore(found.more);
          },
          (e) => asking.current === about && setProblem(e instanceof Error ? e.message : String(e)),
        )
        .finally(() => asking.current === about && setBusy(false));
    },
    [client, room.id],
  );
  useEffect(() => {
    setFiles(undefined);
    setViewing(undefined);
    setMore(null);
    load();
  }, [load]);
  // (Both tabs show what was found so far: a page may hold no picture or video at all.)
  const media = files?.filter(({ body }) => body.type === "media" && (body.media === "image" || body.media === "video"));
  const shown = grid ? media : files;
  // Files are listed newest first. In the viewer, left always goes to newer media.
  const gallery: GalleryItem[] = [];
  if (viewing && media) {
    for (const file of oldestFirst(media)) {
      const body = file.body as MediaBody;
      if (hidden(file)) continue;
      gallery.push({
        id: file.id,
        eventId: file.event_id,
        body,
        label: fileTitle(body, file.words),
        caption: body.text ? fileTitle(body, file.words) : file.together === null ? undefined : oneLine(file.together),
        from: {
          id: file.sender.user_id,
          name: file.sender.display_name ?? localpart(file.sender.user_id),
          avatar: file.sender.avatar_url,
          timestamp: file.timestamp,
        },
      });
    }
  }
  const offerBy = offered ? media?.find(hidden)?.id : undefined;
  const name = room.name || t("Unnamed room");
  // What is found further back comes in under what was there (motion.ts).
  const listed = useRef<HTMLUListElement>(null);
  useListMotion(listed);
  // Each month once, over all that was found, also where a message reached the server late;
  // within it, as the server has them.
  const months = new Map<string, RoomFile[]>();
  for (const file of shown ?? []) {
    const month = monthOf(file.timestamp);
    const sent = months.get(month);
    if (sent) sent.push(file);
    else months.set(month, [file]);
  }
  return (
    <>
      <div
        className="tabs files-tabs outset"
        role="tablist"
        aria-label={t("Files")}
        onKeyDown={(event) => {
          if (event.key !== "ArrowLeft" && event.key !== "ArrowRight" && event.key !== "Home" && event.key !== "End") return;
          event.preventDefault();
          const next = event.key === "Home" ? false : event.key === "End" ? true : !grid;
          setGrid(next);
          document.getElementById(next ? mediaTab : allTab)?.focus();
        }}
      >
        <button type="button" role="tab" id={allTab} aria-controls={panel} aria-selected={!grid} tabIndex={grid ? -1 : 0} onClick={() => setGrid(false)}>
          {t("All")}
        </button>
        <button type="button" role="tab" id={mediaTab} aria-controls={panel} aria-selected={grid} tabIndex={grid ? 0 : -1} onClick={() => setGrid(true)}>
          {t("Pictures and videos")}
        </button>
      </div>
      <div role="tabpanel" className="files-panel" id={panel} aria-labelledby={grid ? mediaTab : allTab}>
        {/* (What could not be had at first is asked for again; further back, from where it was.) */}
        {problem && <ErrorText text={problem} assertive onRetry={!busy && (!files || more) ? () => load(files ? (more ?? undefined) : undefined) : undefined} />}
        {!files && !problem && (
          <div className="outset">
            {/* (The first month's place, so that the rows do not move as they come.) */}
            <div className="section-header" aria-hidden="true">&nbsp;</div>
            <LoadingRows shape="thumbnail" count={LIST_WAITING} words={t("Looking for files…")} />
          </div>
        )}
        {shown && shown.length === 0 && (
          <EmptyState
            size="page"
            icon={grid ? "gallery" : "file"}
            text={
              !more && files?.length === 0 ? t("Nothing has been shared here yet.")
                : grid ? t("No pictures or videos among the latest messages.")
                : t("No files among the latest messages.")
            }
            action={more ? { label: busy ? t("Looking…") : t("Look further back"), disabled: busy, onClick: () => load(more) } : undefined}
          />
        )}
        {shown && shown.length > 0 && (
          // (Reaching over the panel's padding, as the people's list does.)
          <ul className={grid ? "room-files media-grid" : "room-files outset"} aria-label={grid ? t("Pictures and videos") : t("Files")} ref={listed}>
            {Array.from(months, ([month, sent]) => (
              <Fragment key={month}>
                <li className="file-month">
                  <SectionHeader title={month} level={4} />
                </li>
                {sent.map((file) => (
                  <Fragment key={file.id}>
                    <li data-flip={`${grid ? "tile" : "row"} ${file.id}`}>
                      <FileEntry
                        client={client}
                        file={file}
                        grid={grid}
                        hidden={hidden(file)}
                        onView={() => {
                          if (hidden(file)) ask((file.body as MediaBody).source);
                          setViewing(file.id);
                        }}
                        onJump={onJump}
                      />
                    </li>
                    {file.id === offerBy && (
                      <li className="media-offer-row">
                        <MediaOffer
                          client={client}
                          focusAfter={() => listed.current?.querySelector<HTMLElement>(`:scope > [data-flip$="${CSS.escape(file.id)}"] :is(.list-row, .room-file-tile)`)}
                        />
                      </li>
                    )}
                  </Fragment>
                ))}
              </Fragment>
            ))}
          </ul>
        )}
        {shown && shown.length > 0 && more && (
          <button type="button" className="link" disabled={busy} onClick={() => load(more)}>
            {busy ? t("Looking…") : t("Look further back")}
          </button>
        )}
      </div>
      {viewing && (
        <Gallery
          client={client}
          roomId={room.id}
          items={gallery}
          current={viewing}
          onChange={setViewing}
          backTo={name}
          onMessage={(eventId, forward) => (forward ? onForward(forward) : onJump(eventId))}
        />
      )}
    </>
  );
}

/**
 * One file, as on Android: in the grid a square of what it shows, with a mark on a video; in
 * the list a row of two lines with its thumbnail (or a drawing of what it is), its name, and
 * what it is, who sent it and when, and under its words the way to its message. A click opens a
 * picture or video and saves anything else.
 */
function FileEntry({ client, file, grid, hidden, onView, onJump }: {
  client: Client;
  file: RoomFile;
  grid: boolean;
  hidden: boolean;
  onView: () => void;
  onJump: (eventId: string) => void;
}) {
  const body = file.body as MediaBody;
  const [failed, setFailed] = useState(false);
  const picture = body.media === "image";
  const small = useMedia(client, hidden ? undefined : body.thumbnail ?? (picture ? body.source : undefined), body.thumbnail ? undefined : body.mime);
  const sender = file.sender.display_name ?? localpart(file.sender.user_id);
  const open = () => {
    setFailed(false);
    if (picture || body.media === "video") onView();
    else download(client, body.source, body.filename, body.mime).catch(() => setFailed(true));
  };
  const label = picture ? t("Show picture: {label}", { label: body.filename })
    : body.media === "video" ? t("Show video: {label}", { label: body.filename })
    : t("Save: {name}", { name: body.filename });
  const thumbnail = !hidden && small && small !== "failed" ? <img src={small} alt="" /> : undefined;
  if (grid) {
    const words = `${label} · ${sender} · ${dayLabel(file.timestamp)}`;
    return (
      <button type="button" className="room-file-tile" aria-label={words} title={words} onClick={open}>
        {hidden ? <Icon name="eye-off" /> : (thumbnail ?? (picture && <Icon name="gallery" />))}
        {!hidden && !picture && <span className="file-play"><Icon name="play" /></span>}
      </button>
    );
  }
  return (
    <div className="room-file-row">
      <ListRow
        title={label}
        headline={body.filename}
        supporting={
          failed
            ? t("Could not be loaded. Click to try again.")
            : `${KIND[body.media]}${body.size != null ? `, ${fileSize(body.size)}` : ""} · ${sender} · ${dayLabel(file.timestamp)}`
        }
        leading={{
          thumbnail: (
            <span className="room-file-thumb">
              {thumbnail ?? <Icon name={body.media === "audio" ? "speaker" : "file"} />}
            </span>
          ),
        }}
        onClick={open}
      />
      <IconButton icon="thread" label={t("Show in conversation")} onClick={() => onJump(file.event_id)} />
    </div>
  );
}

/** The room's picture, and a way to change it for those who may. */
/** The way to give the room another picture, under its picture, for those who may. */
export function ChangePicture({ client, roomId }: { client: Client; roomId: string }) {
  const picker = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();

  async function change(file: File | undefined) {
    if (!file) return;
    setBusy(true);
    setProblem(undefined);
    try {
      const { mime, bytes } = await readFile(client, file);
      await client.setRoomPicture(roomId, mime, bytes);
    } catch (e) {
      setProblem(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <button type="button" className="link" onClick={() => picker.current?.click()} disabled={busy}>
        {busy ? t("Uploading…") : t("Change picture")}
      </button>
      <input
        ref={picker}
        type="file"
        accept="image/*"
        hidden
        onChange={(e) => {
          void change(e.target.files?.[0]);
          e.target.value = "";
        }}
      />
      {problem && <ErrorText text={problem} assertive />}
    </>
  );
}

/** The room's name and topic, to change, in a dialog of their own as on Android. What has not changed is not sent. */
export function EditRoom({ client, roomId, details, space = false, onDone }: { client: Client; roomId: string; details: RoomDetails; space?: boolean; onDone: () => void }) {
  // What it was when this opened: a field the user leaves alone is not sent, also where
  // someone else changes it meanwhile.
  const was = useRef({ name: details.name ?? "", topic: details.topic ?? "" });
  const [name, setName] = useState(details.name ?? "");
  const [topic, setTopic] = useState(details.topic ?? "");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();

  async function save(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    setProblem(undefined);
    try {
      if (details.can_rename && name.trim() !== was.current.name.trim()) {
        await client.setRoomName(roomId, name.trim());
        // (Not sent again where the topic then fails and is tried again.)
        was.current.name = name;
      }
      if (details.can_change_topic && topic.trim() !== was.current.topic.trim()) await client.setRoomTopic(roomId, topic.trim());
      onDone();
    } catch (e) {
      setProblem(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  }

  return (
    <Dialog title={t("Name and topic")} onClose={onDone}>
      <form className="stack" onSubmit={(e) => void save(e)}>
        <TextInput label={space ? t("Space name") : t("Room name")} value={name} onChange={setName} disabled={!details.can_rename} autoFocus />
        <TextInput kind="multiline" lines={4} label={t("Topic")} value={topic} onChange={setTopic} disabled={!details.can_change_topic} />
        {problem && <ErrorText text={problem} assertive />}
        <span className="dialog-actions">
          <button type="button" className="link" onClick={onDone}>
            {t("Cancel")}
          </button>
          <button type="submit" className="link" disabled={busy}>
            {busy ? t("Saving…") : t("Save")}
          </button>
        </span>
      </form>
    </Dialog>
  );
}
