import { t, tx } from "./i18n";
import { LEAVING_ACCOUNT, SuspendedBanner, suspendedWords, useSuspended } from "./account";
import { KnownRooms } from "./known-rooms";
import { type CSSProperties, type KeyboardEvent, type ReactNode, type RefObject, createContext, Fragment, memo, useContext, useEffect, useId, useLayoutEffect, useRef, useState, useMemo, useCallback } from "react";
import { createPortal } from "react-dom";
import { Avatar } from "./Avatar";
import { CallBar, CallsContext, CallStage, roomCallActions } from "./CallBar";
import { EmojiPicker, picked, quickReactions, usePickedMostOften } from "./EmojiPicker";
import { Picker, Sticker } from "./StickerPicker";
import { ReactionKey, reactionName } from "./PackPicture";
import type { Client, CommandHelp, Commanded, EventBody, ForwardedFrom, IdentityChange, Member, Mention, MessageVersion, NotSent, Person, Pins, Posting, Reader, RoomSummary, SendState, SentTo, Shield, Timeline, TimelineItem } from "./core";
import { ContextMenu, type MenuItem, type MenuPoint, menuPoint, overPage } from "./ContextMenu";
import { copyWhenReady } from "./clipboard";
import { Button } from "./Button";
import { ConfirmDialog, Dialog } from "./Dialog";
import { clockTime, dayAndTime, dayLabel, fileTitle, fullTime, inCallLine, isVisible, localpart, machineTime, messageText, narration, oneLine, readAt, senderShown, withoutEmptyDays } from "./format";
import { canRecord, download, fileKind, fileSize, NothingRecorded, playTime, readFile, type Recorded, type Recording, startRecording, useMedia, usePictureMedia } from "./media";
import { codeBlocksIn, linksInSight, MatrixLinks, MessageText, type Named, type Opened, People, URL_IN_TEXT, withScheme } from "./MessageText";
import {
  draftOf,
  keepDraft,
  keepLaidReady,
  keepMentions,
  keepSelection,
  type LaidReady,
  laidReadyIn,
  laidReadyKey,
  mentionsOf,
  restoredIn,
  selectionOf,
  takeCorrection,
  takesBack,
  toGiveBack,
  type Unsent,
  type Voiced,
} from "./drafts";
import { LinkCard, OutgoingCard, RoomContext, outgoingChoice, outgoingFrom, useOutgoing, type Outgoing } from "./LinkCard";
import { LiveLocationCard, LocationDialog, PlaceCard, SharingHere, placeTitle } from "./Places";
import { marked } from "./formatting";
import { MediaAskedContext, PictureRulesContext, useMediaHidden, waitsInMessage } from "./pictures";
import { MediaOffer, useMediaOffered } from "./MediaOffer";
import { presenceLine, statusLine, usePresence, useStatus } from "./presence";
import { changeId, folds, foldRoomChanges, type RoomChanges } from "./room-changes";
import { AskedToJoin, JoinRequests } from "./Knocking";
import { Invitation } from "./Invitation";
import { Continues, Replaced } from "./Upgrades";
import { attending, onAttention } from "./notify";
import { effectsWanted, playEffect, stopEffect } from "./effects";
import { PeoplePicker } from "./PeoplePicker";
import { PersonPanel } from "./PersonPanel";
import { useSettling } from "./LostVerification";
import { PinnedBar, pinsToShow } from "./PinnedBar";
import { type PersonAsk, PersonMenu, PersonWays } from "./PersonMenu";
import { type InfoStart, RoomInfoPanel } from "./RoomDetails";
import { RoomLock, useVerified, warnsUnencrypted } from "./RoomLock";
import { SearchPanel, type SearchState } from "./SearchPanel";
import { SmallPicture } from "./SmallPicture";
import { Gallery, type GalleryItem } from "./Viewer";
import { PictureRetry } from "./PictureRetry";
import { detailedOf, MediaDetailsDialog } from "./MediaDetails";
import { EventSourceDialog } from "./Sources";
import { developerMode } from "./developer";
import { Icon, IconButton } from "./Icon";
import { type AttachAction, AttachPanel } from "./AttachPanel";
import { hueOf, pictureId } from "./hue";
import { ListRow } from "./ListRow";
import { Toast, Toasts, useToasts } from "./Toast";
import { Unfold } from "./Unfold";
import { Banner } from "./Banner";
import { EmptyState } from "./EmptyState";
import { ErrorText, ErrorView, errorWords } from "./ErrorText";
import { LoadingInline, LoadingView, useShownAfter } from "./Loading";
import { WhoReacted } from "./WhoReacted";
import { arrive, grow } from "./motion";
import { TextInput } from "./TextInput";
import { afterSends, besideOrder, inOrder } from "./sendOrder";
import { ChooseRooms, destinations, type Sending, SentSummary } from "./SendTo";
import { useKeyboardKept, useNarrow } from "./pickerSize";
import { windowAtMost } from "./textSize";

type EventItem = Extract<TimelineItem, { kind: "event" }>;
type MediaBody = Extract<EventBody, { type: "media" }>;
type PollItem = EventItem & { body: Extract<EventBody, { type: "poll" }>; event_id: string };

/** The core's `editable` counts any response, also in a poll that keeps its results hidden. */
function editablePoll(item: EventItem, client: Client): item is PollItem {
  return item.body.type === "poll" && item.is_own && item.sender === client.userId &&
    !!item.event_id && item.actionable && item.editable && !item.body.ended;
}

/** A message to go to; a new object every time it is asked for. */
type SoughtMessage = { eventId: string };

/** Something laid ready to send: a file, or a sticker from a pack; `url` shows a picture. */
type Picked = LaidReady;

/** Give each remove button a distinct name without changing the file or sticker sent. */
function pickedForDisplay(picked: readonly Picked[]) {
  // Never show or announce a path or a name containing control characters.
  function safe(name?: string) {
    // Ignore invisible breaks and soft hyphens here, keeping joiners in emoji and words.
    return name && !/[\\/\p{Cc}\p{Bidi_Control}\p{Zl}\p{Zp}]/u.test(name) ? name.replace(/[\u00ad\u200b\ufeff]/g, "").trim() : "";
  }
  const names = picked.map((one) =>
    one.file ? safe(one.file.name) || t("file") : safe(one.sticker?.body) || safe(one.sticker?.name) || t("picture"),
  );
  // Number the whole queue on a tie, even if a literal name already ends in "(1)".
  const numbered = new Set(names.map((name) => name.normalize().toLowerCase().replace(/\s+/g, " "))).size !== names.length;
  return picked.map((one, index) => {
    const name = names[index]!;
    const remove = t("Remove {name}", { name: numbered ? `${name} (${index + 1})` : name });
    return { one, name, remove };
  });
}

/** What was recorded, as it lies ready in the conversation: to be listened to, and then sent or deleted. */
function layReady({ name, mime, bytes, duration, waveform }: Recorded): Picked {
  return { key: laidReadyKey(), file: new File([bytes as BlobPart], name, { type: mime }), voice: { duration, waveform: [...waveform] } };
}

/** What the composer is writing: a new message, an answer to one, or a change to one's own. */
type Draft =
  | { kind: "new" }
  | { kind: "reply"; to: EventItem }
  /** `words`: those to begin with, of a correction that could not be sent; else the message's own. */
  | { kind: "edit"; item: EventItem; words?: string };

/** How many loads of older messages a search result is looked for before giving up. */
const SEEK_LOADS = 40;
/** How many loads of older messages are tried before a room is opened at the message instead. */
const SEEK_LOADS_AT_HAND = 2;
/** How new a message must be to play its effect as it arrives: not one of a backlog. */
const EFFECT_FRESH = 60_000;
/** How long a message is still waited for once there is nothing older to load. */
const SEEK_GRACE = 1500;
/**
 * How long it is waited for after the last of the loads at hand, before the room is opened
 * at it instead: what was loaded shows a moment later. (It was SEEK_GRACE too, which made
 * every result from further back a second and a half slower than it needed to be.)
 */
const SEEK_SETTLE = 300;
/**
 * How long after a load of older messages failed it is tried again by itself; after each
 * failure in a row twice as long, up to the most.
 */
const OLDER_AGAIN_AFTER = 1000;
const OLDER_AGAIN_AT_MOST = 15_000;
/**
 * How long after a load of older messages is answered what it brought may still come in, the
 * place being kept meanwhile: its answer and its messages come by separate ways.
 */
const OLDER_SHOWS_WITHIN = 1000;
/**
 * How long after a load of older messages is answered the next may begin though nothing new
 * has been drawn at the top since (see `unseen` in Messages): a stretch of history can hold
 * nothing that is shown, and what a load brought can have been drawn before its answer came.
 * (As long as Android waits after every load.)
 */
const OLDER_DRAWN_WITHIN = 300;
/**
 * The most messages that come in at once and still come in one by one, rising into place:
 * more than that is a backlog (back after a while away), and is simply there.
 */
const ARRIVING_AT_ONCE = 5;
/**
 * How long after a conversation first shows messages what comes is still part of its
 * loading (what the server had that this device did not yet), and is simply there.
 */
const LOADING_SETTLES = 1000;
/**
 * The tail window: how many items of the conversation are drawn at its end, which is where a
 * reader stays. What is loaded above them is not on the page until the reader goes up to it:
 * every update of a busy room cost the page in proportion to the rows drawn (57 ms of the main
 * thread per update with some 960 of them, 24 with 160; 25,000 elements against 4,000),
 * and a room left open keeps everything that comes. As new messages come at the end, up to
 * twice as many are drawn before those above the last WINDOW are let go again. (Android's
 * LazyColumn and iOS's LazyVStack draw only what is near the screen anyway.)
 */
const WINDOW = 60;
/** How many more items are drawn above those drawn as the reader comes near their top. */
const WINDOW_STEP = 40;
/**
 * How much higher, in pixels, what stays drawn at the end must be than the view, for the rows
 * above it to be let go: a reader at the end is then far enough from the top of what is drawn
 * not to have more drawn at once (a room of one-line messages on a very tall screen).
 */
const WINDOW_SPARE = 600;

/** Whether the window is so narrow that a panel beside the conversation covers it (styles.css, 60rem). */
const isNarrow = () => windowAtMost(60);

/**
 * Brings what opens under a message wholly into view, as it opens: under the last message it
 * would open below the edge, behind the box to write in, and the list moves up to show it.
 * Only then: it is given as a `ref`, and React calls a ref again whenever it is another
 * function, as one written in its place is at every drawing. So it was, and the conversation
 * went back to a message's reactions left open further up whenever it was drawn anew, which
 * coming near its end by the wheel does, and the button that leads to the latest message
 * does: the view leapt back up against the wheel, and the button did nothing.
 */
const showWhole = (opened: HTMLElement | null) => opened?.scrollIntoView({ block: "nearest" });

/**
 * The reactions one touch away, under a message: the emoji picked most often, then the usual
 * ones (`quickReactions`), as they were when the row opened; and after them the way to any
 * other, from all there are.
 */
function QuickReactions({
  client,
  opener,
  onReact,
  onMore,
  onClose,
}: {
  client: Client;
  /** The button that opened them, which closes them too. */
  opener: RefObject<HTMLButtonElement | null>;
  onReact: (key: string) => void;
  onMore: (at: DOMRect) => void;
  onClose: () => void;
}) {
  const offered = quickReactions(usePickedMostOften(client));
  const row = useRef<HTMLSpanElement | null>(null);
  const close = useRef(onClose);
  close.current = onClose;
  // As the window with all of them (EmojiPicker.tsx): gone with Escape or a click beside them.
  // (Not while that window, opened from here, lies over them: the key and the click are its.)
  useEffect(() => {
    const covered = () => document.querySelector(".emoji-picker, dialog[open]") !== null;
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key !== "Escape" || covered()) return;
      e.stopPropagation();
      if (row.current?.contains(document.activeElement)) opener.current?.focus();
      close.current();
    };
    const onPointer = (e: PointerEvent) => {
      const at = e.target as Node;
      if (covered() || row.current?.contains(at) || opener.current?.contains(at)) return;
      close.current();
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("pointerdown", onPointer, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("pointerdown", onPointer, true);
    };
  }, [opener]);
  return (
    <span
      className="reactions"
      role="group"
      aria-label={t("Pick a reaction")}
      ref={(opened) => {
        if (opened && !row.current) showWhole(opened);
        row.current = opened;
      }}
    >
      {offered.map((key) => (
        <button key={key} className="reaction" aria-label={t("React with {key}", { key })} onClick={() => onReact(key)}>
          {key}
        </button>
      ))}
      <button className="reaction" aria-label={t("More reactions")} title={t("More reactions")} onClick={(e) => onMore(e.currentTarget.getBoundingClientRect())}>
        <Icon name="more" />
      </button>
    </span>
  );
}

export function RoomView({
  client,
  ownProfile,
  room,
  search,
  onSearch,
  chats,
  onChat,
  found,
  onFound,
  onBack,
  onOpenRoom,
  onCommand,
  notices,
  listButton,
}: {
  client: Client;
  ownProfile?: Person;
  room: RoomSummary;
  /** Where the list beside the conversation is hidden: the way to bring it back, first in the bar. */
  listButton?: ReactNode;
  /**
   * What the list says over itself about the whole app (no connection, a call elsewhere):
   * shown over the conversation as well where the list is out of sight, as on Android.
   */
  notices?: ReactNode;
  /** Called when a command written here, such as "/nick", was done. */
  onCommand: () => void;
  /** The search that is going on, in this room or in all of them. */
  search?: SearchState;
  onSearch: (change: (search?: SearchState) => SearchState | undefined) => void;
  /** The conversations whose name has what the search looks for (its Chats), and how one is opened. */
  chats?: RoomSummary[];
  onChat?: (roomId: string) => void;
  /** A message of this room to go to first: one a search found from another room, or a link
   * names; a new object every time it is asked for, also for the same message once more. */
  found?: { eventId: string };
  /** Called to go to a found message in another room. */
  onFound: (roomId: string, eventId: string) => void;
  onBack: (toResults?: boolean) => void;
  /** Called to go to another room, such as the conversation with someone looked at here. */
  onOpenRoom: (roomId: string) => void;
}) {
  const calls = useContext(CallsContext);
  const suspended = useSuspended();
  const callActions = roomCallActions(calls, room, suspended);
  const [asking, setAsking] = useState<"invite" | "leave">();
  // Every command there is, while it is shown after "/help".
  const [help, setHelp] = useState<CommandHelp[]>();
  // A search belongs here if it is across all conversations or was begun in this one.
  const searching = search && (search.everywhere || search.roomId === room.id) ? search : undefined;
  // What is shown beside the conversation: someone, by Matrix ID, or the search. A search
  // across all conversations comes along from the room it was last looked at in, unless
  // the panel would cover the found message it has just led to.
  const [panel, setSide] = useState<{ person: string; ask?: { what: PersonAsk } } | { thread: string; sought?: SoughtMessage } | "search" | "search-result" | "pinned" | "info" | undefined>(() => {
    if (!searching?.everywhere) return undefined;
    return found && isNarrow() ? "search-result" : "search";
  });
  // On a narrow screen the message takes the panel's place until Back is pressed.
  const side = panel === "search-result" ? undefined : panel;
  // Asked for from outside while this room is open ("Search messages" beside the room
  // list): the panel comes up here.
  const everywhere = searching?.everywhere === true;
  useEffect(() => {
    if (everywhere) setSide((now) => (now === "search" || (found && isNarrow()) ? now : "search"));
  }, [everywhere]);
  // The found message to go to in the conversation; a new object for every time it is asked.
  const [sought, setSought] = useState<SoughtMessage | undefined>(() => (found ? { eventId: found.eventId } : undefined));
  // What the room keeps pinned, asked again when something happens in the room (pinning
  // is one of the things that happen), when the list of them is opened, as on Android and
  // iOS, and when one of them is corrected (`Pinning.reload`).
  const [listedPins, setPins] = useState<Pins>();
  // A pinned message that the conversation shows as deleted is pinned no more from that very
  // moment: deleting an older one is nothing that happens in the room (`happened`), and a list
  // asked for before it must not bring its words back. (The core leaves it out of the next.)
  const [deletedPins, setDeletedPins] = useState<ReadonlySet<string>>(() => new Set());
  const pinsDeleted = useCallback((ids: string[]) => setDeletedPins((before) => new Set([...before, ...ids])), []);
  const pins = useMemo(
    () => listedPins && { ...listedPins, messages: listedPins.messages.filter((pinned) => !deletedPins.has(pinned.event_id)) },
    [listedPins, deletedPins],
  );
  const happened = room.latest?.timestamp;
  const pinnedOpen = side === "pinned";
  // How many changes of the pins made here were answered: a list asked for before one of
  // them is older than it, and is not shown (it would bring back what was just unpinned).
  const pinChanges = useRef(0);
  // Whether the core tells of the people ignored: before that nothing is asked, so that no
  // list from before someone was ignored can bring their words here.
  const watchingPins = useRef(false);
  const reloadPins = useCallback(() => {
    if (!watchingPins.current) return Promise.resolve();
    const change = pinChanges.current;
    return client.pins(room.id).then(
      (now) => {
        if (change === pinChanges.current) setPins(now);
      },
      () => undefined,
    );
  }, [client, room.id]);
  // Ignoring someone changes the pins too, also those far above what the conversation holds,
  // and nothing need happen in the room for it: what was shown goes at once, and is asked anew.
  // The first word of it, which comes right away, is what the pins are first asked on.
  useEffect(() => {
    if (room.membership !== "joined") return;
    const stop = client.onPinVisibility(() => {
      watchingPins.current = true;
      pinChanges.current += 1;
      setPins(undefined);
      void reloadPins();
    });
    // So does what happens to a pinned message far above what the conversation holds: deleted or
    // corrected there, nothing new is said in the room. (What was shown stays until the answer.)
    const stopChanges = client.onPinChanges(room.id, () => void reloadPins());
    return () => {
      watchingPins.current = false;
      pinChanges.current += 1;
      stop();
      stopChanges();
    };
  }, [client, room.id, room.membership, reloadPins]);
  useEffect(() => {
    if (room.membership === "joined") void reloadPins();
  }, [reloadPins, room.membership, happened, pinnedOpen]);
  // Whether a pin or unpin is on its way. Each one writes the room's whole list of pins, so
  // no other is offered (Unpin in the list, Pin or Unpin in a message's menu) until the list
  // it made has been read again, as on Android and iOS. (The core makes them one at a time
  // in each room as well.)
  const [changingPins, setChangingPins] = useState(false);
  const pinWriting = useRef(false);
  // A refusal is said where the user is when it comes (`say`, below): over the list where
  // it covers the conversation.
  const sayNow = useRef<(text: string) => void>(() => undefined);
  const setPinned = useCallback(
    (eventId: string, pinned: boolean) => {
      if (pinWriting.current) return Promise.resolve();
      pinWriting.current = true;
      setChangingPins(true);
      return client
        .setPinned(room.id, eventId, pinned)
        .then(
          () => {
            pinChanges.current += 1;
            return reloadPins();
          },
          (e: unknown) => sayNow.current(pinFailure(e, pinned)),
        )
        .finally(() => {
          pinWriting.current = false;
          setChangingPins(false);
        });
    },
    [client, room.id, reloadPins],
  );
  const pinning = useMemo(
    () => ({
      pinned: new Set(pins?.messages.map((m) => m.event_id)),
      may: pins?.may_change ?? false,
      changing: changingPins,
      set: setPinned,
      reload: reloadPins,
      deleted: pinsDeleted,
    }),
    [pins, changingPins, setPinned, reloadPins, pinsDeleted],
  );

  // A link followed while this room is open names a message of it too.
  useEffect(() => {
    if (found) setSought({ eventId: found.eventId });
  }, [found]);
  // A message that was said in a thread is read there: the thread is opened beside the
  // conversation with that message pointed out, and the conversation goes to the
  // message the thread hangs under.
  const inThread = typeof side === "object" && "thread" in side ? side.sought : undefined;
  useEffect(() => {
    if (!sought) return;
    let current = true;
    client.threadOf(room.id, sought.eventId).then(
      (root) => {
        if (!current || !root || root === sought.eventId) return;
        setSide({ thread: root, sought });
        setSought({ eventId: root });
      },
      () => undefined,
    );
    return () => {
      current = false;
    };
  }, [client, room.id, sought]);
  // The one that was asked for and turned out to be out of reach.
  const [missing, setMissing] = useState<string>();
  const goToMessage = useCallback((eventId: string) => {
    setMissing(undefined);
    setSought({ eventId });
    if (isNarrow()) setSide((side) => side === "search" || side === "search-result" ? "search-result" : undefined);
  }, []);
  // What was done here ("Invited …"), said for a moment: at the foot of the conversation,
  // which keeps the way to say it here; over the panel beside it where that panel covers
  // the conversation (a narrow window). (Not over another room: this is made anew for each.)
  const sayInConversation = useRef<(text: string) => void>(undefined);
  const overSide = useToasts();
  const say = (text: string) => {
    if (side && isNarrow()) overSide.say(text);
    else sayInConversation.current?.(text);
  };
  // Pictures and videos of the room's files on their way to other conversations (FileForward).
  const [fileForwards, setFileForwards] = useState<{ key: number; file: GalleryItem }[]>([]);
  const forwardFile = (file: GalleryItem) =>
    setFileForwards((was) => [...was, { key: Math.max(0, ...was.map((one) => one.key)) + 1, file }]);
  sayNow.current = say;
  const joined = room.membership === "joined";
  const name = room.name || t("Unnamed room");
  // An invitation's picture is someone else's choice: shown as the user wants (pictures.ts).
  const pictureRules = useContext(PictureRulesContext);
  const roomPicture = room.membership === "invited" && !pictureRules.invite_pictures ? null : room.avatar_url;
  const known = useContext(KnownRooms);
  // In a conversation with one other person: whether they are online.
  const other = room.is_direct ? (room.direct_with ?? undefined) : undefined;
  // Their status first, then whether they are online.
  const presence = [statusLine(useStatus(client, other)), presenceLine(usePresence(client, other))].filter(Boolean).join(" · ") || undefined;
  const warns = warnsUnencrypted(room);
  const verified = useVerified(client, room.id, joined ? other : undefined);
  // The page of the room's info that the lock's panel leads to, rather than the info itself.
  const [infoAt, setInfoAt] = useState<{ page: InfoStart }>();
  const showInfo = () => {
    setInfoAt(undefined);
    setSide(side === "info" ? undefined : "info");
  };
  // The menu of the bar's buttons, at an accessibility size of text (see the bar).
  const [barMenu, setBarMenu] = useState<MenuPoint>();
  const backToSearch = searching?.opened?.roomId === room.id &&
    (panel === "search-result" || (inThread !== undefined && inThread.eventId === searching.opened.eventId));

  return (
    <section className="room" aria-label={name}>
      <header data-call-choice={callActions.length === 2 || undefined}>
        <IconButton
          icon="back"
          label={backToSearch ? t("Back to search results") : t("Back to rooms")}
          className="back"
          onClick={() => {
            if (backToSearch && !searching.everywhere) setSide("search");
            else onBack(backToSearch);
          }}
        />
        {listButton}
        {/* The picture, the name and the line under them lead to the room's info, for those in
            it, as in Element X, WhatsApp and Signal; its people are a
            row there. To the keyboard and to screen readers that is the name, a button; the
            pointer finds that button anywhere on the three, which its area covers. */}
        <div className="room-title">
          <div className="room-heading">
            <Avatar client={client} id={pictureId(room)} url={roomPicture} name={name} small />
            <div className="room-heading-words">
              {/* Whether it is encrypted: a lock before the name, as a browser's before an
                  address, that shows what that means (RoomLock.tsx). */}
              <div className="room-name-line">
                {joined && (
                  <RoomLock
                    client={client}
                    room={room}
                    onPeople={() => {
                      setInfoAt({ page: "people" });
                      setSide("info");
                    }}
                    onSettings={() => {
                      setInfoAt({ page: "settings" });
                      setSide("info");
                    }}
                  />
                )}
                <h2>
                  {joined ? (
                    <button
                      className="title-button"
                      title={t("Show the room info")}
                      aria-expanded={side === "info"}
                      onClick={showInfo}
                    >
                      {name}
                    </button>
                  ) : (
                    name
                  )}
                </h2>
                {verified && (
                  // (Over the name's area, for its tooltip: a click on it is one on the name.)
                  <span className="name-verified" role="img" aria-label={t("Verified")} title={t("Verified")} onClick={showInfo}>
                    <Icon name="verified" />
                  </span>
                )}
              </div>
              {/* "Not encrypted" first, where that is worth a word, as "Not secure" in an address bar. */}
              {joined && room.is_direct && (presence || warns) && (
                <span className="muted small room-about">
                  {warns && t("Not encrypted")}
                  {warns && presence && " · "}
                  {presence && <span aria-live="polite">{presence}</span>}
                </span>
              )}
              {joined && !room.is_direct && (
                <span className="muted small room-about">
                  {warns && `${t("Not encrypted")} · `}
                  {room.member_count === 1 ? t("Only you") : t("{n} people", { n: room.member_count })}
                  {room.topic && ` · ${room.topic}`}
                </span>
              )}
            </div>
          </div>
        </div>
        {joined && (
          <span className="actions">
            {pins && pins.messages.length > 0 && (
              <IconButton
                icon="pin"
                label={pins.messages.length === 1 ? t("1 pinned message") : t("{n} pinned messages", { n: pins.messages.length })}
                aria-expanded={side === "pinned"}
                onClick={() => setSide(side === "pinned" ? undefined : "pinned")}
              />
            )}
            {/* A call: begun here if there is none (in a conversation of two by voice or by
                video), joined if there is. Not offered while in it. */}
            {callActions.map(({ icon, label, onSelect }) => (
              <IconButton key={label} icon={icon} label={label} className="room-call" onClick={onSelect} />
            ))}
            {/* Pins, call, search: in Android's order. (Inviting, leaving and the rest are in
                the room's info, behind its name.) */}
            <IconButton
              icon="search"
              label={t("Search")}
              aria-expanded={side === "search"}
              onClick={() => {
                if (side === "search") return setSide(undefined);
                // Taken up where it was, or begun: in this conversation.
                if (!searching) onSearch(() => ({ everywhere: false, roomId: room.id, text: "", tab: "messages" }));
                setSide("search");
              }}
            />
          </span>
        )}
        {/* At an accessibility size of text (textSize.ts) the bar is one row: the way back, the
            picture, the name on one line, and this, which holds the bar's buttons above and the
            room's info, in their order (docs/STYLE.md, "Large text"). On narrow screens
            it also leaves room for both direct call buttons. */}
        {joined && (
          <IconButton
            icon="more"
            label={t("More")}
            className="bar-more"
            aria-haspopup="menu"
            aria-expanded={barMenu !== undefined}
            onClick={(event) => {
              const box = event.currentTarget.getBoundingClientRect();
              setBarMenu({ x: box.right, y: box.bottom, end: true, keys: event.detail === 0, from: event.currentTarget });
            }}
          />
        )}
        {barMenu && (
          <ContextMenu
            at={barMenu}
            label={t("More")}
            items={[
              ...(pins && pins.messages.length > 0
                ? [
                    {
                      label: pins.messages.length === 1 ? t("1 pinned message") : t("{n} pinned messages", { n: pins.messages.length }),
                      icon: "pin" as const,
                      onSelect: () => setSide("pinned"),
                    },
                  ]
                : []),
              ...callActions,
              {
                label: t("Search"),
                icon: "search",
                onSelect: () => {
                  if (!searching) onSearch(() => ({ everywhere: false, roomId: room.id, text: "", tab: "messages" }));
                  setSide("search");
                },
              },
              {
                label: t("Room info"),
                icon: "info",
                apart: true,
                onSelect: () => {
                  setInfoAt(undefined);
                  setSide("info");
                },
              },
            ] satisfies MenuItem[]}
            onClose={() => setBarMenu(undefined)}
          />
        )}
      </header>
      {notices && <div className="room-notices">{notices}</div>}
      {calls.state?.roomId === room.id ? (
        // The call this page is in, and what is shown in it; nothing while the call has
        // the whole page (CallScreen).
        !calls.screen && (
          <>
            <CallBar ownId={client.userId} room={room} />
            <CallStage ownId={client.userId} room={room} />
          </>
        )
      ) : (
        <Unfold>
          {room.in_call.length > 0 && (
            <Banner
              tone="info"
              text={inCallLine(room.in_call, client.userId) ?? ""}
              icon="call"
              className="call-bar"
              actions={room.may_call && !suspended ? [{ label: t("Join the call"), main: true, onClick: () => calls.join(room) }] : []}
            />
          )}
        </Unfold>
      )}
      {joined && <SharingHere client={client} roomId={room.id} />}
      {help && (
        <Dialog title={t("Commands")} onClose={() => setHelp(undefined)}>
          <p className="muted small">{t("Written where a message is written, at its start.")}</p>
          <dl className="commands">
            {help.map((command) => (
              <Fragment key={command.usage}>
                <dt>
                  <code>{command.usage}</code>
                </dt>
                <dd>{t(command.does)}</dd>
              </Fragment>
            ))}
          </dl>
        </Dialog>
      )}
      {asking === "leave" && (
        // Asked in a dialog, as on Android and as from the list.
        <ConfirmDialog
          title={t("Leave {name}?", { name })}
          text={t("You will stop receiving its messages.")}
          action={t("Leave")}
          busyAction={t("Leaving…")}
          onConfirm={async () => {
            await client.leaveRoom(room.id);
            onBack();
          }}
          onCancel={() => setAsking(undefined)}
        />
      )}
      <OpenRoomMessage.Provider value={goToMessage}>
      <Pinning.Provider value={pinning}>
      <JoinedRoom.Provider value={joined}>
      <AloneWith.Provider value={room.alone_with ?? undefined}>
      <div className={side ? "room-body with-side" : "room-body"}>
        <div className="room-main">
          {room.membership === "knocked" ? (
            <AskedToJoin client={client} room={room} onWithdrawn={onBack} />
          ) : room.membership === "invited" ? (
            <Invitation key={`${room.id} ${room.inviter?.user_id}`} client={client} room={room} onDeclined={onBack} />
          ) : (
            <>
            {joined && <JoinRequests client={client} roomId={room.id} />}
            {/* The way back to an older room this one replaced, where the user is in it. */}
            <Unfold>{joined && room.replaces && known.some((r) => r.id === room.replaces) && <Continues onOlder={() => onOpenRoom(room.replaces!)} />}</Unfold>
            <Unfold>
              {joined && pinsToShow(pins) && (
                <PinnedBar
                  // From the one pinned last again where other messages are pinned; the place
                  // and the focus are kept as one of them is corrected.
                  key={pins!.messages.map((pinned) => pinned.event_id).join(" ")}
                  messages={pins!.messages}
                  onJump={goToMessage}
                  expanded={pinnedOpen}
                  onViewAll={() => setSide(pinnedOpen ? undefined : "pinned")}
                />
              )}
            </Unfold>
            <TimelineCalls.Provider
              value={{
                join: room.may_call && !suspended && calls.state?.roomId !== room.id ? () => calls.join(room) : undefined,
                back: room.in_call.length > 0 ? undefined : callActions[0]?.onSelect,
              }}
            >
            <Conversation
              client={client}
              roomId={room.id}
              sayHere={sayInConversation}
              sought={sought}
              onSought={(found) => setMissing(found || !sought ? undefined : sought.eventId)}
              onOpenRoom={onOpenRoom}
              onPerson={(person, ask) => setSide({ person, ask: ask && { what: ask } })}
              onThread={(thread) => setSide({ thread })}
              onCommanded={(outcome) => {
                onCommand();
                if (outcome.help.length > 0) setHelp(outcome.help);
                // "/part" leaves this room; "/join" and "/msg" lead to another.
                if (outcome.room) onOpenRoom(outcome.room);
                else if (outcome.left) onBack();
              }}
            />
            </TimelineCalls.Provider>
            </>
          )}
        </div>
        {side === "search" && searching ? (
          <SearchPanel
            client={client}
            ownProfile={ownProfile}
            room={room}
            state={searching}
            onState={(change) => onSearch((now) => now && change(now))}
            missing={missing}
            chats={chats}
            onChat={onChat}
            onClose={() => {
              setSide(undefined);
              onSearch(() => undefined);
            }}
            onJump={(roomId, eventId) => {
              if (roomId !== room.id) return onFound(roomId, eventId);
              goToMessage(eventId);
            }}
          />
        ) : side === "info" ? (
          <RoomInfoPanel
            client={client}
            room={room}
            start={infoAt}
            onClose={() => setSide(undefined)}
            onInvite={() => setAsking("invite")}
            callActions={callActions}
            onLeave={() => setAsking("leave")}
            onSaid={say}
            // Someone in its people, looked at closely, takes the info's place beside the conversation.
            onPerson={(person) => setSide({ person })}
            // A thread of it takes the info's place beside the conversation.
            onThread={(root) => setSide({ thread: root })}
            onOpenRoom={onOpenRoom}
            onJump={goToMessage}
            onForward={forwardFile}
            // What is pinned takes the info's place, as the pin over the conversation shows it.
            pinned={pins?.messages.length}
            onPinned={() => setSide("pinned")}
            // Marked as unread, the room is left for the list, where it stays so.
            onMarkedUnread={() => onBack()}
          />
        ) : side === "pinned" ? (
          // What the room keeps pinned: a click leads to the message, wherever it is.
          <aside className="side pinned" aria-label={t("Pinned messages")}>
            <div className="side-head">
              <h3>{t("Pinned messages")}</h3>
            </div>
            <IconButton icon="close" label={t("Close")} className="side-close" onClick={() => setSide(undefined)} />
            {!pins && <LoadingInline />}
            {pins && pins.messages.length === 0 && <EmptyState text={t("Nothing is pinned here any more.")} />}
            <ul aria-label={t("Pinned")}>
              {pins?.messages.map((pinned) => (
                <li key={pinned.event_id}>
                  <button
                    type="button"
                    className="pinned-message"
                    onClick={() => goToMessage(pinned.event_id)}
                  >
                    {pinned.picture && <SmallPicture client={client} roomId={room.id} picture={pinned.picture} />}
                    <span className="pinned-about">
                      {/* As it reads now, marked beside its sender when it was corrected, as
                          in the conversation (where a long one is cut short, the mark stays). */}
                      <strong>
                        {pinned.sender ?? t("Someone")}
                        {pinned.edited && <span className="edited">{t("(edited)")}</span>}
                      </strong>
                      <span className="pinned-words">{pinned.text === null ? t("A message that cannot be fetched") : oneLine(pinned.text)}</span>
                      {pinned.timestamp !== null && (
                        <time className="muted small" dateTime={machineTime(pinned.timestamp)}>{readAt(pinned.timestamp)}</time>
                      )}
                    </span>
                  </button>
                  {pins.may_change && (
                    // (One change at a time: `changingPins`.)
                    <button type="button" className="link small" disabled={changingPins} onClick={() => void pinning.set(pinned.event_id, false)}>
                      {t("Unpin")}
                    </button>
                  )}
                </li>
              ))}
            </ul>
          </aside>
        ) : (
          side &&
          side !== "search" &&
          ("thread" in side ? (
            // A thread: the message it hangs under and the answers given there, with a
            // box of its own to answer in.
            <aside className="side thread" aria-label={t("Thread")}>
              <div className="side-head">
                <h3>{t("Thread")}</h3>
              </div>
              <IconButton icon="close" label={t("Close")} className="side-close" onClick={() => setSide(undefined)} />
              <Conversation
                key={side.thread}
                client={client}
                roomId={room.id}
                thread={side.thread}
                sought={inThread}
                onSought={() => undefined}
                onPerson={(person, ask) => setSide({ person, ask: ask && { what: ask } })}
                onCommanded={() => undefined}
                onOpenRoom={onOpenRoom}
              />
            </aside>
          ) : (
            <PersonPanel client={client} room={room} userId={side.person} ask={side.ask} onClose={() => setSide(undefined)} onOpenRoom={onOpenRoom} />
          ))
        )}
        {side && <Toast shown={overSide.shown} />}
      </div>
      </AloneWith.Provider>
      </JoinedRoom.Provider>
      </Pinning.Provider>
      </OpenRoomMessage.Provider>
      {fileForwards.map(({ key, file }) => (
        <FileForward
          key={key}
          client={client}
          roomId={room.id}
          file={file}
          onSaid={say}
          onOpenRoom={onOpenRoom}
          onDone={() => setFileForwards((was) => was.filter((one) => one.key !== key))}
        />
      ))}
      {asking === "invite" && (
        <Dialog title={t("Invite to {name}", { name })} onClose={() => setAsking(undefined)}>
          <InviteForm
            client={client}
            roomId={room.id}
            onInvited={(who) => {
              setAsking(undefined);
              say(t("Invited {who}.", { who }));
            }}
          />
        </Dialog>
      )}
    </section>
  );
}

/** Every version of a corrected message, oldest first, each with when it was said. */
function EditHistory({ timeline, id, onClose }: { timeline: Timeline; id: string; onClose: () => void }) {
  const [versions, setVersions] = useState<MessageVersion[]>();
  const [problem, setProblem] = useState<string>();
  useEffect(() => {
    let current = true;
    timeline.editHistory(id).then(
      (all) => current && setVersions(all),
      (e) => current && setProblem(e instanceof Error ? e.message : String(e)),
    );
    return () => {
      current = false;
    };
  }, [timeline, id]);
  return (
    <Dialog title={t("Earlier versions")} onClose={onClose}>
      {problem && <ErrorText text={problem} assertive />}
      {!versions && !problem && <LoadingView />}
      {versions && (
        <ol className="versions" aria-label={t("Earlier versions")}>
          {versions.map((version, index) => (
            <li key={`${version.timestamp} ${index}`}>
              <time className="muted small" dateTime={machineTime(version.timestamp)}>
                {index === 0 ? t("Sent {time}", { time: fullTime(version.timestamp) }) : t("Corrected {time}", { time: fullTime(version.timestamp) })}
              </time>
              <span className="text">{version.text}</span>
            </li>
          ))}
        </ol>
      )}
    </Dialog>
  );
}

/** What a message's shield says, in a line: why it carries one. */
function shieldText(shield: Shield): string {
  switch (shield) {
    case "unverified_device":
      return t("Sent from a device its owner has not verified.");
    case "unknown_device":
      return t("Sent from a device this one does not know, or one that was removed.");
    case "identity_changed":
      return t("You had verified the sender, and that no longer holds.");
    case "wrong_sender":
      return t("The device it came from belongs to someone other than its sender.");
    case "not_encrypted":
      return t("Not encrypted.");
    case "not_proven":
      return t("Where its key came from cannot be proven on this device.");
  }
}

/**
 * Why a message the user could read was sent before they were in the room: who shared it
 * with them, by their name and Matrix ID, as Element X says it.
 */
function sharedText(by: Person): string {
  const who = by.display_name ? `${by.display_name} (${by.user_id})` : by.user_id;
  return t("{who} shared this message since you were not in the room when it was sent.", { who });
}

/** What it means for whoever reads the message. */
function shieldMeaning(shield: Shield): string {
  switch (shield) {
    case "not_proven":
      return t("That happens to keys from an older backup or passed on by another device, and is rarely a cause for worry.");
    case "not_encrypted":
      return t("Anyone who can see what passes through the server could read it, or have changed it.");
    default:
      return t("It may not be from who it says. If it matters, ask them some other way.");
  }
}

/**
 * Someone in the room whose identity changed, as Element X tells it above the box: the
 * first of them, and what to do about it. For someone the user had verified it is a
 * verification that no longer holds, which is withdrawn; anyone else is taken note of.
 * While it holds back what is sent (`holds_back`, in the core), it stands in the box's place.
 */
function IdentityNotice({ client, roomId }: { client: Client; roomId: string }) {
  const [changed, setChanged] = useState<IdentityChange[]>([]);
  const { busy, problem, settle } = useSettling();
  useEffect(() => {
    setChanged([]);
    return client.onIdentityChanges(roomId, setChanged);
  }, [client, roomId]);
  const first = changed[0];
  // (It comes and goes as the bars over the conversation do.)
  if (!first) return <Unfold>{null}</Unfold>;
  const name = first.person.display_name ?? first.person.user_id;
  // (Not where it is the user's own identity that is new: nobody else did anything.)
  const serious = first.was_verified && !first.own_is_new;
  // Wrong now where they had been verified; else something to know. Its name as the title, as
  // the words alone do not say whom it is about.
  return (
    <Unfold>
      <Banner
        tone={serious ? "error" : "info"}
        title={
          serious
            ? t("{name}'s identity has changed since you verified them.", { name })
            : first.own_is_new
              ? t("You have a new identity, so {name} is no longer verified.", { name })
              : t("{name}'s identity has changed.", { name })
        }
        text={
          first.holds_back
            ? t("Until you verify them again or withdraw the verification, nothing is sent here.")
            : serious
              ? t("Their messages carry a warning until you withdraw the verification or verify them again.")
              : first.own_is_new
                ? t("Verify them again to be sure that it is them.")
                : t("If you are not sure it was them, ask them some other way.")
        }
        icon="unverified"
        placement={first.holds_back ? "foot" : undefined}
        className={serious ? "identity-notice serious" : "identity-notice"}
        actions={[
          {
            label: serious ? t("Withdraw verification") : t("OK"),
            main: !first.was_verified,
            disabled: busy,
            onClick: () => settle(first.was_verified ? client.withdrawVerification(first.person.user_id) : client.acceptIdentity(first.person.user_id)),
          },
          // (What follows is in a dialog of its own, as from their page; verified, the notice goes.)
          ...(first.was_verified
            ? [{ label: t("Verify again"), main: true, disabled: busy, onClick: () => settle(client.requestVerificationOfPerson(first.person.user_id)) }]
            : []),
        ]}
        problem={problem}
      />
    </Unfold>
  );
}

export function InviteForm({ client, roomId, onInvited }: { client: Client; roomId: string; onInvited: (who: string) => void }) {
  const [problem, setProblem] = useState<string>();
  // Those in the room or invited already are not offered, as on Android.
  const [present, setPresent] = useState<string[]>([]);
  useEffect(() => client.onRoomDetails(roomId, (details) => setPresent(details.members.map((m) => m.user_id))), [client, roomId]);
  return (
    <div className="stack">
      {problem && <ErrorText text={problem} assertive />}
      <PeoplePicker
        client={client}
        label={t("Who do you want to invite?")}
        exclude={present}
        autoFocus
        onPick={(person) => {
          setProblem(undefined);
          client.invite(roomId, person.user_id).then(
            () => onInvited(person.display_name ?? localpart(person.user_id)),
            (e) => setProblem(e instanceof Error ? e.message : String(e)),
          );
        }}
      />
    </div>
  );
}

/**
 * The room's people for the mentions in its messages. The members are asked for only once a
 * message names someone, as the composer asks for them only to complete a name.
 */
function useRoomPeople(client: Client, roomId: string) {
  const [wanted, setWanted] = useState(false);
  const [members, setMembers] = useState<Member[]>();
  useEffect(() => {
    if (!wanted) return;
    return client.onRoomDetails(roomId, (details) => setMembers(details.members));
  }, [client, roomId, wanted]);
  return useMemo(() => {
    const byId = new Map((members ?? []).map((m) => [m.user_id, m]));
    return {
      client,
      me: client.userId,
      lookup: (userId: string): Named | undefined => {
        const member = byId.get(userId);
        return member && { name: member.display_name?.trim() || member.user_id, avatarUrl: member.avatar_url };
      },
      want: () => setWanted(true),
    };
  }, [client, members]);
}

// Only the room's main conversation offers these, as its call bar does: the way into the call
// that is going on, and, with none, the first of the calls the room offers (in a conversation of
// two by voice).
const TimelineCalls = createContext<{ join?: () => void; back?: () => void }>({});

/** Beside the word of a call: the way into it while it goes on, and to call back where nobody answered. */
function TimelineCall({ standing }: { standing: "started" | "ongoing" | "ended" | "unanswered" | "missed" }) {
  const { join, back } = useContext(TimelineCalls);
  const label = standing === "ongoing" ? t("Join") : standing === "missed" ? t("Call back") : standing === "unanswered" ? t("Call again") : undefined;
  const call = standing === "ongoing" ? join : back;
  return call && label ? <button type="button" className="call-join" onClick={call}>{label}</button> : null;
}

/**
 * Messages being chosen to be forwarded together: which ones (by item ID), and the way to
 * choose one or let go of it. Absent while none are being chosen.
 */
const Choosing = createContext<{ chosen?: Set<string>; toggle: (id: string) => void; begin: (id: string) => void }>({
  toggle: () => undefined,
  begin: () => undefined,
});

/**
 * Forwards messages (by item ID, in the order they were said) to one conversation or several,
 * and says how it went (SendTo.tsx): with one, in a toast where it went; else in a dialog.
 */
const ForwardTo = createContext<(ids: string[], to: RoomSummary[], words: string) => void>(() => undefined);

/** Whether a message can be forwarded: it has reached the server, and says something still. */
function forwardable(item: EventItem): boolean {
  return item.actionable && item.body.type !== "redacted";
}

/** The conversation's timeline once it is open, for what is done with a message before that. */
const Opening = createContext<() => Promise<Timeline>>(() => Promise.reject(new Error("no conversation is being opened")));

function Conversation({
  client,
  roomId,
  thread,
  sought,
  onSought,
  onPerson,
  onThread,
  onCommanded,
  onOpenRoom,
  sayHere,
}: {
  client: Client;
  roomId: string;
  /** For a thread: the event ID of the message it hangs under. Without it, the room. */
  thread?: string;
  /** Where the conversation keeps the way to say something for a moment at its foot, for the room around it. */
  sayHere?: { current?: (text: string) => void };
  /** Called with the event ID of a message to open the thread under it. Absent in a thread. */
  onThread?: (eventId: string) => void;
  /** A message to go to, by event ID; a new object every time it is asked for. */
  sought?: SoughtMessage;
  /** Called when that message is on screen, with true, or cannot be reached, with false. */
  onSought: (found: boolean) => void;
  /** Shows someone beside the conversation, with a question asked about them there for `ask`. */
  onPerson: (userId: string, ask?: PersonAsk) => void;
  /** Called when a command written here, such as "/part" or "/join", is done. */
  onCommanded: (outcome: Commanded) => void;
  /** Opens another room: the one that replaced this, for one. */
  onOpenRoom?: (roomId: string) => void;
}) {
  // A message that was asked for and is not among those at hand: the room is opened at
  // it, by its event ID, with what was said around it, until the reader is back at the
  // latest. Nothing is written or marked as read from there.
  const [at, setAt] = useState<string>();
  // The room as it goes on, open for as long as the conversation is: also while a part of it
  // around an older message is looked at (`at`), so that the way back to the latest is there
  // at once, with what was loaded and what came meanwhile.
  const [liveItems, setLiveItems] = useState<TimelineItem[]>([]);
  const [live, setLive] = useState<Timeline>();
  // That part, while it is looked at.
  const [aroundItems, setAroundItems] = useState<TimelineItem[]>([]);
  const [around, setAround] = useState<Timeline>();
  const items = at === undefined ? liveItems : aroundItems;
  const timeline = at === undefined ? live : around;
  // The opening of each: the core shows what the room holds before it hands the timeline over,
  // up to seconds before on a slow connection, and what is sent meanwhile waits for it (Composer).
  const openings = useRef<{ live?: Promise<Timeline>; around?: Promise<Timeline> }>({});
  const whichOpens = useRef<"live" | "around">("live");
  whichOpens.current = at === undefined ? "live" : "around";
  const [whenOpen] = useState(() => () => openings.current[whichOpens.current] ?? Promise.reject<Timeline>(new Error("the conversation is not being opened")));
  // The room that replaced this one, if one did.
  const rooms = useContext(KnownRooms);
  const here = rooms.find((r) => r.id === roomId);
  const replacedBy = here?.replaced_by ?? undefined;
  const [problem, setProblem] = useState<string>();
  const [draft, setDraft] = useState<Draft>({ kind: "new" });
  // The way to the latest message, which the messages keep here for the box: a message
  // sent while the reader is further up leads there.
  const latest = useRef<() => void>(undefined);
  // A pinned message corrected while it is here: the room asks again what is pinned, for
  // the list of them to say it as it reads now (the panel can be open beside it).
  const pinning = useContext(Pinning);
  const pinnedCorrected = items
    .map((item) =>
      item.kind === "event" && item.edited && item.event_id && pinning.pinned.has(item.event_id) ? `${item.event_id} ${preview(item)}\n` : "",
    )
    .join("");
  useEffect(() => {
    if (pinnedCorrected) pinning.reload();
    // (Asked when what they say changes; not again for each new `pinning` that brings.)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pinnedCorrected]);
  // And one deleted: gone from the bar and the list in the drawing that shows it so here.
  const pinnedDeleted = items
    .flatMap((item) => (item.kind === "event" && item.body.type === "redacted" && item.event_id && pinning.pinned.has(item.event_id) ? [item.event_id] : []))
    .join(" ");
  useLayoutEffect(() => {
    if (pinnedDeleted) pinning.deleted(pinnedDeleted.split(" "));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pinnedDeleted]);
  // Messages chosen to be forwarded together, while some are being chosen.
  const [chosen, setChosen] = useState<Set<string>>();
  useEffect(() => setChosen(undefined), [roomId, thread]);
  const choosing = useMemo(
    () => ({
      chosen,
      toggle: (id: string) =>
        setChosen((was) => {
          const now = new Set(was);
          if (now.has(id)) now.delete(id);
          else now.add(id);
          return now;
        }),
      begin: (id: string) => setChosen(new Set([id])),
    }),
    [chosen],
  );
  // What was just done, said for a moment over the foot of the conversation (Toast.tsx).
  const toasts = useToasts();
  useEffect(() => {
    if (sayHere) sayHere.current = toasts.say;
  }, [sayHere, toasts.say]);
  const { forwardTo, forwardAgain, sending, setSending } = useForwarding(client, timeline, toasts.say);
  useEffect(() => setSending(undefined), [roomId, thread, setSending]);
  // Where the reader left the room the last time, by event ID, and the going there that
  // the button above the messages asks for: it goes before what was asked for from outside.
  const [leftAt, setLeftAt] = useState<string>();
  // It moves with what the reader sees come in (`Timeline.watching`), which the core does not
  // say here. So where it is not among the messages at hand, the core is asked for it once
  // more, and only the same answer (`leftFar`) means that it lies further back.
  const [leftFar, setLeftFar] = useState<string>();
  const leftLost = leftAt !== undefined && liveItems.length > 0 && !liveItems.some((i) => i.kind === "event" && i.event_id === leftAt);
  useEffect(() => {
    if (!live || !leftLost) return;
    let current = true;
    live.leftAt().then(
      (now) => {
        if (!current) return;
        setLeftAt(now);
        setLeftFar(now);
      },
      () => undefined,
    );
    return () => {
      current = false;
    };
  }, [live, leftAt, leftLost]);
  // (A place, which is not marked: a day, the line above what is new.)
  const [jump, setJump] = useState<{ eventId: string; place: true }>();
  const wanted: { eventId: string; place?: boolean } | undefined = jump ?? sought;
  // What was asked for and has been gone to in such a part: not gone to once more when
  // the reader is back at the latest.
  const [gone, setGone] = useState<{ eventId: string; place?: boolean }>();
  // The way to take the mark off the message gone to, which the messages keep here: the
  // box takes it off as the user writes.
  const unmark = useRef<() => void>(undefined);
  useEffect(() => setJump(undefined), [sought]);
  useEffect(() => setAt(undefined), [wanted]);
  // Whether the box holds something not sent yet (words, files laid ready, a recording), as
  // the box tells it: in an older part of the room it stays for that, rather than hide it.
  const kept = thread ? `${roomId} ${thread}` : roomId;
  const [filled, setFilled] = useState(() => draftOf(client.userId, kept).trim() !== "" || laidReadyIn(client.userId, kept).length > 0);
  const backToLatest = () => {
    setGone(wanted);
    setAt(undefined);
  };
  // Those who keep order in a room may delete what others wrote there.
  const [moderating, setModerating] = useState(false);
  // What the user may add here, by the room's power levels, said again as they change:
  // where they may not write, a line stands in the box's place, and answering and
  // correcting are not offered; where they may not react, reacting is not.
  const posting = usePosting(client, roomId);
  // Asked again as the conversation moves: the room's rules come in their own time.
  const moved = items.length;
  useEffect(() => {
    let current = true;
    client.mayDeleteOthers(roomId).then(
      (may) => current && setModerating(may),
      () => undefined,
    );
    return () => {
      current = false;
    };
  }, [client, roomId, moved]);

  // It could not be opened: said in its place. An answer or a change begun in it is given up,
  // as its message is not known in the conversation opened after this.
  function notOpened(why: string) {
    setProblem(why);
    setDraft({ kind: "new" });
  }
  // How many times it was asked to open again, after it could not be ("Try again").
  const [attempts, setAttempts] = useState(0);
  // Of those, the ones that open the room as it goes on anew: not where only the part around
  // an older message could not be opened, and the room as it goes on is open.
  const [liveAttempts, setLiveAttempts] = useState(0);
  useEffect(() => {
    let closed = false;
    let opened: Timeline | undefined;
    setLive(undefined);
    setLiveItems([]);
    setProblem(undefined);
    const opening = client.openTimeline(roomId, (next) => !closed && setLiveItems(next), thread);
    openings.current.live = opening;
    opening.then(
      (t) => {
        // (Left before it was open: what was sent in it meanwhile goes first, sendOrder.ts.)
        if (closed) return void inOrder(roomId, async () => t.close());
        setLive((opened = t));
        t.leftAt().then(
          (left) => !closed && setLeftAt(left),
          () => undefined,
        );
      },
      (e) => !closed && notOpened(openingFailure(e, thread !== undefined)),
    );
    return () => {
      closed = true;
      // Where the reading stopped is noted as a room is left, if the user was looking;
      // then it is closed. A thread has no such place of its own.
      const leaving = opened;
      const last = lastSeen.current;
      // (Closed once what was sent through it has reached the core, sendOrder.ts.)
      const close = () => void inOrder(roomId, async () => leaving?.close());
      if (leaving && last && !thread && attending()) leaving.markLeftAt(last).then(close, close);
      else close();
    };
  }, [client, roomId, thread, liveAttempts]);
  // The part around an older message, for as long as it is looked at. Going there is not
  // leaving the room: the line above what is new stands where it stood, back at the latest
  // (as on Android and iOS).
  useEffect(() => {
    // Drop this view on the way back too. Otherwise the next jump can briefly render
    // the previous messages and ask their closed timeline to load another page.
    setAround(undefined);
    setAroundItems((previous) => previous.length ? [] : previous);
    if (at === undefined) return;
    let closed = false;
    let opened: Timeline | undefined;
    setProblem(undefined);
    const opening = client.openTimeline(roomId, (next) => !closed && setAroundItems(next), thread, at);
    openings.current.around = opening;
    opening.then(
      (t) => {
        if (closed) return void inOrder(roomId, async () => t.close());
        setAround((opened = t));
      },
      (e) => !closed && notOpened(openingFailure(e, true)),
    );
    return () => {
      closed = true;
      // (Closed once what was sent through it has reached the core, sendOrder.ts: an answer
      // sent from an older part of the room goes out through that part, which is left for
      // the latest as it is sent.)
      const leaving = opened;
      void inOrder(roomId, async () => leaving?.close());
    };
  }, [client, roomId, thread, at, attempts]);

  // The last message that was there while the user was looking, by its event ID: where
  // their reading stops when they leave.
  const lastSeen = useRef<string>(undefined);
  // (Of the latest only, and only while that is what is looked at: not an older message, nor
  // one that came while an older part was.)
  const latestItem = liveItems.findLast((i) => i.kind === "event" && i.event_id);
  const latestEvent = (latestItem?.kind === "event" && latestItem.event_id) || undefined;
  useEffect(() => {
    if (latestEvent && !at && attending()) lastSeen.current = latestEvent;
  }, [latestEvent, at]);
  useEffect(() => {
    if (!latestEvent || at) return;
    return onAttention(() => {
      if (attending()) lastSeen.current = latestEvent;
    });
  }, [latestEvent, at]);

  // Tell the server what has been read: when something new is there while the user is
  // looking, and when they come back to the page.
  const newest = items.findLast((i) => i.kind === "event" && i.event_id)?.id;
  useEffect(() => {
    if (!timeline || !newest || at) return;
    const read = () => {
      if (attending()) timeline.markAsRead().catch(() => {});
    };
    read();
    return onAttention(read);
  }, [timeline, newest]);

  // Looking away from the page is leaving the conversation too, as far as reading goes:
  // the tab may be closed without another word.
  useEffect(() => {
    if (!live || thread) return;
    const away = () => {
      const last = lastSeen.current;
      // Back, what is new begins where it was left now, and the way to it leads there: the
      // core moves the line of the open conversation, and says so here.
      if (document.visibilityState === "hidden" && last) {
        live
          .markLeftAt(last)
          .then(() => live.leftAt())
          .then(setLeftAt, () => {});
      }
    };
    document.addEventListener("visibilitychange", away);
    return () => document.removeEventListener("visibilitychange", away);
  }, [live, thread]);

  const [typing, setTyping] = useState<Person[]>([]);
  useEffect(() => client.onTyping(roomId, setTyping), [client, roomId]);
  const tellTyping = useTypingNotice(client, roomId);
  const people = useRoomPeople(client, roomId);
  // In an older part of the room the banner stands in the box's place, with the way back to
  // the latest; unless something is written there: an answer or a correction chosen in it,
  // or what was in the box already. Then the box is there, as in Element X, without the view
  // moving; the way back is the button over the messages, and what is sent leads there.
  const writable = !(replacedBy && !thread);
  const older = at !== undefined && !(writable && (draft.kind !== "new" || filled));
  // Whether there is a box to write in under the messages, and the way to name someone in
  // it from their menu among the messages (PersonMenu.tsx), which the box keeps here.
  const boxed = !older && !chosen && writable;
  const suspended = useSuspended();
  // A picture or video that was looked at and is to be forwarded: its message, found again for as
  // long as it is asked where to. Changed or deleted meanwhile, or the room left, nothing goes:
  // not something else than what was seen.
  const [forwarding, setForwarding] = useState<GalleryItem>();
  useEffect(() => {
    const cancel = () => setForwarding(undefined);
    window.addEventListener(LEAVING_ACCOUNT, cancel);
    return () => window.removeEventListener(LEAVING_ACCOUNT, cancel);
  }, []);
  const elsewhere = forwarding && !suspended && here?.membership === "joined" ? destinations(rooms, roomId) : [];
  const toForward = forwarding && timeline && elsewhere.length > 0 ? fileAmong(items, forwarding) : undefined;
  useEffect(() => {
    if (!forwarding || !timeline || toForward) return;
    setForwarding(undefined);
    toasts.say(t("That message cannot be shown."));
  }, [forwarding, toForward, timeline, toasts.say]);
  // The box itself: not where the account is suspended, nor where the user may not write.
  const writing = boxed && !suspended && posting.may_post;
  // Where somebody's changed identity takes the box away, a correction that was being written is
  // there again after it, as the words of a new message are (drafts.ts).
  const correcting = useRef<string>(undefined);
  useEffect(() => {
    if (!posting.held_back) return;
    const words = correcting.current;
    setDraft((current) => (current.kind === "edit" && words !== undefined ? { ...current, words } : current));
  }, [posting.held_back]);
  // A poll has a form of its own, which leaves what is in the box as it is.
  const mayEditPoll = useContext(JoinedRoom) && writable && !suspended && posting.may_post && !chosen && !!timeline;
  const [editingPoll, setEditingPoll] = useState<{ timeline: Timeline; item: PollItem; saving?: boolean }>();
  const closePoll = useCallback(() => setEditingPoll(undefined), []);
  function edit(item: EventItem) {
    if (item.body.type !== "poll") setDraft({ kind: "edit", item });
    else if (mayEditPoll && timeline && editablePoll(item, client)) setEditingPoll({ timeline, item });
  }
  // A vote, a deletion, another change or its end can come in while the form is open: it closes,
  // and says why. Not while its own change is on its way: the poll can read as that already, or
  // have been voted in, and the core says how it went. (Another conversation in its place: the
  // form goes with the one it was opened in.)
  const pollHere = !!editingPoll && editingPoll.timeline === timeline;
  const stillEditable = pollHere && mayEditPoll &&
    items.some((item) => item.kind === "event" && item.event_id === editingPoll.item.event_id && editablePoll(item, client) &&
      JSON.stringify(item.body) === JSON.stringify(editingPoll.item.body));
  const pollOpen = stillEditable || (pollHere && !!editingPoll.saving);
  useLayoutEffect(() => {
    if (!editingPoll || pollOpen) return;
    closePoll();
    if (pollHere) toasts.say(t("This poll can no longer be changed. Nothing was saved."));
  }, [editingPoll, pollOpen, pollHere, closePoll, toasts.say]);
  const namer = useRef<(person: Member, among: Member[]) => void>(undefined);
  const ways = useMemo(
    () => ({ show: onPerson, mention: writing ? (person: Member, among: Member[]) => namer.current?.(person, among) : undefined, openRoom: onOpenRoom }),
    [onPerson, writing, onOpenRoom],
  );

  // One that could not be opened says so in its place, why in the app's words
  // (`openingFailure`), and asks again at a click, the spinner back at once (Q4, Q5 of the
  // design's step 7).
  if (problem) {
    return (
      <ErrorView
        title={t("Could not open the conversation")}
        reason={problem}
        onRetry={() => {
          setProblem(undefined);
          setAttempts((n) => n + 1);
          if (!live) setLiveAttempts((n) => n + 1);
        }}
      />
    );
  }
  // While it opens (a part of it around a message, a thread): a spinner where the messages
  // will be.
  const opening = !timeline && items.length === 0;
  return (
    <Toasts.Provider value={toasts.say}>
      {/* The messages, and what is said for a moment over their foot. */}
      <div className="conversation-frame">
      <RoomContext.Provider value={roomId}>
      <Opening.Provider value={whenOpen}>
       <PersonWays.Provider value={ways}>
       <People.Provider value={people}>
        <Moderating.Provider value={moderating}>
        <MayAdd.Provider value={posting}>
         <ThreadOpener.Provider value={onThread}>
          <Choosing.Provider value={choosing}>
          <ForwardTo.Provider value={forwardTo}>
          <PollEditing.Provider value={mayEditPoll}>
          {opening ? (
            <LoadingView key={attempts} words={t("Opening…")} after={attempts > 0 ? 0 : undefined} />
          ) : (
          <Messages
            key={at ?? "live"}
            client={client}
            items={items}
            timeline={timeline}
            onReply={(to) => setDraft({ kind: "reply", to })}
            onEdit={edit}
            onPerson={onPerson}
            sought={wanted === gone ? undefined : wanted}
            around={at !== undefined}
            seekLoads={thread || at ? SEEK_LOADS : SEEK_LOADS_AT_HAND}
            onLatest={backToLatest}
            downInstead={at !== undefined && !older}
            answering={draft.kind === "reply" ? draft.to.id : draft.kind === "edit" ? draft.item.id : undefined}
            latest={latest}
            leftAt={thread ? undefined : leftAt}
            leftFar={leftLost && leftFar === leftAt}
            onJumpTo={(eventId) => setJump({ eventId, place: true })}
            toDates={!thread}
            unmark={unmark}
            onSought={(found) => {
              // Not among what is at hand: the room is opened at it. Not there either:
              // it cannot be shown.
              if (!found && wanted && !at && !thread) return setAt(wanted.eventId);
              onSought(found);
            }}
            onForward={setForwarding}
          />
          )}
          </PollEditing.Provider>
          </ForwardTo.Provider>
          </Choosing.Provider>
         </ThreadOpener.Provider>
        </MayAdd.Provider>
        </Moderating.Provider>
       </People.Provider>
       </PersonWays.Provider>
      </Opening.Provider>
      </RoomContext.Provider>
      {/* Who is typing is told of the room, not of one thread in it: over the foot of the
          messages, in the place they keep for it under the latest. */}
      {!thread && <TypingLine typing={typing} />}
      <Toast shown={toasts.shown} />
      </div>
      <IdentityNotice client={client} roomId={roomId} />
      {/* In the box's place, banners while nothing is written from here: an older part of the
          room is shown (the way back is here), messages are being chosen, or the room was
          replaced. Each opens out as it comes and folds away as it goes. */}
      <Unfold>
        {older && (
          <Banner
            tone="info"
            placement="foot"
            text={t("You are looking at older messages.")}
            className="older-bar"
            actions={[{ label: t("Back to the latest"), main: true, onClick: backToLatest }]}
          />
        )}
      </Unfold>
      <Unfold>
      {chosen && timeline && (
        <ChoosingBar
          client={client}
          roomId={roomId}
          count={chosen.size}
          onForward={(to, words) => {
            // In the order they were said, whatever the order they were chosen in.
            const ids = items.filter((item) => item.kind === "event" && chosen.has(item.id)).map((item) => item.id);
            setChosen(undefined);
            forwardTo(ids, to, words);
          }}
          onCancel={() => setChosen(undefined)}
        />
      )}
      </Unfold>
      {toForward && (
        <ChooseRooms
          client={client}
          rooms={elsewhere}
          onChosen={(to, words) => {
            setForwarding(undefined);
            forwardTo([toForward], to, words);
          }}
          onClose={() => setForwarding(undefined)}
        />
      )}
      {sending && (
        <SentSummary
          client={client}
          sending={sending}
          onAgain={forwardAgain}
          onOpen={(id) => {
            setSending(undefined);
            onOpenRoom?.(id);
          }}
          onClose={() => setSending(undefined)}
        />
      )}
      {editingPoll && pollOpen && (
        <PollDialog
          roomId={roomId}
          timeline={editingPoll.timeline}
          edit={editingPoll.item}
          onSaving={(saving) => setEditingPoll((now) => now && { ...now, saving })}
          onDone={closePoll}
        />
      )}
      {/* A room that was replaced takes nothing more: the way to the new room instead. */}
      <Unfold>
        {at === undefined && !chosen && replacedBy && !thread && onOpenRoom && <Replaced client={client} roomId={roomId} onOpenRoom={onOpenRoom} />}
      </Unfold>
      {/* Suspended: the composer's place says so, in every conversation (account.tsx). */}
      <Unfold>{boxed && suspended && <SuspendedBanner placement="foot" />}</Unfold>
      {/* Where only some members write (an announcement room, or one where the user was
          muted): a line in the composer's place, until the room's power levels let them. (Where
          somebody's changed identity holds it back, IdentityNotice stands there.) */}
      <Unfold>{boxed && !suspended && !posting.may_post && !posting.held_back && <Banner tone="info" icon="lock" text={t("Only some members can write in this conversation.")} placement="foot" className="may-not-post" />}</Unfold>
      {writing && (
      <Composer
        client={client}
        roomId={roomId}
        thread={thread}
        timeline={timeline}
        whenOpen={whenOpen}
        namer={namer}
        draft={draft}
        onDone={(sent) => setDraft((current) => current === sent ? { kind: "new" } : current)}
        onAgain={(item, words) => setDraft({ kind: "edit", item, words })}
        correcting={correcting}
        onFilled={setFilled}
        onTyping={tellTyping}
        onWrite={() => unmark.current?.()}
        toLatest={() => latest.current?.()}
        onCommanded={onCommanded}
        onEditLast={() => {
          // The latest message of one's own that can be changed, as Element's arrow up has it.
          const last = items.findLast((i): i is EventItem => i.kind === "event" && i.is_own && i.editable &&
            (i.body.type !== "poll" || (mayEditPoll && editablePoll(i, client))));
          if (!last) return false;
          edit(last);
          return true;
        }}
      />
      )}
    </Toasts.Provider>
  );
}

/**
 * In the box's place while messages are being chosen to be forwarded together: how many
 * are chosen, and the way to forward them, to a room picked from those the user is in, or
 * to stop choosing.
 */
function ChoosingBar({
  client,
  roomId,
  count,
  onForward,
  onCancel,
}: {
  client: Client;
  roomId: string;
  count: number;
  onForward: (to: RoomSummary[], words: string) => void;
  onCancel: () => void;
}) {
  const rooms = useContext(KnownRooms);
  const elsewhere = destinations(rooms, roomId);
  const [picking, setPicking] = useState(false);
  // Escape stops choosing, as Back does on Android; while the rooms are asked for, it
  // closes only that.
  useEffect(() => {
    if (picking) return;
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key === "Escape" && !e.defaultPrevented) onCancel();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [picking, onCancel]);
  return (
    <>
      <Banner
        tone="info"
        placement="foot"
        text={count === 1 ? t("1 message chosen") : t("{n} messages chosen", { n: count })}
        label={t("Messages chosen")}
        className="choosing-bar"
        actions={[
          { label: t("Cancel"), onClick: onCancel },
          { label: t("Forward"), main: true, disabled: count === 0 || elsewhere.length === 0, onClick: () => setPicking(true) },
        ]}
      />
      {picking && (
        <ChooseRooms
          client={client}
          rooms={elsewhere}
          onChosen={(to, words) => {
            setPicking(false);
            onForward(to, words);
          }}
          onClose={() => setPicking(false)}
        />
      )}
    </>
  );
}

/**
 * Who is typing, at the foot of the conversation, over the place the messages keep for it
 * under the latest whether anyone types or not: the conversation does not move when someone
 * starts or stops, and no band of its own stands between the messages and the box. Scrolled up, the
 * messages run on under it, down to the box. The words fade in and out (at the motion token
 * "medium"; at once where less motion is asked for), and stay while they fade out.
 */
function TypingLine({ typing }: { typing: Person[] }) {
  const [fading, setFading] = useState<Person[]>([]);
  useEffect(() => {
    if (typing.length > 0) return setFading(typing);
    const still = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const gone = setTimeout(() => setFading([]), still ? 0 : TYPING_FADES_MS);
    return () => clearTimeout(gone);
  }, [typing]);
  const shown = typing.length > 0 ? typing : fading;
  return (
    <p className={typing.length > 0 ? "typing" : "typing quiet"} aria-live="polite">
      <span>{shown.length > 0 && typingLine(shown)}</span>
    </p>
  );
}

/** How long the typing line takes to fade out: the motion token "medium" (tokens.css). */
const TYPING_FADES_MS = 300;

/**
 * "Ann is typing…", "Ann and Bob are typing…", "Ann, Bob and 2 others are typing…": the names
 * in bold, as Element X has them, and the dots after it, as the owner chose (2026-12-23).
 */
function typingLine(people: Person[]): ReactNode {
  const names = people.map((p) => p.display_name ?? localpart(p.user_id));
  if (names.length === 0) return "";
  const [one = "", other = ""] = names;
  const line =
    names.length === 1
      ? t("{name} is typing…", { name: one })
      : names.length === 2
        ? t("{one} and {other} are typing…", { one, other })
        : names.length === 3
          ? t("{one}, {other} and 1 other are typing…", { one, other })
          : t("{one}, {other} and {n} others are typing…", { one, other, n: names.length - 2 });
  const parts: ReactNode[] = [];
  let from = 0;
  for (const name of names.slice(0, 2)) {
    const at = line.indexOf(name, from);
    if (at < 0) continue;
    parts.push(line.slice(from, at), <strong key={parts.length}>{name}</strong>);
    from = at + name.length;
  }
  parts.push(line.slice(from));
  return parts;
}

/** How long a typing notice is taken to hold before the room is told again. */
const TYPING_REPEAT = 3000;
/** How long after the last key the user is taken to have stopped. */
const TYPING_PAUSE = 5000;

/**
 * Tells the room while the user is typing. The result is called with true at every key
 * that leaves text in the box and with false when the box is empty or its text was sent.
 */
function useTypingNotice(client: Client, roomId: string): (typing: boolean) => void {
  const state = useRef<{ told: number; pause?: ReturnType<typeof setTimeout> }>({ told: 0 });
  const tell = useRef((typing: boolean) => {
    const s = state.current;
    clearTimeout(s.pause);
    if (typing) {
      if (Date.now() - s.told >= TYPING_REPEAT) {
        s.told = Date.now();
        client.setTyping(roomId, true).catch(() => {});
      }
      s.pause = setTimeout(() => tell.current(false), TYPING_PAUSE);
    } else if (s.told > 0) {
      s.told = 0;
      client.setTyping(roomId, false).catch(() => {});
    }
  });
  // Leaving the room is stopping, too.
  useEffect(() => {
    const stop = tell.current;
    return () => stop(false);
  }, []);
  return tell.current;
}

/** How far from the end, in pixels, the reader is taken to have moved away from it. */
const AWAY_FROM_END = 240;

/**
 * Whether the view of the conversation `el` stands above its end by a pixel or more, where a
 * reader who follows the end is brought down to it; less than a pixel is at the end. (Only by
 * more than a pixel, as it was, left the view a pixel short: a bar opening out over the
 * conversation takes the view's height away by fractions of a pixel in its last frames, which
 * left it one pixel above the end once in six against the lab Synapse, 3 December 2026.)
 */
function shortOfEnd(el: HTMLElement) {
  return el.scrollHeight - el.scrollTop - el.clientHeight >= 1;
}

/**
 * How far up, in pixels of the page, the browser can move the view of the conversation by
 * itself without the heights that it reads in whole pixels changing: what is in it and the
 * view itself can each change by less than a pixel unseen, and the browser keeps the view
 * within what there is by whole pixels of the screen. At a display scale that is not a whole
 * number, as a laptop's 125 or 150 per cent, a pixel of the screen is a fraction of the page's
 * (and more than one where the page is zoomed out).
 */
function browserMoves() {
  return 2 + 1 / (window.devicePixelRatio || 1);
}

/**
 * For how long, in milliseconds, after the reader last did something that moves the
 * conversation by hand (the wheel, a key, the pointer on its scrollbar or a finger moving on
 * it, a page up or down from the box) a move of it is taken for theirs. The browser moves it
 * too, by itself.
 */
const BY_HAND = 600;

/**
 * For how long, in milliseconds, after the reader last moved the conversation up a move of it
 * near the end is taken for the start of going up, not for staying at the end.
 */
const LEAVING_END = 300;

const OpenRoomMessage = createContext<(eventId: string) => void>(() => {});

/** Whether the user is in the room that is open, its threads included. */
const JoinedRoom = createContext(false);

/**
 * The other one of a conversation of two, encrypted or not, with nobody else in it or invited (the
 * core says so): their messages stand without their name and picture, as the user's own do (chosen
 * on 26 December 2026).
 */
const AloneWith = createContext<string | undefined>(undefined);

/** Whether the user may change a poll of their own here, while nobody has voted. */
const PollEditing = createContext(false);

/** Whether the user may delete what others wrote in the conversation that is open. */
const Moderating = createContext(false);

/** What the user may add to a room before the core has said: anything, as before. */
const ANYTHING: Posting = { may_post: true, may_react: true, held_back: false };

/** What the user may add to the conversation that is open (`usePosting`). */
const MayAdd = createContext<Posting>(ANYTHING);

/** What the user may add to a room's conversation, now and as its power levels change. */
function usePosting(client: Client, roomId: string): Posting {
  const [posting, setPosting] = useState(ANYTHING);
  useEffect(() => {
    setPosting(ANYTHING);
    return client.onPosting(roomId, setPosting);
  }, [client, roomId]);
  return posting;
}

/**
 * What the open room keeps pinned, whether the user may change that, and the changing;
 * `reload` asks again what is pinned, for the list of them to say what they read now.
 */
const Pinning = createContext<{
  pinned: Set<string>;
  may: boolean;
  /** Whether a change is on its way: no other is offered until it is done. */
  changing: boolean;
  /** Pins or unpins; a refusal is said by the room, in the app's words (`pinFailure`). */
  set: (eventId: string, pinned: boolean) => Promise<void>;
  reload: () => void;
  /** Says that the conversation shows these pinned messages as deleted: they are listed no more. */
  deleted: (eventIds: string[]) => void;
}>({
  pinned: new Set(),
  may: false,
  changing: false,
  set: () => Promise.resolve(),
  reload: () => undefined,
  deleted: () => undefined,
});

/**
 * Why a conversation could not be opened, in the app's words (as on Android and iOS): the
 * core's explanation can carry technical details and identifiers, such as the ID of the
 * message it was opened at. `around`: opened at a message or in a thread, rather than where
 * the room goes on.
 */
function openingFailure(e: unknown, around: boolean): string {
  const reason = e instanceof Error ? e.message : String(e);
  switch (reason) {
    // (The core's words, in the language the page speaks: see crates/smaltino-core/src/words.rs.)
    case t("your account is locked"):
      return t("Your account is locked");
    case t("your account is suspended: you can read, but not send"):
      return suspendedWords();
    case t("parental control does not allow that"):
      return t("Parental control on");
    case t("not signed in"):
      return t("This account is not signed in here.");
    case t("you are not in this room"):
      return t("Not in this room.");
  }
  return around ? t("That message cannot be shown.") : t("Something went wrong");
}

/**
 * Why a pin or unpin was refused, in the app's words: the server's explanation can carry
 * technical details and private identifiers (as on Android and iOS).
 */
function pinFailure(e: unknown, pinning: boolean): string {
  const reason = e instanceof Error ? e.message : String(e);
  switch (reason) {
    // (The core's words, in the language the page speaks: see crates/smaltino-core/src/words.rs.)
    case t("your account is locked"):
      return t("Your account is locked");
    case t("your account is suspended: you can read, but not send"):
      return suspendedWords();
    case t("parental control does not allow that"):
      return t("Parental control on");
    case t("not signed in"):
      return t("This account is not signed in here.");
    case t("you are not in this room"):
      return t("Not in this room.");
  }
  if (reason.includes("M_FORBIDDEN") || reason.includes("[403]")) {
    return pinning ? t("You do not have permission to pin messages here.") : t("You do not have permission to unpin messages here.");
  }
  return pinning ? t("Could not pin this message.") : t("Could not unpin this message.");
}

/**
 * Opens the thread under a message, by its event ID. Absent where there is no going into
 * a thread: inside one.
 */
const ThreadOpener = createContext<((eventId: string) => void) | undefined>(undefined);

/**
 * The rooms of the list as they are at this moment, for forwarding a message: read as its row
 * is drawn for that (its menu, its dialog), which the list moving is no reason to do.
 */
const RoomsNow = createContext<() => RoomSummary[]>(() => []);

/**
 * Brings a player that has come in a message into view, once the browser knows how long it
 * plays (`Playing`): all of it, where it does not fit the conversation; the conversation keeps
 * the end instead where the reader follows it (`Messages`).
 */
const IntoView = createContext<(element: Element) => void>((element) => element.scrollIntoView({ block: "nearest" }));

/**
 * The gallery and the rows agree about which files the reader has asked to see: those of the
 * account's list (pictures.ts), which the room's files share.
 */
const RoomMedia = createContext<{
  hidden: (file: MediaBody, own: boolean) => boolean;
  reveal: (file: MediaBody) => void;
  /** Shows a file by itself, by its ID in its message (`filesOf`). */
  open: (id: string) => void;
}>({ hidden: () => true, reveal: () => {}, open: () => {} });

/** `value` as it was the last time, for as long as `same` holds of it and the one before. */
function useSteady<T>(value: T, same: (was: T, now: T) => boolean): T {
  const kept = useRef(value);
  if (kept.current !== value && !same(kept.current, value)) kept.current = value;
  return kept.current;
}

/**
 * What the rows of the messages read of the rooms (whether this one is public or encrypted,
 * its name, whether one is direct): not their order, latest message or counts, which change
 * with everything said anywhere.
 */
const roomsRead = new WeakMap<RoomSummary[], string>();
function roomsKey(rooms: RoomSummary[]): string {
  let key = roomsRead.get(rooms);
  if (key === undefined) {
    key = JSON.stringify(rooms.map((r) => [r.id, r.name, r.is_public, r.is_encrypted, r.is_direct]).sort());
    roomsRead.set(rooms, key);
  }
  return key;
}

/** The start of the day `daysBack` days before today, or `monthsBack` months, here. */
function dayStart(daysBack: number, monthsBack = 0): number {
  const at = new Date();
  at.setHours(0, 0, 0, 0);
  at.setDate(at.getDate() - daysBack);
  at.setMonth(at.getMonth() - monthsBack);
  return at.getTime();
}

/**
 * Going to other days from the line of a day among the messages (as Element's does):
 * yesterday, a week or a month back, the room's beginning, or a day chosen. The room is
 * opened at its first message from then, as at a message found by searching. Kept by the
 * list, not by the line: a line is drawn anew as older messages come in, and the menu
 * opened from it stays.
 */
function DayMenus({ client, at, onClose, onJumpTo }: { client: Client; at?: MenuPoint; onClose: () => void; onJumpTo: (eventId: string) => void }) {
  const roomId = useContext(RoomContext);
  const [choosing, setChoosing] = useState(false);
  // Where there is nothing to go to, that is said for a moment at the foot of the conversation.
  const say = useContext(Toasts);
  const go = (from: number) => {
    if (!roomId) return;
    client.eventAt(roomId, from).then(
      (found) => (found ? onJumpTo(found) : say(t("Nothing was said from then on."))),
      (e) => say(e instanceof Error ? e.message : String(e)),
    );
  };
  return (
    <>
      {at && (
        <ContextMenu
          at={at}
          label={t("Go to a date")}
          items={[
            { label: t("Yesterday"), onSelect: () => go(dayStart(1)) },
            { label: t("A week ago"), onSelect: () => go(dayStart(7)) },
            { label: t("A month ago"), onSelect: () => go(dayStart(0, 1)) },
            { label: t("The beginning"), onSelect: () => go(0) },
            { label: t("Choose a date…"), apart: true, onSelect: () => setChoosing(true) },
          ]}
          onClose={onClose}
        />
      )}
      {choosing && (
        <DateDialog
          onChosen={(day) => {
            setChoosing(false);
            go(day);
          }}
          onClose={() => setChoosing(false)}
        />
      )}
    </>
  );
}

/** Choosing a day to go to: up to today. */
function DateDialog({ onChosen, onClose }: { onChosen: (dayStart: number) => void; onClose: () => void }) {
  const today = new Date();
  const two = (n: number) => String(n).padStart(2, "0");
  const max = `${today.getFullYear()}-${two(today.getMonth() + 1)}-${two(today.getDate())}`;
  const [day, setDay] = useState(max);
  return (
    <Dialog title={t("Go to a date")} onClose={onClose}>
      <form
        className="stack"
        onSubmit={(e) => {
          e.preventDefault();
          const [y, m, d] = day.split("-").map(Number);
          if (y && m && d) onChosen(new Date(y, m - 1, d).getTime());
        }}
      >
        <TextInput kind="date" label={t("Date")} value={day} max={max} required onChange={setDay} />
        <span className="dialog-actions">
          <Button kind="text" onClick={onClose}>
            {t("Cancel")}
          </Button>
          <Button kind="text" type="submit">
            {t("Go")}
          </Button>
        </span>
      </form>
    </Dialog>
  );
}

type HistoryPhase = "idle" | "pending" | "failed";

/**
 * The line over the messages that says older ones are on their way, or did not come. Over the
 * list of them and not in it: it is none of them, and a list holds only its items (axe's
 * "list", which an item made `presentation` failed). Status updates do not redraw the
 * timeline or trigger its automatic viewport fill.
 */
function HistoryStatus({ report, opening, visible, onRetry, row, scroller }: {
  report: RefObject<((phase: HistoryPhase) => void) | undefined>;
  opening: boolean;
  visible: boolean;
  onRetry: () => void;
  row: RefObject<HTMLDivElement | null>;
  scroller: RefObject<HTMLDivElement | null>;
}) {
  const [phase, setPhase] = useState<HistoryPhase | "retrying">("idle");
  const retry = useRef<HTMLButtonElement>(null);
  const retryButton = useCallback((button: HTMLButtonElement | null) => {
    if (!button && retry.current && retry.current === document.activeElement) scroller.current?.focus({ preventScroll: true });
    retry.current = button;
  }, [scroller]);
  useLayoutEffect(() => {
    report.current = (next) => {
      setPhase((previous) => next === "pending" && previous === "failed" ? "retrying" : next);
    };
    return () => { report.current = undefined; };
  }, [report]);
  // The cache may deliver real messages before the timeline handle is available.
  const waiting = useShownAfter(undefined, visible && (opening || phase === "pending" || phase === "retrying"));
  const canRetry = visible && (phase === "failed" || phase === "retrying");
  return (
    <div ref={row} className="history-status">
      <span role="status" className="loading">
        {waiting && <>
          <span className="spinner small" aria-hidden="true" />
          {opening ? t("Opening…") : t("Loading older messages…")}
        </>}
        {!waiting && canRetry && t("Older messages could not be loaded.")}
      </span>
      {canRetry && (
        <button type="button" ref={retryButton} aria-disabled={phase === "retrying" || undefined} onClick={() => {
          if (phase === "failed") onRetry();
        }}>
          {t("Try again")}
        </button>
      )}
    </div>
  );
}

/**
 * What the very file that was looked at goes by among `items` (`filesOf`), where its message still
 * holds it. (Not whether it has the same words: a list of the room's files can be from before they
 * were corrected.)
 */
function fileAmong(items: TimelineItem[], file: GalleryItem): string | undefined {
  const item = items.find((one): one is EventItem => one.kind === "event" && one.actionable && one.event_id === file.eventId && one.sender === file.from.id);
  return item && filesOf(item).find(({ body }) =>
    body.source === file.body.source && body.media === file.body.media && body.filename === file.body.filename && body.mime === file.body.mime,
  )?.id;
}

/**
 * Forwarding messages of `timeline` to other conversations, after `words` of the user's own where
 * they wrote any. To one, `say` tells where it went, and `onGone` is called then (and before
 * that, where it takes a while, that it is on its way: a file is fetched first, and goes up
 * again); to several, or where it did not go, how it went in each stands in `sending`, to be
 * shown for as long as that is wanted (SendTo.tsx). What `forwardTo` gives back is settled once
 * `timeline` is done with it.
 */
function useForwarding(client: Client, timeline: Timeline | undefined, say: (words: string) => void) {
  // Messages forwarded to several conversations at once: where, and how it went in each so
  // far, while that is shown (SendTo.tsx).
  const [sending, setSending] = useState<Sending & { ids: string[]; words: string }>();
  const heard = (to: RoomSummary[], one: SentTo) =>
    setSending((was) => (was?.rooms === to ? { ...was, outcomes: new Map(was.outcomes).set(one.room_id, one) } : was));
  const forwardNow = useRef<(ids: string[], to: RoomSummary[], words: string, onGone?: () => void) => Promise<void>>(async () => undefined);
  forwardNow.current = (ids, to, words, onGone) => {
    if (!timeline || ids.length === 0 || to.length === 0) return Promise.resolve();
    const run = { rooms: to, outcomes: new Map<string, SentTo>(), ids, words };
    // To several: how it goes in each is shown as it comes. To one: where it went, once it has.
    const several = to.length > 1;
    const room = to[0]?.name || t("the room");
    if (several) setSending(run);
    const long = several ? undefined : setTimeout(() => say(t("Forwarding to {room}…", { room })), 1_000);
    return afterSends(
      to.map((r) => r.id),
      () => {
        // (Until the core has it in its queue, a file is nowhere but in this page: sendOrder.ts.)
        let queued = () => {};
        const inQueue = new Promise<void>((there) => (queued = there));
        void besideOrder(() => inQueue);
        return timeline.forwardToRooms(ids, to.map((r) => r.id), words, (one) => heard(to, one), queued).finally(queued);
      },
    ).finally(() => clearTimeout(long)).then(
      (all) => {
        // (Heard already as each came; once more, whole, for any that was not.)
        if (several) return all.forEach((one) => heard(to, one));
        const [one] = all;
        if (!one) return;
        if (one.sent) {
          say(ids.length === 1 ? t("Forwarded to {room}.", { room }) : t("{n} forwarded to {room}.", { n: ids.length, room }));
          onGone?.();
        } else setSending({ ...run, outcomes: new Map([[one.room_id, one]]) });
      },
      (e) => {
        const problem = e instanceof Error ? e.message : String(e);
        if (!several) {
          say(problem);
          return onGone?.();
        }
        // To several: said in each that was not heard of yet.
        setSending((was) => {
          if (was?.rooms !== to) return was;
          const failed = to.filter((r) => !was.outcomes.has(r.id)).map((r): [string, SentTo] => [r.id, { room_id: r.id, sent: false, why: "other", detail: problem, waiting: [] }]);
          return { ...was, outcomes: new Map([...failed, ...was.outcomes]) };
        });
      },
    );
  };
  const [forwardTo] = useState(() => (ids: string[], to: RoomSummary[], words: string, onGone?: () => void) => forwardNow.current(ids, to, words, onGone));
  // "Try again" for one of them: what waits there is sent once more; where nothing does, it is
  // forwarded anew, words and all.
  const forwardAgain = (room: RoomSummary) => {
    const run = sending;
    const outcome = run?.outcomes.get(room.id);
    if (!run || !timeline) return;
    setSending((was) => {
      if (was?.rooms !== run.rooms) return was;
      const outcomes = new Map(was.outcomes);
      outcomes.delete(room.id);
      return { ...was, outcomes };
    });
    const tried: Promise<SentTo | undefined> = outcome && outcome.waiting.length > 0
      ? client.sendAgain(room.id, outcome.waiting)
      : timeline.forwardToRooms(run.ids, [room.id], run.words, () => undefined).then(([one]) => one);
    tried.then(
      (one) => one && heard(run.rooms, one),
      (e) => heard(run.rooms, { room_id: room.id, sent: false, why: "other", detail: e instanceof Error ? e.message : String(e), waiting: outcome?.waiting ?? [] }),
    );
  };
  return { forwardTo, forwardAgain, sending, setSending };
}

/**
 * A picture or video of the room's files, forwarded from where it was looked at: where to is
 * asked over the files, which stay as they were, the conversation too. A file of the room is
 * known by its message's event alone, so that is opened out of sight meanwhile, and stays open
 * until it has gone or was given up. Deleted meanwhile, or the room left, nothing goes.
 */
function FileForward({ client, roomId, file, onSaid, onOpenRoom, onDone }: {
  client: Client;
  roomId: string;
  file: GalleryItem;
  onSaid: (words: string) => void;
  onOpenRoom: (roomId: string) => void;
  onDone: () => void;
}) {
  const rooms = useContext(KnownRooms);
  const suspended = useSuspended();
  const [items, setItems] = useState<TimelineItem[]>([]);
  const [timeline, setTimeline] = useState<Timeline>();
  const [failed, setFailed] = useState(false);
  // Where it is to go, once that was chosen, and with what words; and whether it went on its way.
  const [to, setTo] = useState<{ rooms: RoomSummary[]; words: string }>();
  const [going, setGoing] = useState(false);
  const { forwardTo, forwardAgain, sending, setSending } = useForwarding(client, timeline, onSaid);
  const run = useRef<Promise<void>>(undefined);
  const ended = useRef({ onSaid, onDone });
  ended.current = { onSaid, onDone };
  useEffect(() => {
    let closed = false;
    let opened: Timeline | undefined;
    client.openTimeline(roomId, (next) => !closed && setItems(next), undefined, file.eventId).then(
      (open) => {
        if (closed) return open.close();
        setTimeline((opened = open));
      },
      () => !closed && setFailed(true),
    );
    return () => {
      closed = true;
      // (The room left for another meanwhile: closed once what was chosen has gone.)
      void (run.current ?? Promise.resolve()).then(() => opened?.close());
    };
  }, [client, roomId, file.eventId]);
  const here = rooms.find((r) => r.id === roomId);
  const may = !suspended && here?.membership === "joined";
  const elsewhere = may ? destinations(rooms, roomId) : [];
  const item = timeline && fileAmong(items, file);
  const lost = !going && (failed || (timeline && !item) || elsewhere.length === 0);
  useEffect(() => {
    if (!lost) return;
    ended.current.onSaid(t("That message cannot be shown."));
    ended.current.onDone();
  }, [lost]);
  useEffect(() => {
    if (going || lost || !to || !item) return;
    setGoing(true);
    run.current = forwardTo([item], to.rooms, to.words, () => ended.current.onDone());
  }, [going, lost, to, item, forwardTo]);
  // (Another account comes on screen: nothing of this one's stays over it.)
  useEffect(() => {
    const cancel = () => ended.current.onDone();
    window.addEventListener(LEAVING_ACCOUNT, cancel);
    return () => window.removeEventListener(LEAVING_ACCOUNT, cancel);
  }, []);
  if (sending) {
    return (
      <SentSummary
        client={client}
        sending={sending}
        onAgain={forwardAgain}
        onOpen={(id) => {
          onDone();
          onOpenRoom(id);
        }}
        onClose={() => {
          setSending(undefined);
          onDone();
        }}
      />
    );
  }
  return to || lost ? null : <ChooseRooms client={client} rooms={elsewhere} onChosen={(rooms, words) => setTo({ rooms, words })} onClose={onDone} />;
}

/** The first message under the line above what is new, by its ID; none where there is no line. */
function eventUnderLine(items: TimelineItem[]): string | undefined {
  const line = items.findIndex((i) => i.kind === "read_marker");
  const under = line < 0 ? undefined : items.slice(line + 1).find((i) => i.kind === "event");
  return under?.kind === "event" ? under.event_id ?? under.id : undefined;
}

function Messages({
  client,
  items,
  timeline,
  onReply,
  onEdit,
  onPerson,
  sought,
  onSought,
  around,
  seekLoads,
  onLatest,
  downInstead,
  answering,
  latest,
  leftAt,
  leftFar,
  onJumpTo,
  toDates,
  unmark,
  onForward,
}: {
  client: Client;
  items: TimelineItem[];
  timeline?: Timeline;
  onReply: (item: EventItem) => void;
  onEdit: (item: EventItem) => void;
  /** Called with the Matrix ID of someone whose name in a message was clicked. */
  onPerson: (userId: string) => void;
  /** A message to go to; a place (a day, the line above what is new) is not marked. */
  sought?: { eventId: string; place?: boolean };
  onSought: (found: boolean) => void;
  /** Called with a picture or video that was looked at and is to be forwarded. */
  onForward: (file: GalleryItem) => void;
  /** Whether this is a part of the room around an older message, not its latest. */
  around?: boolean;
  /** Thread history is paged in place. A live room can switch to a timeline around the target. */
  seekLoads: number;
  /** Called when the reader has moved down to the latest from such a part. */
  onLatest?: () => void;
  /** Whether the box stands under such a part, in the place of the banner that leads back: then the button in the corner does. */
  downInstead?: boolean;
  /** The message being answered or changed in the box, by its item ID: it stays in sight as the box makes room for its card. */
  answering?: string;
  /** Where the way to the latest message is kept, for what leads there from outside the messages: the box, when it sends. */
  latest?: { current: (() => void) | undefined };
  /** Where the reader left the room the last time, by event ID; it need not be loaded. */
  leftAt?: string;
  /** Whether that place lies further back than what is loaded. */
  leftFar?: boolean;
  /** Called to go to a message that is not among those loaded. */
  onJumpTo?: (eventId: string) => void;
  /** Whether a day's line leads to other days (in the room's own conversation, not a thread). */
  toDates?: boolean;
  /** Where the way to take the mark off the message gone to is kept, for the box: writing does. */
  unmark?: { current: (() => void) | undefined };
}) {
  const scroller = useRef<HTMLDivElement>(null);
  // The menu of a day's line, where one is open.
  const [dayMenuAt, setDayMenuAt] = useState<MenuPoint>();
  // A message that arrives while the conversation is open, or is sent from here, and asks
  // for an effect plays it over the messages: once, and only if it is new, not one that
  // was there when the conversation was opened or that is loaded from further back.
  const newestSeen = useRef<string>(undefined);
  useEffect(() => {
    const events = items.filter((i): i is EventItem => i.kind === "event");
    const before = newestSeen.current;
    newestSeen.current = events.at(-1)?.id;
    if (!before || around) return;
    const at = events.findIndex((e) => e.id === before);
    if (at < 0) return;
    const asked = events.slice(at + 1).findLast((e) => e.effect && Date.now() - e.timestamp < EFFECT_FRESH);
    if (asked?.effect && scroller.current && effectsWanted()) playEffect(asked.effect, scroller.current);
  }, [items, around]);
  useEffect(() => () => stopEffect(), []);
  const pinned = useRef(!around); // whether the view follows new messages
  // While it does, the browser keeps no place of its own among them (`overflow-anchor`): the
  // view is brought to the end here after every change, and a place that the browser kept as
  // well moved it up again (Safari's engine did, as the place of who has read went from one
  // message to the next). Away from the end the browser keeps the place, where it can: what
  // comes in or grows above does not move what is being read. (Set as it changes, before the
  // next change to the messages is laid out.)
  const anchoring = useRef<boolean>(undefined);
  const follow = (on: boolean) => {
    pinned.current = on;
    if (anchoring.current === !on) return;
    anchoring.current = !on;
    scroller.current?.style.setProperty("overflow-anchor", on ? "none" : "auto");
  };
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useLayoutEffect(() => follow(pinned.current), []);
  // The place kept while older messages load: a message in sight and how far down the view its
  // foot stood (see `placeHeld`), and how far the view stood from the end of the conversation,
  // for where that message is gone.
  const anchor = useRef<{ row: Element | undefined; foot: number; fromEnd: number }>(undefined);
  const height = useRef(0); // how high all the messages were after the last update
  const fits = useRef(0); // how much of them the view had room for then
  const lastTop = useRef(0); // where the view stood at the last scroll
  const lastHeight = useRef(0); // and how high the messages were then
  const lastRoom = useRef(0); // and how much room the view had for them
  const movedUp = useRef(0); // when the reader last moved towards older messages
  const backAtEnd = useRef<ReturnType<typeof setTimeout>>(undefined); // see `onScroll`
  useEffect(() => () => clearTimeout(backAtEnd.current), []);
  // When the reader last did what moves the view itself (BY_HAND), and whether that was a
  // moment ago: the wheel, a finger that moves, a key, the scrollbar (a press on the scroller's
  // own), the wheel's button; a scroll in that moment counts as well, as a drag or a fling goes
  // on. Not a click or a tap on something in it, nor Enter or Space on that, which only change
  // what is there: a press on "Play video" is not a move away from the end.
  const scrolled = useRef(0);
  const scrolling = () => performance.now() - scrolled.current < BY_HAND;
  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const noted = (e: Event) => {
      const inside = e.target instanceof Node && el.contains(e.target);
      const paging = e instanceof KeyboardEvent && (e.key === "PageUp" || e.key === "PageDown");
      const pressing = e.target !== el && (e instanceof KeyboardEvent ? e.key === "Enter" || e.key === " " : e.type === "touchstart" || (e instanceof PointerEvent && e.button === 0));
      if ((inside && !pressing) || paging) scrolled.current = performance.now();
    };
    const kinds = ["wheel", "keydown", "pointerdown", "touchstart", "touchmove"];
    for (const kind of kinds) window.addEventListener(kind, noted, { capture: true, passive: true });
    return () => {
      for (const kind of kinds) window.removeEventListener(kind, noted, { capture: true });
    };
  }, []);
  const loading = useRef<Promise<boolean>>(undefined);
  // A load of older messages that was answered, until what it brought is drawn: what stood at
  // the top of the conversation as drawn when its answer came (`drawnTop`: the room's start if
  // it was there, and its first message), and the moment after which the next load may begin
  // all the same (OLDER_DRAWN_WITHIN). Until then none does (`loadOlder`).
  const unseen = useRef<{ top: string; timer: ReturnType<typeof setTimeout> }>(undefined);
  const drawnTop = useRef("");
  // (Has the conversation drawn anew, which asks for more where the view is near its top.)
  const [, lookAgain] = useState(0);
  const historyStatus = useRef<((phase: HistoryPhase) => void) | undefined>(undefined);
  const historyRow = useRef<HTMLDivElement>(null);
  /**
   * The place to keep while older messages load (`anchor`): the first message at least partly
   * in sight (not a day's line, which moves up as more of its day comes in above it), and how
   * far down the view its foot stands (its foot: the first of a run of one sender's messages
   * loses their name at its top once more of theirs comes in above it). Not only how far the
   * view stands from the end, as it was: a message that came in below while the load was on its
   * way grew the conversation as well, and was taken for what came in above, so that the
   * reader's view moved down by its row (a video's test, once against the lab asaroton on 3
   * December 2026, where the wheel had gone up near the top).
   */
  const placeHeld = (el: HTMLElement) => {
    const view = el.getBoundingClientRect().top;
    let row: Element | undefined;
    for (const li of list.current?.children ?? []) {
      if (!(li instanceof HTMLElement) || li.dataset.item === undefined || li.classList.contains("divider")) continue;
      row = li;
      if (li.getBoundingClientRect().bottom > view) break;
    }
    return { row, foot: row ? row.getBoundingClientRect().bottom - view : 0, fromEnd: el.scrollHeight - el.scrollTop };
  };
  const atStart = items.some((i) => i.kind === "timeline_start");
  // Going to a message that was asked for: older messages are loaded until it is among
  // them, then it is brought to the middle and marked (a place, as a day, only brought
  // there). A conversation that goes back further than that many loads does not show it.
  // (From the start: a part of the room opened at the message goes on looking for it,
  // and says so, without a moment between.)
  const [seeking, setSeeking] = useState<{ eventId: string; loads: number; place?: boolean } | undefined>(
    () => sought && { eventId: sought.eventId, loads: 0, place: sought.place },
  );
  // What there is to show, and the rows it is drawn in: changes of the room that follow each
  // other fold into one line (room-changes.ts), open for the one that is gone to. What is
  // counted, and what came last, goes by `events`; places among the rows by `visible`.
  const events = withoutEmptyDays(items.filter((i) => i.kind !== "event" || isVisible(i.body)));
  const [opened, setOpened] = useState<ReadonlySet<string>>(() => new Set());
  const drawn = useRef<Set<string>>(new Set());
  const visible = foldRoomChanges(events, opened, seeking?.eventId, drawn.current);
  // The line that was just opened or closed, and how far down the page it stood: it stays there.
  const toggled = useRef<{ line: HTMLElement; top: number }>(undefined);
  const toggle = (run: RoomChanges, line: HTMLElement) => {
    toggled.current = { line, top: line.getBoundingClientRect().top };
    setOpened((was) => {
      const now = new Set(was);
      for (const change of run.changes) {
        if (run.expanded) now.delete(changeId(change));
        else now.add(changeId(change));
      }
      return now;
    });
  };

  /**
   * Where the window would begin for its first item to be the one at `index`: the nearest
   * message there or above it (not a line, as of a day or of what is new, which can move or
   * be drawn anew), or the very first item.
   */
  const startAt = (index: number) => {
    for (let at = Math.min(index, visible.length - 1); at > 0; at--) {
      const { kind, id } = visible[at]!;
      if (kind === "event" || kind === "room_changes") return id;
    }
    return undefined;
  };

  // The tail window (WINDOW): what is drawn begins at the item `from`, by its ID, so that what
  // is loaded above it or taken away does not move it; without one, at the first item.
  // (A part of the room around an older message is drawn whole: it does not stay open long.)
  // Where `from` is gone (the line above what is new moved, the room was read in anew after a
  // gap in the sync), the first item still there of those drawn the last time takes its place.
  // (A conversation that opens with many items, as one this device holds much of may, opens
  // with the last WINDOW of them drawn, not all of them for a moment.)
  const [from, setFrom] = useState<string | undefined>(() => (around || visible.length <= 2 * WINDOW ? undefined : startAt(visible.length - WINDOW)));
  let first = 0;
  if (from !== undefined && !around) {
    first = visible.findIndex((i) => i.id === from);
    if (first < 0) first = Math.max(0, visible.findIndex((i) => drawn.current.has(i.id)));
  }
  useLayoutEffect(() => {
    drawn.current = new Set(visible.slice(first).map((i) => i.id));
  });
  // Where the window was made to begin higher up while what is read stays where it is: the
  // row that was the first drawn, and how far down the messages it stood. In the drawing that
  // has what came above it, the view is moved down by as much as that row was (Safari's engine
  // keeps no place of its own), and meanwhile the browser keeps none either. (Not as far from
  // the end as the view was at the word of the last scroll, as for older messages that come
  // in: an update so soon after a scroll comes before the word of the next one, and that put
  // the view back by one turn of the wheel.)
  const growing = useRef<{ to: string | undefined; row: HTMLElement; top: number }>(undefined);
  /** How far down the messages `row` stands, whatever the view's place among them. */
  const downTo = (row: Element, el: HTMLElement) => row.getBoundingClientRect().top - el.getBoundingClientRect().top + el.scrollTop;
  /** Lets the window begin at `to`; with `keep`, what is read stays where it is meanwhile. */
  const drawFrom = (to: string | undefined, keep = false) => {
    const el = scroller.current;
    const row = keep ? list.current?.querySelector<HTMLElement>(":scope > li[data-item]") : null;
    growing.current = el && row ? { to, row, top: downTo(row, el) } : undefined;
    el?.style.setProperty("overflow-anchor", growing.current || !anchoring.current ? "none" : "auto");
    // (Where all is drawn, "Show earlier messages" goes: if it has the focus, which coming to it
    // by the keys scrolls up to the top and so has more drawn, the focus goes to the first row,
    // not to the page.)
    if (to === undefined && earlierButton.current && document.activeElement === earlierButton.current) bring.current = visible[0]?.id;
    setFrom(to);
  };
  /**
   * Draws WINDOW_STEP more items above those drawn, where there are any, the view staying where
   * it is (the reader near the top of what is drawn); false where all that is loaded is drawn.
   */
  function drawEarlier(): boolean {
    if (first === 0) return false;
    drawFrom(startAt(first - WINDOW_STEP), true);
    return true;
  }
  /**
   * Lets go of what is drawn above the last WINDOW items, where twice that are drawn: for a
   * reader at the end only, whom the view is then brought to anyway (what goes is never seen).
   */
  function trimWindow() {
    const el = scroller.current;
    if (!el || around || seeking || visible.length - first <= 2 * WINDOW) return;
    const to = startAt(visible.length - WINDOW);
    const row = to === undefined ? null : list.current?.querySelector(`:scope > [data-item="${CSS.escape(to)}"]`);
    // (Where the rest would not reach far above the view, nothing goes: see WINDOW_SPARE.)
    if (row && el.scrollHeight - downTo(row, el) < el.clientHeight + WINDOW_SPARE) return;
    drawFrom(to);
  }

  // In a part of the room around an older message, newer ones are loaded as the reader
  // moves down; at the latest, the room as it goes on takes over.
  const loadingNewer = useRef(false);
  function loadNewer() {
    if (!around || !timeline || loadingNewer.current) return;
    loadingNewer.current = true;
    timeline
      .paginateForwards()
      .then((latest) => latest && onLatest?.())
      .catch((e) => console.warn("could not load newer messages", e))
      .finally(() => {
        loadingNewer.current = false;
      });
  }

  // A load of older messages that failed is said where they would be, and tried again by
  // itself a while later, later after every failure in a row, for as long as the reader is at
  // the top. It was tried again only when something else drew the conversation anew. A gap in
  // what the sync brought (a night away, every start of the page where the newest message is
  // one's own) leaves a conversation with its newest message alone until older ones are
  // loaded; where that load failed and nothing else happened in the room, it stayed so, a
  // conversation of one message with nothing above it, until the page was loaded again. (A load that is never answered is given up in the
  // worker, core/patience.ts, and so fails too.)
  const againAfter = useRef(0);
  const again = useRef<ReturnType<typeof setTimeout>>(undefined);
  // (When the place is let go of after a load: OLDER_SHOWS_WITHIN.)
  const letGo = useRef<ReturnType<typeof setTimeout>>(undefined);
  useLayoutEffect(() => () => {
    loading.current = undefined;
    clearTimeout(again.current);
    clearTimeout(letGo.current);
    clearTimeout(unseen.current?.timer);
    unseen.current = undefined;
  }, []);

  function loadOlder() {
    const el = scroller.current;
    if (!el || !timeline || loading.current || unseen.current || atStart || again.current !== undefined) return;
    clearTimeout(letGo.current);
    anchor.current = placeHeld(el);
    const page = timeline.paginateBackwards();
    loading.current = page;
    historyStatus.current?.("pending");
    page
      .then(
        (reachedStart) => {
          if (loading.current !== page) return;
          againAfter.current = 0;
          historyStatus.current?.("idle");
          return reachedStart;
        },
        (e) => {
          if (loading.current !== page) return;
          console.warn("could not load older messages", e);
          againAfter.current = Math.min(againAfter.current * 2 || OLDER_AGAIN_AFTER, OLDER_AGAIN_AT_MOST);
          again.current = setTimeout(() => {
            again.current = undefined;
            const now = scroller.current;
            if (now && now.scrollTop < 300) older.current();
            else setSeeking((wanted) => wanted && { ...wanted });
          }, againAfter.current);
          historyStatus.current?.("failed");
          return undefined;
        },
      )
      .then((reachedStart) => {
        if (loading.current !== page) return;
        loading.current = undefined;
        // What the load brought can come after its answer as well as before it: the place is
        // kept a moment longer. (It was let go of at once, and what came after that, the line
        // of the room's beginning, say, moved what was read down: in Chromium at the very top,
        // where it keeps no place of its own, and in Safari anywhere.)
        clearTimeout(letGo.current);
        letGo.current = setTimeout(() => (anchor.current = undefined), OLDER_SHOWS_WITHIN);
        // A message that is being looked for is looked for again now that the next load
        // may begin, whatever the items did. Its next step waited for the items to change
        // once; but what a load brings can come before its answer does, or nothing comes
        // at all (a load that failed, or one of the part of the room that was left as
        // another opened), and then the looking stood still for good: a day chosen after
        // "The beginning", once in 19 against Synapse on 26 November 2026, where the load
        // of the part left behind answered after the latest had opened.
        setSeeking((now) => now && { ...now });
        // The next load waits until what this one brought is drawn (`unseen`): its answer and
        // its messages come by separate ways, and the answer can come first. The next was
        // asked for at once, while the view still stood near the top of what had been drawn
        // before: as a room was opened, now and then a second load of 30 began before what
        // the first brought was drawn, which alone filled the view; and where what a load
        // brought came a quarter of a second after its answer, six or seven began in a row
        // (a browser test, 23 December 2026). Once something new stands at the top, the
        // drawing that has it asks for more where the view is still near it (below). Where
        // nothing new comes, as from a stretch of history that holds nothing that is shown
        // (changes to the room that are no one's words), it is asked a moment later, drawn
        // anew: the reader is still at the top, with no scrolling left to ask for the next
        // stretch with; and so on until something appears above or the room begins. (Not
        // after a load that failed: that is tried again by itself, `again`.)
        if (reachedStart !== undefined) {
          clearTimeout(unseen.current?.timer);
          unseen.current = {
            top: drawnTop.current,
            timer: setTimeout(() => {
              unseen.current = undefined;
              lookAgain((n) => n + 1);
              // (A message that is being looked for takes its next step as well.)
              setSeeking((now) => now && { ...now });
            }, OLDER_DRAWN_WITHIN),
          };
        }
      });
    return true;
  }
  // The newest version of the above, for when it calls on itself after an update; where not
  // all that is loaded is drawn, more of that is drawn first.
  const older = useRef<() => void>(loadOlder);
  older.current = () => {
    if (!drawEarlier()) loadOlder();
  };

  useLayoutEffect(() => {
    const el = scroller.current;
    if (!el) return;
    // What the last load of older messages brought is drawn once something new stands at the
    // top: the next may begin (`unseen`).
    const top = `${atStart} ${items.find((i) => i.kind === "event")?.id ?? ""}`;
    if (unseen.current && unseen.current.top !== top) {
      clearTimeout(unseen.current.timer);
      unseen.current = undefined;
    }
    drawnTop.current = top;
    // Where the reader is, read off the view itself: its place now, against the height
    // it had before this update. Not what the last scroll event said: an update can
    // come between a scroll and the word of it, and would then undo the scroll.
    const was = height.current;
    const grew = el.scrollHeight - was;
    // (Against the room the view had then, too: the box for writing a message coming
    // or going changes how much of the conversation fits, without anyone scrolling.)
    // (And when there is less than there was, as when a long message is cut short or the
    // conversation is read in anew, the view is brought down to the new end by the
    // browser: a reader who is found there was at the end, however far that moved.)
    // (And whoever has not moved it a moment ago has not moved it: the browser has, in the
    // very layout that put messages in. Safari's engine did, by 20 to 28 pixels in
    // Playwright's WebKit on Linux, and by the look of it by more now and then on a Mac:
    // taken for the reader having moved up from the end, what came next was not followed,
    // with no button to the latest either, which is offered only from further up,
    // AWAY_FROM_END.)
    // (Moved it as `scrolling` has it: a press on something in the view is no move of it. A
    // press counted once: older messages that came in a moment after "Play video" was pressed
    // at the end of a short conversation came with the view 60 pixels up in Playwright's
    // WebKit, which let go of the end, and the player was then brought into view by its edges,
    // 109 pixels above it: chat.spec's video in a low view, 5 times in 6 against the lab
    // Synapse, 4 December 2026.)
    const stillAtEnd = grew < 0 && el.scrollHeight - el.scrollTop - el.clientHeight < 60;
    const atEnd = pinned.current && (was === 0 || was - el.scrollTop - fits.current < 60 || stillAtEnd || !scrolling());
    follow(atEnd);
    // (The window drawn from higher up as the reader came near its top: in the drawing that
    // has it, see `growing`.)
    const grown = growing.current && growing.current.to === from ? growing.current : undefined;
    if (grown) {
      growing.current = undefined;
      el.style.setProperty("overflow-anchor", anchoring.current ? "auto" : "none");
    }
    // A run of changes that was opened or closed: its line stays where it was. At the end, what
    // opens is brought into sight, as whatever comes there, and the end is followed on; but the
    // line itself never goes out above the view.
    const turned = toggled.current;
    toggled.current = undefined;
    if (turned?.line.isConnected) {
      const top = () => turned.line.getBoundingClientRect().top;
      if (atEnd) {
        el.scrollTop = el.scrollHeight;
        el.scrollTop -= Math.max(0, el.getBoundingClientRect().top - top());
      } else el.scrollTop += top() - turned.top;
      follow(!shortOfEnd(el));
      setAway(el.scrollHeight - el.scrollTop - el.clientHeight > AWAY_FROM_END);
      if (anchor.current) anchor.current = placeHeld(el);
    } else if (atEnd) el.scrollTop = el.scrollHeight;
    else if (grown) {
      if (grown.row.isConnected) el.scrollTop += downTo(grown.row, el) - grown.top;
    }
    // Older messages came in above: what was on screen stays where it was. (Only for
    // what came: moving up by what went away would leave the reader at the top.) The
    // message held (`placeHeld`) is put back where it stood in the view, not moved down by
    // what came: a browser may have kept it in place already (Chromium does when something
    // is put in above what is on screen, except at the very top; Safari never does), and
    // moving it once more left the line that "Jump to first unread" had gone to just out of
    // sight. What came in below moves it not, and so moves the view not either. (Where that
    // message is gone, the view is put as far from the end as it was.) Never by more than all
    // that came: the core moves messages now and then as a load brings them again, and the
    // message held was once among them, gone from the top of the view to the foot of the
    // conversation, where the view followed it and no more was loaded (3 December 2026).
    else if (anchor.current && grew > 0) {
      const { row, foot, fromEnd } = anchor.current;
      if (!row?.isConnected) el.scrollTop = el.scrollHeight - fromEnd;
      else {
        const down = row.getBoundingClientRect().bottom - el.getBoundingClientRect().top - foot;
        if (down > 0) el.scrollTop += Math.min(down, grew);
        // (And up, by as much as the browser moved the view too far, where it keeps a place of
        // its own: Playwright's WebKit did by 28 pixels, the name that the first message of the
        // load before lost above the view, as a load brought more of the same sender's in above
        // that: chat.spec's message that comes while older ones load, 3 times in 24 against the
        // lab asaroton, 4 December 2026. Not while the reader moves the view: then the update
        // came between a scroll and the word of it, and the scroll is theirs.)
        else if (down < 0 && !scrolling()) el.scrollTop += Math.max(down, -grew);
      }
    }
    height.current = el.scrollHeight;
    fits.current = el.clientHeight;
    // At the end, what is drawn above the window goes (before what has just come rises into
    // place, below).
    if (atEnd && !turned) trimWindow();
    // A short room does not fill the screen: fetch history until it does. Not while a
    // message is looked for, which loads what it needs itself and counts it: asked for
    // here at every turn, a load would always be on its way when the looking took its next
    // step, which would then never come to its last. (And the first turn of a part of the
    // room just opened still shows the part before it, whose loads lead nowhere.)
    // (More of what is loaded is drawn first, where not all of it is.)
    // (And each load once what the one before it brought is drawn: see `unseen`.)
    // And near the top of what is drawn, as a scroll there does: an update can leave the view
    // there without a scroll. In a room just opened, the latest 21 messages stood drawn with
    // the view 235 pixels from their top, though four loads of older ones had been answered,
    // and nothing more was drawn or loaded until the reader moved it (chat.spec's "a message
    // that comes while older ones load", now and then against the lab Synapse once a timeline
    // took its senders' profiles anew as the room's members came, 18 December 2026).
    const short = el.scrollHeight - (historyRow.current?.offsetHeight ?? 0) <= el.clientHeight + 40;
    if ((short || el.scrollTop < 300) && !seeking && !drawEarlier()) loadOlder();
  });

  // What is in the conversation also changes height without this being drawn again: a
  // picture or a link's card arrives inside a message, the typeface comes in, the window
  // or the box for writing changes size. A reader who is at the end stays at the end
  // through that too, not a little above it. (The line over the messages about older ones as
  // well, which is beside their list and not in it.)
  const list = useRef<HTMLOListElement>(null);
  useEffect(() => {
    const el = scroller.current;
    const all = list.current;
    if (!el || !all) return;
    // Where the view begins on the page: a bar that comes or goes over it (what is pinned, a call)
    // moves its top, not what is being read further back, which stays where it is on the screen:
    // the view goes along by as much, in every step of the bar's opening. (Not while the
    // conversation is out of sight, behind a panel on a narrow page: then it has no place.)
    let top = el.clientHeight > 0 ? el.getBoundingClientRect().top : undefined;
    const watching = new ResizeObserver(() => {
      const now = el.clientHeight > 0 ? el.getBoundingClientRect().top : undefined;
      if (now !== undefined) {
        if (top !== undefined && !pinned.current) el.scrollTop += now - top;
        top = now;
      }
      if (pinned.current && shortOfEnd(el)) el.scrollTop = el.scrollHeight;
      height.current = el.scrollHeight;
      fits.current = el.clientHeight;
    });
    watching.observe(all);
    if (historyRow.current) watching.observe(historyRow.current);
    watching.observe(el);
    return () => watching.disconnect();
  }, []);
  // A player that has come in a message, once the browser knows how long it plays (IntoView):
  // where the reader follows the end, the end is kept, all that is under the player with it;
  // elsewhere, all of the player is brought into view. Brought there at the end too, a player
  // higher than the view (a device held on its side) had its foot put at the foot of the view,
  // which took the view up by all that is under it in its message, its "Save" line and its time;
  // that was taken for the reader going up, and nothing that came was followed (3 December 2026).
  const [intoView] = useState(() => (element: Element) => {
    const el = scroller.current;
    if (!el || !pinned.current) element.scrollIntoView({ block: "nearest" });
    else if (shortOfEnd(el)) el.scrollTop = el.scrollHeight;
  });

  // The message gone to, marked on the tertiary container until the reader moves away from
  // it: scrolls until no part of it is in sight, or begins to write (as on Android and
  // iOS, for every way to a message: a link, a search, what is pinned).
  const [shown, setShown] = useState<string>();
  useEffect(
    () => setSeeking((now) => (now && now.eventId === sought?.eventId ? now : sought && { eventId: sought.eventId, loads: 0, place: sought.place })),
    [sought],
  );
  useLayoutEffect(() => {
    if (!seeking) return;
    const message = scroller.current?.querySelector(`[data-event-id="${CSS.escape(seeking.eventId)}"]`);
    // Loaded, but above what is drawn (WINDOW): drawn from a few rows above it on, and found
    // in the next turn, the drawing that has it. (Not followed at the end meanwhile, where
    // what is drawn would be let go of again.)
    const above = message || first === 0 ? -1 : visible.slice(0, first).findIndex((i) => i.kind === "event" && i.event_id === seeking.eventId);
    if (above >= 0) {
      follow(false);
      drawFrom(startAt(above - 3));
      setSeeking({ ...seeking });
    } else if (message) {
      follow(false);
      message.scrollIntoView({ block: "center" });
      // Older messages that are still on their way keep the view where it is now, not
      // where it was when they were asked for.
      const el = scroller.current;
      if (el && anchor.current) anchor.current = placeHeld(el);
      // (A change of the room: its run stays open once it is found.)
      const change = events.find((i) => folds(i) && i.event_id === seeking.eventId);
      if (change) setOpened((was) => new Set(was).add(seeking.eventId));
      setShown(seeking.place ? undefined : seeking.eventId);
      setSeeking(undefined);
      onSought(true);
    } else if (atStart || seeking.loads >= seekLoads) {
      // Not at once: the start of a room that this device holds in full is announced a
      // moment before the messages that lead up to it are there; and what the last load
      // brought shows a moment after it (and sooner when it does: the items move).
      const timer = setTimeout(
        () => {
          setSeeking(undefined);
          onSought(false);
        },
        atStart || loading.current ? SEEK_GRACE : SEEK_SETTLE,
      );
      return () => clearTimeout(timer);
    } else if (timeline && !loading.current && loadOlder()) {
      setSeeking({ ...seeking, loads: seeking.loads + 1 });
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [seeking, items, timeline]);
  // Whether no part of the message `eventId` is in sight: scrolled away from.
  const outOfSight = (eventId: string) => {
    const el = scroller.current;
    const message = el?.querySelector(`[data-event-id="${CSS.escape(eventId)}"], [data-event="${CSS.escape(eventId)}"]`);
    if (!el || !message) return false;
    const view = el.getBoundingClientRect();
    const it = message.getBoundingClientRect();
    return it.bottom <= view.top || it.top >= view.bottom;
  };
  // Writing in the box is moving on from it too: the box says so here.
  useEffect(() => {
    if (!unmark) return;
    unmark.current = () => setShown(undefined);
    return () => {
      unmark.current = undefined;
    };
  }, [unmark]);

  // Whether the reader has moved up from the end by more than a little: then a button in
  // the corner says so, and leads back down. (A part of the room around an older message
  // has its own way back, under it; where the box stands there instead, the button is there
  // all along, and leads to the latest.)
  const [away, setAway] = useState(false);
  // While they are at the end and look at this page, they see what comes in: the core is told
  // so, and draws no line above it as new. A line that was there when they came stays.
  useEffect(() => {
    if (!timeline || around) return;
    const tell = () => void timeline.watching(!away && attending()).catch(() => {});
    tell();
    const stop = onAttention(tell);
    return () => {
      stop();
      void timeline.watching(false).catch(() => {});
    };
  }, [timeline, around, away]);
  // The last message that was there while the reader was at the end: what others have
  // said after it has come in below the edge, and is counted on that button.
  const lastEvent = events.findLast((i) => i.kind === "event")?.id;
  const lastAtEnd = useRef<string>(undefined);
  useLayoutEffect(() => {
    if (pinned.current) lastAtEnd.current = lastEvent;
  });
  // What comes after the latest that was there, while the conversation is open, rises and
  // fades into its place (motion.ts): someone else's message and one's own alike. Not what
  // was there when the conversation was opened, nor what is loaded from further back, nor,
  // in a part of the room around an older message, what is loaded further on. Only its
  // drawing moves: the conversation is as long as it is at once, and the reader at the end
  // (kept there above, before this) stays there.
  const shownItems = useRef<Set<string>>(undefined);
  const shownSince = useRef(0);
  useLayoutEffect(() => {
    const ids = events.map((i) => i.id);
    const before = shownItems.current;
    shownItems.current = new Set(ids);
    if (!before || before.size === 0) {
      shownSince.current = performance.now();
      return;
    }
    if (around || performance.now() - shownSince.current < LOADING_SETTLES) return;
    const last = ids.findLastIndex((id) => before.has(id));
    const come = ids.slice(last + 1);
    if (last < 0 || come.length === 0 || come.length > ARRIVING_AT_ONCE) return;
    for (const id of come) {
      const row = list.current?.querySelector(`:scope > [data-item="${CSS.escape(id)}"]`);
      if (row) arrive(row);
    }
  });
  /**
   * Brings the reader to the latest message, where what comes next is followed again: for
   * the button in the corner, and for the box when it sends a message.
   */
  function toLatest() {
    // In a part of the room around an older message the latest is not here: the room is
    // opened at it.
    if (around) return onLatest?.();
    const el = scroller.current;
    if (!el) return;
    follow(true);
    // She chose the end: a move upwards just before is over, and the scroll this
    // makes is not the start of one (else what comes next is not followed).
    movedUp.current = 0;
    lastAtEnd.current = lastEvent;
    el.scrollTop = el.scrollHeight;
    setAway(false);
    // What was read further up is let go of at once.
    trimWindow();
  }
  if (latest) latest.current = toLatest;
  // The message being answered or changed stays in sight as the box under the messages makes
  // room for its card (or comes, in an older part of the room): where its foot went under,
  // it is brought up as far as that, and not past its top. Only one that was in sight: one
  // out of sight further down (arrow up for the latest of one's own) leaves the view where
  // it is. (At the end the end is kept.)
  const roomBefore = useRef(0);
  useLayoutEffect(() => {
    const el = scroller.current;
    if (!answering || !el || pinned.current) return;
    const row = list.current?.querySelector(`:scope > [data-item="${CSS.escape(answering)}"]`);
    if (!row) return;
    const view = el.getBoundingClientRect();
    const it = row.getBoundingClientRect();
    const shrunk = Math.max(0, roomBefore.current - el.clientHeight);
    const wasInSight = it.top < view.bottom + shrunk && it.bottom > view.top;
    if (wasInSight && it.bottom > view.bottom) el.scrollTop += Math.max(0, Math.min(it.bottom - view.bottom, it.top - view.top));
  }, [answering]);
  useLayoutEffect(() => {
    roomBefore.current = scroller.current?.clientHeight ?? 0;
  });
  const leftAtIndex = away ? events.findIndex((i) => i.id === lastAtEnd.current) : -1;
  const newBelow = leftAtIndex < 0 ? 0 : events.slice(leftAtIndex + 1).filter((i) => i.kind === "event" && !i.is_own).length;
  // Whether the line above what is new lies further up than what is on screen: then a
  // button leads to it.
  const [unreadAbove, setUnreadAbove] = useState(false);
  // Once the line has been on screen, what is under it has been seen: the button is not
  // offered again as the conversation moves on and the line goes up out of sight. Until
  // the reader leaves the conversation without closing it (the page out of sight): the
  // core moves the line to where they left then, and that one is new. That they left there is
  // told (`leftAt`) once the server has it, which on a slow connection is long after they are
  // back: by then they may have seen the line where it is now, and it may have gone up out of
  // sight. So which line was seen goes by the message under it (`seenUnder`), and by `leftAt`
  // only where there is no line.
  const seenLine = useRef(false);
  const seenUnder = useRef<string>(undefined);
  const seenFor = useRef(leftAt);
  const under = eventUnderLine(events);
  if (under ? seenUnder.current !== under : seenFor.current !== leftAt) seenLine.current = false;
  seenFor.current = leftAt;
  const newLine = () => scroller.current?.querySelector<HTMLElement>("li.divider.unread");
  // The line where it is loaded and drawn (as it is unless it is the last item), but above what
  // is drawn (WINDOW): then it is above what is on screen, too.
  const lineAt = visible.findIndex((i) => i.kind === "read_marker");
  const lineAbove = lineAt >= 0 && lineAt < first && lineAt < visible.length - 1;
  // Going to the line where it is above what is drawn: it is drawn first, and gone to in the
  // drawing that has it.
  const toLine = useRef(false);
  useLayoutEffect(() => {
    if (!toLine.current) return;
    const line = newLine();
    if (!line) return;
    toLine.current = false;
    line.scrollIntoView({ block: "start" });
  });
  // The first row that "Show earlier messages" brought, by its item ID, which takes the focus
  // in the drawing that has it (and only for as long as it has it: a row is no place to
  // stop at on the way through by the keys); and whether it is being given, which is not
  // focus coming into the first rows by the keys (`onFocus` of the list).
  const bring = useRef<string>(undefined);
  const bringing = useRef(false);
  const earlierButton = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => {
    if (bring.current === undefined) return;
    const row = list.current?.querySelector<HTMLElement>(`:scope > [data-item="${CSS.escape(bring.current)}"]`);
    bring.current = undefined;
    if (!row) return;
    row.tabIndex = -1;
    row.addEventListener("blur", () => row.removeAttribute("tabindex"), { once: true });
    bringing.current = true;
    row.focus();
    bringing.current = false;
  });
  const lookForNew = () => {
    const el = scroller.current;
    const line = newLine();
    // (Seen only on a page in sight: what comes in under the line while it is not moves the
    // line up out of view unseen.)
    if (document.visibilityState === "visible" && el && line && line.getBoundingClientRect().bottom >= el.getBoundingClientRect().top) {
      seenLine.current = true;
      seenUnder.current = under;
    }
    // With much that is new, the place the reader left at is further back than what is
    // loaded: no line yet, and all the more reason for the button.
    const notLoaded = Boolean(leftAt) && !around && Boolean(leftFar);
    // Also where the place is no longer loaded once the line has been seen: at a sync answer
    // that says "limited" the SDK lets go of all but the latest messages (full_rooms.rs in the
    // core), and the button then led up to what had been read (2 December 2026).
    setUnreadAbove(!seenLine.current && (notLoaded || lineAbove || Boolean(el && line && line.getBoundingClientRect().bottom < el.getBoundingClientRect().top)));
  };
  useEffect(lookForNew);
  // The day of what is at the top of the view, shown over the conversation while the reader
  // moves through it, as WhatsApp does: it goes again after a moment of standing still, and
  // when that day's own line is there at the top. Today's too, as "Today": with nothing over
  // what was said today, that looked the same as its not working.
  const [topDay, setTopDay] = useState<{ at: number; shown: boolean }>();
  const dayGoes = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(dayGoes.current), []);
  const lookAtDay = () => {
    const el = scroller.current;
    const all = list.current;
    if (!el || !all) return;
    const top = el.getBoundingClientRect().top;
    const rows = all.querySelectorAll<HTMLElement>(":scope > li[data-at]");
    // The first row that reaches below the top edge, sought by halves.
    let low = 0;
    let high = rows.length;
    while (low < high) {
      const middle = (low + high) >> 1;
      if (rows.item(middle).getBoundingClientRect().bottom <= top) low = middle + 1;
      else high = middle;
    }
    const row = rows[low];
    const at = row ? Number(row.dataset.at) : NaN;
    const dayLineThere = [row, rows[low + 1]].some((r) => r?.classList.contains("divider") && r.getBoundingClientRect().top < top + 56);
    if (Number.isNaN(at) || pinned.current || dayLineThere) {
      setTopDay((was) => was && { ...was, shown: false });
      return;
    }
    setTopDay({ at, shown: true });
    clearTimeout(dayGoes.current);
    dayGoes.current = setTimeout(() => setTopDay((was) => was && { ...was, shown: false }), 1500);
  };
  // The latest message that the server has: if it is the user's own, it carries the mark
  // that says so, as in Element.
  const latestWithServer = events.findLast(
    (i) => i.kind === "event" && i.event_id !== null && i.send_state?.state !== "sending" && i.send_state?.state !== "failed",
  )?.id;
  // What every row is given stays the same from one drawing to the next while its message
  // does not change, and then the row is not drawn again: its item, which is the very object
  // it was while it does not change (Client.openTimeline), the ways back up, and what it
  // reads around it. The rooms as the rows read them change only with what they read; the
  // room list itself, to forward to, is read as it is when it is needed.
  const asked = useRef({ onReply, onEdit, onPerson });
  asked.current = { onReply, onEdit, onPerson };
  const [rowWays] = useState(() => ({
    reply: (item: EventItem) => asked.current.onReply(item),
    edit: (item: EventItem) => asked.current.onEdit(item),
    person: (userId: string) => asked.current.onPerson(userId),
  }));
  const roomId = useContext(RoomContext);
  const hidden = useMediaHidden(roomId, false);
  const mediaAsked = useContext(MediaAskedContext);
  const [viewing, setViewing] = useState<string>();
  // The choice of when pictures show, offered once by the latest message drawn of which
  // something waits to be asked for, until it is made (MediaOffer.tsx).
  const offered = useMediaOffered();
  const offerBy =
    offered && hidden
      ? visible.slice(first).findLast((i): i is EventItem => i.kind === "event" && waitsInMessage(i, mediaAsked.asked))?.id
      : undefined;
  const media = useMemo(() => ({
    hidden: (file: MediaBody, own: boolean) => hidden && !own && !mediaAsked.asked.has(file.source),
    reveal: (file: MediaBody) => mediaAsked.ask(file.source),
    open: setViewing,
  }), [hidden, mediaAsked]);
  // Use only this timeline, including the loaded part above the drawn window.
  // Never ask the server for older history, thumbnails or files to build the list.
  const gallery: GalleryItem[] = [];
  if (viewing) {
    for (const item of visible) {
      if (item.kind !== "event") continue;
      for (const { id, body, label, caption } of filesOf(item)) {
        if (media.hidden(body, item.is_own) || (body.media !== "image" && body.media !== "video")) continue;
        gallery.push({
          id,
          eventId: item.actionable ? item.event_id ?? undefined : undefined,
          body,
          label,
          caption,
          from: { id: item.sender, name: senderShown(item), avatar: item.sender_avatar, timestamp: item.timestamp },
        });
      }
    }
  }
  const goToMessage = useContext(OpenRoomMessage);
  const known = useContext(KnownRooms);
  const knownNow = useRef(known);
  knownNow.current = known;
  const [roomsNow] = useState(() => () => knownNow.current);
  const rowRooms = useSteady(known, (was, now) => roomsKey(was) === roomsKey(now));
  const openThread = useContext(ThreadOpener);
  const threadNow = useRef(openThread);
  threadNow.current = openThread;
  const [threadWay] = useState(() => (eventId: string) => threadNow.current?.(eventId));
  // (What is pinned is asked again at every message; the same answer is no change.)
  const rowPinning = useSteady(
    useContext(Pinning),
    (was, now) =>
      was.may === now.may &&
      was.changing === now.changing &&
      was.reload === now.reload &&
      was.pinned.size === now.pinned.size &&
      [...now.pinned].every((id) => was.pinned.has(id)),
  );
  // The day of what is at the top of the view, over the messages; under the button to what is
  // new where that is there, in its place, as far under it as the button is tall (its words on
  // two lines at a large size of text), and under the word that a message is looked for.
  // (The day's own line among the messages says the same to a screen reader.)
  const wayUp = !seeking && unreadAbove;
  const day = topDay && (
    <div className={["day-chip", seeking ? "below" : "", topDay.shown ? "shown" : ""].join(" ")} aria-hidden="true">
      <span>{dayLabel(topDay.at)}</span>
    </div>
  );
  const ofTwo = useContext(AloneWith) !== undefined;
  return (
    <div
      className={ofTwo ? "messages of-two" : "messages"}
      ref={scroller}
      tabIndex={-1}
      onWheel={(e) => {
        // Upwards: the reader is leaving the end, from this moment, whatever the view
        // has done about it yet.
        if (e.deltaY < 0) {
          movedUp.current = performance.now();
          follow(false);
        }
      }}
      onScroll={(e) => {
        const el = e.currentTarget;
        if (scrolling()) scrolled.current = performance.now();
        const same = el.scrollHeight === lastHeight.current && el.clientHeight === lastRoom.current;
        const wentUp = el.scrollTop < lastTop.current - 1;
        // Up while following the end, as the messages became another height (since the last
        // scroll, or since they were last measured), with nothing done that moves the view
        // itself: the browser moved it, not the reader. It pulls the view up when something
        // below shrinks, keeping it within what there is; and that can have grown again by the
        // time word of the move comes, as a video's row did as it started to play: its still
        // picture gave way to a line "Loading…", and that to the player (since, the picture
        // stays until the player comes). Read then, it looked like the reader going up: the end
        // was let go of, the player stayed cut off below the edge, and nothing that came was
        // followed (3 December 2026).
        const pulled = pinned.current && wentUp && !scrolling() && !(same && el.scrollHeight === height.current);
        // Higher up among the same messages: the reader moved. (With fewer messages than
        // before, the view was only pushed up by there being less below it.)
        // (Nor did the reader move when the view itself became taller, as when the line
        // that says who is typing empties: then it only shows more of what is above.)
        // (Nor by less than the browser moves it by itself, unless the reader is moving it:
        // see `browserMoves`. At a display scale of 125 per cent a message that had just come
        // rose into its place, and the browser kept the view within the conversation as it
        // settled, by steps of 0.8 pixels that the heights in whole pixels did not always
        // show; taken for the reader going up, the end was let go of, and what others sent
        // after it was not followed, 21 December 2026.)
        const up = lastTop.current - el.scrollTop;
        if (!pulled && same && up > (scrolling() ? 0 : browserMoves())) movedUp.current = performance.now();
        lastTop.current = el.scrollTop;
        lastHeight.current = el.scrollHeight;
        lastRoom.current = el.clientHeight;
        const end = el.scrollHeight - el.scrollTop - el.clientHeight;
        if (pinned.current && (pulled ? shortOfEnd(el) : !wentUp && end >= 60)) {
          // The reader was at the end and has not gone up, yet the end is further down
          // than a moment ago: something grew between this scroll and the word of it (a
          // link's card that was at hand when the room was opened, say). Still at the end.
          // (Or the browser took the view up, above.)
          el.scrollTop = el.scrollHeight;
        } else {
          // At the end, and not on the way up from it: a scroll upwards begins near the end
          // too, and must not be taken for staying there.
          const sinceUp = performance.now() - movedUp.current;
          follow(end < 60 && sinceUp > LEAVING_END);
          // Back at the very end within that moment, as a finger that went up a little and
          // straight back down: no scroll comes after it, the view standing at the end, and the
          // end was not followed until the reader moved again, nor offered by the button (from
          // further up only). Once the moment is over the end is followed, where the view still
          // stands there and the reader has not gone up since.
          clearTimeout(backAtEnd.current);
          if (!pinned.current && end < browserMoves()) {
            const went = movedUp.current;
            backAtEnd.current = setTimeout(() => {
              const view = scroller.current;
              if (view && movedUp.current === went && view.scrollHeight - view.scrollTop - view.clientHeight < browserMoves()) follow(true);
            }, LEAVING_END - sinceUp + 1);
          }
        }
        // (Whoever moves while older messages are on their way is kept where they are now.)
        if (anchor.current) anchor.current = placeHeld(el);
        // Near the top of what is drawn: more of what is loaded is drawn (WINDOW), or where all
        // of it is, older messages are loaded.
        if (el.scrollTop < 300 && !drawEarlier()) loadOlder();
        if (el.scrollHeight - el.scrollTop - el.clientHeight < 300) loadNewer();
        lookForNew();
        lookAtDay();
        if (shown && outOfSight(shown)) setShown(undefined);
        if (pinned.current) lastAtEnd.current = lastEvent;
        setAway(el.scrollHeight - el.scrollTop - el.clientHeight > AWAY_FROM_END);
      }}
    >
      {/* Said once a message gone to is marked (there all along: what comes into it is said). */}
      <div className="sr-only" role="status">
        {shown ? t("Linked message") : ""}
      </div>
      {seeking ? (
        // A message that was asked for, from a search say, is looked for: in a long
        // conversation that takes a few seconds, which should not look like nothing
        // happening. At the top, as the button below.
        <div className="looking" role="status">
          <span>
            <span className="spinner" aria-hidden="true" />
            {t("Looking for the message…")}
          </span>
        </div>
      ) : wayUp && (
        // It stays at the top of what is on screen, and takes no room among the messages.
        <div className="jump-unread">
          {/* A tonal pill, with an arrow up drawn before its words (as on Android). */}
          <Button
            kind="tonal"
            icon="upgrade"
            onClick={() => {
              follow(false);
              const line = newLine();
              if (line) line.scrollIntoView({ block: "start" });
              else if (lineAbove) {
                toLine.current = true;
                drawFrom(startAt(lineAt - 3));
              } else if (leftAt) onJumpTo?.(leftAt);
            }}
          >
            {t("Jump to first unread")}
          </Button>
          {day}
        </div>
      )}
      {!wayUp && day}
      {toDates && onJumpTo && <DayMenus client={client} at={dayMenuAt} onClose={() => setDayMenuAt(undefined)} onJumpTo={onJumpTo} />}
      {/* The line about older messages, then the list of them: together at least as tall as
          the view, the messages at its foot. */}
      <div className="timeline">
      <HistoryStatus report={historyStatus} row={historyRow} scroller={scroller}
        visible={!atStart && first === 0 && !seeking} opening={!timeline}
        onRetry={() => {
          againAfter.current = 0;
          clearTimeout(again.current);
          again.current = undefined;
          loadOlder();
        }} />
      <ol
        aria-label={t("Messages")}
        ref={list}
        onFocus={(e) => {
          // Focus that comes into one of the first rows drawn (the keys going up through what
          // can be done with the messages) has more drawn above it (WINDOW).
          if (first === 0 || bringing.current) return;
          const row = e.target.closest<HTMLElement>("li[data-item]");
          const at = row?.parentElement === list.current ? visible.findIndex((i) => i.id === row!.dataset.item) : -1;
          if (at >= 0 && at - first < 3) drawEarlier();
        }}
      >
        {first > 0 && (
          // Above what is drawn of a long conversation (WINDOW), for whoever reads it without
          // scrolling it, as a screen reader does: the way to have more of it drawn, and to
          // the first row that brings, from which to read on. (Scrolling up draws it by itself.)
          <li className="narration earlier">
            <button
              type="button"
              ref={earlierButton}
              onClick={() => {
                const to = startAt(first - WINDOW_STEP);
                bring.current = to ?? visible[0]?.id;
                drawFrom(to, true);
              }}
            >
              {t("Show earlier messages")}
            </button>
          </li>
        )}
        <KnownRooms.Provider value={rowRooms}>
        <RoomsNow.Provider value={roomsNow}>
        <ThreadOpener.Provider value={openThread ? threadWay : undefined}>
        <Pinning.Provider value={rowPinning}>
        <IntoView.Provider value={intoView}>
        <RoomMedia.Provider value={media}>
        {visible.slice(first).map((item, drawnAt) => {
          const index = first + drawnAt;
          switch (item.kind) {
            case "date_divider":
              return (
                <li key={item.id} className="divider" data-at={item.timestamp} data-item={item.id}>
                  {toDates && onJumpTo ? (
                    <button
                      type="button"
                      className="day-line"
                      aria-haspopup="menu"
                      title={t("Go to a date")}
                      onClick={(e) => {
                        const at = e.currentTarget.getBoundingClientRect();
                        setDayMenuAt({ x: at.left, y: at.bottom, keys: e.detail === 0 });
                      }}
                    >
                      {dayLabel(item.timestamp)}
                    </button>
                  ) : (
                    <span>{dayLabel(item.timestamp)}</span>
                  )}
                </li>
              );
            case "read_marker":
              return index < visible.length - 1 ? (
                <li key={item.id} className="divider unread" data-item={item.id}>
                  <span>{t("New")}</span>
                </li>
              ) : null;
            case "timeline_start":
              return (
                <li key={item.id} className="narration" data-item={item.id}>
                  {t("This is the beginning of the conversation.")}
                </li>
              );
            case "room_changes":
              return (
                <li key={item.id} className="narration changes" data-at={item.changes[0]!.timestamp} data-item={item.id}>
                  <button type="button" aria-expanded={item.expanded} onClick={(e) => toggle(item, e.currentTarget)}>
                    <Icon name={item.expanded ? "down" : "onward"} />
                    {t("{count} room changes", { count: item.changes.length })}
                  </button>
                </li>
              );
            case "event": {
              const before = visible[index - 1];
              const offer = item.id === offerBy && (
                <li key={`${item.id}-offer`} className="media-offer-row">
                  <MediaOffer client={client} focusAfter={() => list.current?.querySelector<HTMLElement>(`:scope > [data-item="${CSS.escape(item.id)}"]`)} />
                </li>
              );
              return (
                <Fragment key={item.id}>
                  <EventRow
                    client={client}
                    timeline={timeline}
                    item={item}
                    previous={before?.kind === "room_changes" ? undefined : before}
                    latest={item.id === latestWithServer}
                    found={item.event_id !== null && item.event_id === shown}
                    onReply={rowWays.reply}
                    onEdit={rowWays.edit}
                    onPerson={rowWays.person}
                  />
                  {offer}
                </Fragment>
              );
            }
          }
        })}
        </RoomMedia.Provider>
        </IntoView.Provider>
        </Pinning.Provider>
        </ThreadOpener.Provider>
        </RoomsNow.Provider>
        </KnownRooms.Provider>
      </ol>
      </div>
      {viewing && (
        <Gallery
          client={client}
          roomId={roomId}
          onMessage={(eventId, forward) => (forward ? onForward(forward) : goToMessage(eventId))}
          items={gallery}
          current={viewing}
          onChange={setViewing}
          backTo={known.find((room) => room.id === roomId)?.name || t("Unnamed room")}
        />
      )}
      {((away && !around) || downInstead) && (
        // It stays in the corner of what is on screen, and takes no room among the messages.
        <div className="jump-latest">
          <button
            type="button"
            className="icon-button"
            // (The count stands in its name as a word of its own, not in brackets: a name is
            // to hold what the button shows, and a checker does not find "1" in "(1".)
            aria-label={newBelow > 0 ? `${t("Jump to the latest message")}, ${t("{unread} unread", { unread: newBelow })}` : t("Jump to the latest message")}
            title={t("Jump to the latest message")}
            onClick={toLatest}
          >
            <Icon name="down" />
            {/* How many have come from others since the reader left the end. */}
            {newBelow > 0 && (
              <span className="badge" aria-hidden="true">
                {newBelow > 99 ? "99+" : newBelow}
              </span>
            )}
          </button>
        </div>
      )}
    </div>
  );
}

/**
 * Where a forwarded message was first written, over what it says (MSC2723): from whom and
 * when, as the forwarder's app says; the message stays the forwarder's. Where the reader is
 * in that room, a click leads to the original as a link to a message does (Chat.tsx); else
 * it only says so. As on Android and iOS. The writer's Matrix ID shows where the pointer
 * rests on it, as on a name over a message.
 */
function Forwarded({ from }: { from: ForwardedFrom }) {
  const follow = useContext(MatrixLinks);
  const name = from.sender_name ?? from.sender;
  const when = dayAndTime(from.timestamp);
  const said = t("Forwarded from {name}, {date}", { name, date: when });
  const shown = (
    <>
      <Icon name="forward" />
      <span className="forwarded-words" aria-hidden="true">
        {tx("Forwarded from {name}", { name: <strong>{name}</strong> })}
        <span className="forwarded-when">{when}</span>
      </span>
    </>
  );
  const link = from.link;
  return link && follow ? (
    <button type="button" className="forwarded" aria-label={said} title={from.sender} onClick={() => follow(link)}>
      {shown}
    </button>
  ) : (
    <span className="forwarded" title={from.sender}>
      <span className="sr-only">{said}</span>
      {shown}
    </span>
  );
}

// (Drawn again only when what it is given changes: an item that did not change is the very
// object it was, Client.openTimeline.)
const EventRow = memo(function EventRow({
  client,
  timeline,
  item,
  previous,
  latest,
  found,
  onReply,
  onEdit,
  onPerson,
}: {
  client: Client;
  timeline?: Timeline;
  item: EventItem;
  previous?: TimelineItem;
  /** Whether this is the latest message that the server has. */
  latest: boolean;
  /** Whether this is the message a search just led to. */
  found: boolean;
  onReply: (item: EventItem) => void;
  onEdit: (item: EventItem) => void;
  /** Called with the Matrix ID of someone whose name in a message was clicked. */
  onPerson: (userId: string) => void;
}) {
  const mayDeleteOthers = useContext(Moderating);
  const goToMessage = useContext(OpenRoomMessage);
  const quote = item.reply_to;
  const openThread = useContext(ThreadOpener);
  const pinning = useContext(Pinning);
  // Messages being chosen to be forwarded together: whether this one is among them.
  const choosing = useContext(Choosing);
  const forwardTo = useContext(ForwardTo);
  const isChoosing = choosing.chosen !== undefined;
  const isChosen = choosing.chosen?.has(item.id) ?? false;
  const [asking, setAsking] = useState<"reaction" | "delete" | "forward" | "report" | "shield" | "shared" | "versions" | "details" | "source">();
  // Suspended: what others would see (an answer, a reaction, an edit, a pin, a forward) is
  // not offered; the rest is (account.tsx).
  const suspended = useSuspended();
  // Where only some members write or react, by the room's power levels: answering and
  // correcting go with writing, and reacting is offered only where the user may.
  const adding = useContext(MayAdd);
  const answers = !suspended && adding.may_post;
  const reacts = !suspended && adding.may_react;
  const editsPolls = useContext(PollEditing);
  const alone = useContext(AloneWith);
  const editLabel = !answers || !item.editable ? undefined
    : item.body.type !== "poll" ? t("Edit")
    : editsPolls && editablePoll(item, client) ? t("Edit poll") : undefined;
  // The server takes a report only of a message it has, from someone in the room.
  const reports = useContext(JoinedRoom) && !!timeline && !!item.event_id && !item.is_own;
  // What was done with it ("Link copied."), said for a moment at the foot of the conversation.
  const say = useContext(Toasts);
  const roomsNow = useContext(RoomsNow);
  const here = useContext(RoomContext);
  const [pickingAt, setPickingAt] = useState<DOMRect>();
  const reactButton = useRef<HTMLButtonElement | null>(null);
  const [touched, setTouched] = useState(false);
  // Who gave which reaction to this message, listed.
  const [reacted, setReacted] = useState(false);
  // What went wrong with something done to it is said in the conversation's toast, as what
  // was done is, and moves nothing (Q6 of the design's step 7).
  const setProblem = (problem?: string) => {
    if (problem) say(problem);
  };
  const act = (action: Promise<void>) => {
    setAsking(undefined);
    setProblem(undefined);
    action.catch((e) => setProblem(e instanceof Error ? e.message : String(e)));
  };
  // Done with the open timeline: at once where it is there, else as soon as it is.
  const whenOpen = useContext(Opening);
  const inOpen = (action: (open: Timeline) => Promise<void>) => act(timeline ? action(timeline) : whenOpen().then(action));
  // The menu a right click on the message brings up, or "More" beside it: where, and on what
  // in it (a link), which the menu then has something to offer for. `unsent`: asked for while
  // the message was still on its way, or could not be sent; the menu then stays as it opened,
  // so that nothing moves under the pointer when the message arrives.
  const [menu, setMenu] = useState<{ at: MenuPoint; link?: string; unsent?: boolean }>();
  // The menu of who wrote it, which a right click on their name or picture brings up
  // instead (PersonMenu.tsx): where.
  const [personAt, setPersonAt] = useState<MenuPoint>();
  const copyLink = () => {
    setAsking(undefined);
    setProblem(undefined);
    const link = timeline?.permalink(item.id);
    // (Handed to the clipboard while the click is still being answered, for Safari.)
    if (link) {
      copyWhenReady(link).then(
        () => say(t("Link copied.")),
        (e) => setProblem(e instanceof Error ? e.message : t("The link could not be copied.")),
      );
    }
  };
  // A reaction that comes while the message is shown grows into place (motion.ts); those it
  // had when it was first shown are simply there. One whose count changes stays as it is.
  const chips = useRef<HTMLSpanElement>(null);
  const chipsShown = useRef<Set<string>>(undefined);
  useLayoutEffect(() => {
    const keys = item.reactions.map((r) => r.key);
    const before = chipsShown.current;
    chipsShown.current = new Set(keys);
    if (!before) return;
    chips.current?.querySelectorAll(":scope > .reaction").forEach((chip, at) => {
      if (keys[at] !== undefined && !before.has(keys[at])) grow(chip);
    });
  }, [item.reactions]);
  // The parts its writer hid that the reader has opened (MessageText.tsx).
  const [opened, setOpened] = useState<Opened>({ of: null, parts: [] });
  // (Not drawn again for the many messages that hide nothing.)
  const [keepOpened] = useState(() => (now: Opened) => setOpened((was) => (was.parts.length === 0 && now.parts.length === 0 ? was : now)));
  const sender = senderShown(item);
  const line = narration(item.body, sender, item.is_own);
  if (line !== undefined) {
    // Whom the line is about: who joined or left, which need not be who did it.
    const about = item.body.type === "membership" || item.body.type === "profile_change" ? item.body.user_id : item.sender;
    // The word of a call has its time, and what can be done about it, where the page is not in
    // it already.
    return (
      <li className={found ? "narration found" : "narration"} data-at={item.timestamp} data-event-id={item.event_id ?? undefined} data-item={item.id}>
        <button type="button" title={t("About this person")} onClick={() => onPerson(about)}>
          <Avatar client={client} id={item.sender} url={item.sender_avatar} name={sender} tiny />
          {line}
        </button>
        {item.body.type === "call" && (
          <>
            <time className="stamp" dateTime={machineTime(item.timestamp)} title={fullTime(item.timestamp)}>
              {clockTime(item.timestamp)}
            </time>
            <TimelineCall standing={item.body.standing.kind} />
          </>
        )}
      </li>
    );
  }

  const continues =
    previous?.kind === "event" &&
    previous.sender === item.sender &&
    narration(previous.body, "") === undefined &&
    item.timestamp - previous.timestamp < 5 * 60 * 1000;
  const { text, quiet } = messageText(item.body);
  // What can be copied: the words, not what stands in for a message that is not there
  // (deleted, not decrypted, unknown), and each web address in them, as on Android. What they
  // hide (`links` is there then) with the marks that say so, not in the clear or not at all.
  const copyable = quiet ? "" : ((item.links && item.typed) ?? text);
  // Of what its writer hid, only what the reader has opened (`linksInSight`).
  const formatting = "html" in item.body ? item.body.html : null;
  const inSight = linksInSight(item.links, opened, formatting);
  const links = inSight?.slice(0, LINKS_OFFERED) ?? linksIn(copyable);
  const copyAddress = (link: string) => {
    setAsking(undefined);
    setProblem(undefined);
    navigator.clipboard.writeText(link).then(
      () => say(t("Link copied.")),
      () => setProblem(t("The link could not be copied.")),
    );
  };
  // The block of code in it, where it holds exactly one, to be copied by itself as its own
  // button in the block does (MessageText.tsx); of several, each has only its button. Looked
  // for when the menu opens, not for every message drawn.
  const onlyCode = () => {
    const blocks = copyable && "html" in item.body ? codeBlocksIn(item.body.html) : [];
    return blocks.length === 1 ? blocks[0] : undefined;
  };
  const copyCode = (code: string) => {
    setAsking(undefined);
    setProblem(undefined);
    navigator.clipboard.writeText(code).then(
      () => say(t("Code copied.")),
      () => setProblem(t("The text could not be copied.")),
    );
  };
  // Forwarded only where there is somewhere else to forward to.
  const elsewhere = destinations(roomsNow(), here);
  const failed = item.send_state?.state === "failed";
  const sending = item.send_state?.state === "sending";
  const ownPicture = item.is_own && item.body.type === "media" && item.body.media === "image";
  // The user's own messages stand on the right, without their picture and name; everyone
  // else's on the left, with the picture and name over the first of a run, as in Element X. In a
  // conversation of two the other one's stand without them too, where only a screen reader needs
  // to be told; not what somebody else wrote there, who has left since.
  const byThird = alone !== undefined && !item.is_own && item.sender !== alone;
  const introduced = !continues && !item.is_own && (alone === undefined || byThird);
  // A message that ends in words has its time beside their last line, where there is room.
  const wordsEnd = Boolean(text) && !failed && !(openThread && item.thread);
  const words = text ? (
    <MessageText
      text={text}
      html={"html" in item.body ? item.body.html : undefined}
      lead={item.body.type === "emote" ? sender : undefined}
      large={item.emoji_only}
      namesRoom={item.names_room}
      onPerson={onPerson}
      onOpened={keepOpened}
    />
  ) : null;
  const isPinned = item.event_id !== null && item.body.type !== "redacted" && pinning.pinned.has(item.event_id);
  // Its time in the ground's bottom right corner, as in Element X: beside the last line
  // where there is room for it, else under it. The day and the second show while the
  // pointer rests on it.
  const tail = (
    <span className="tail">
      {/* Separate the words and the time in textContent. Firefox selects a bare
          space here on triple click even though the time is unselectable. */}
      <span hidden>{" "}</span>
      {/* A warning about who sent it, as Element X has it beside the time: what it is
          shows under the pointer, and in full at a touch. */}
      {item.shield && (
        <button
          type="button"
          className={`shield-mark ${item.shield === "not_proven" ? "doubt" : "warn"}`}
          aria-label={shieldText(item.shield)}
          title={shieldText(item.shield)}
          onClick={() => setAsking("shield")}
        >
          <Icon name="unverified" />
        </button>
      )}
      {/* Read because whoever invited the user handed them its key, as they were not in the
          room yet when it was sent (MSC4268): marked beside the time, as Element X has it,
          with by whom under the pointer and in full at a touch. */}
      {item.shared_by && (
        <button type="button" className="shared-mark" aria-label={sharedText(item.shared_by)} title={sharedText(item.shared_by)} onClick={() => setAsking("shared")}>
          <Icon name="history" />
        </button>
      )}
      {/* What the room keeps pinned says so, here as on the bar over the conversation. */}
      {isPinned && (
        <span className="pin-mark" role="img" aria-label={t("Pinned")} title={t("Pinned")}>
          <Icon name="pin" />
        </span>
      )}
      {item.edited && <span className="edited">{t("(edited)")}</span>}
      <time className="stamp" dateTime={machineTime(item.timestamp)} title={fullTime(item.timestamp)}>
        {clockTime(item.timestamp)}
      </time>
    </span>
  );
  // (A mark takes the room of three characters.)
  const tailText = `${item.shield ? "   " : ""}${item.shared_by ? "   " : ""}${isPinned ? "   " : ""}${item.edited ? `${t("(edited)")} ` : ""}${clockTime(item.timestamp)}`;
  // A picture or a video by itself stands without a ground, as wide as a ground may be and
  // where one would be. A panorama's time sits below it so the short image is fully visible.
  // With words, as an answer or a forward, or marked, it is on the ground. One
  // whose sender did not say how large it is stands without one too, as on Android and iOS
  // (.picture.unsized): until 2026-12-01 it stood on a ground, which showed through its
  // clear parts.
  const bare =
    item.body.type === "media" &&
    (item.body.media === "image" || item.body.media === "video") &&
    !text &&
    !item.reply_to &&
    !item.forwarded_from &&
    !failed &&
    !(openThread && item.thread) &&
    !item.highlighted &&
    !found;
  /**
   * What the menu offers: all that the buttons beside the message do, and the rest; the same
   * whether it is asked for with a right click (a long press) or by "More", as Android's one
   * sheet of it.
   */
  const menuItems = (): MenuItem[] => {
    if (!menu) return [];
    const items: MenuItem[] = [];
    const link = menu.link;
    if (link) {
      items.push({ label: t("Open link in a new tab"), icon: "open", onSelect: () => void window.open(link, "_blank", "noopener,noreferrer") });
      items.push({
        label: t("Copy link address"),
        icon: "copy",
        onSelect: () => void navigator.clipboard.writeText(link).catch(() => setProblem(t("The link could not be copied."))),
      });
    }
    // (Of one that is not on the server yet, what is in it can be copied, as on Android and iOS.)
    const there = !menu.unsent;
    if (there && answers) items.push({ label: t("Reply"), icon: "reply", apart: items.length > 0, onSelect: () => onReply(item) });
    if (there && reacts) items.push({ label: t("React"), icon: "react", apart: !answers && items.length > 0, onSelect: () => setAsking("reaction") });
    if (there && editLabel) items.push({ label: editLabel, icon: "edit", onSelect: () => onEdit(item) });
    if (copyable) {
      items.push({
        label: t("Copy text"),
        icon: "copy",
        onSelect: () => void navigator.clipboard.writeText(copyable).catch(() => setProblem(t("The text could not be copied."))),
      });
    }
    const code = onlyCode();
    if (code !== undefined) items.push({ label: t("Copy code"), icon: "code", onSelect: () => copyCode(code) });
    for (const link of links) items.push({ label: linkLabel(link, links.length), icon: "link", onSelect: () => copyAddress(link) });
    if (!there) return items;
    items.push({ label: t("Copy link to message"), icon: "link", onSelect: copyLink });
    // What it said before it was corrected, as Element has it.
    if (item.edited) items.push({ label: t("Earlier versions"), icon: "edit", onSelect: () => setAsking("versions") });
    const eventId = item.event_id;
    if (openThread && eventId) items.push({ label: t("Reply in thread"), icon: "thread", onSelect: () => openThread(eventId) });
    if (pinning.may && !suspended && eventId && item.body.type !== "redacted") {
      const pinned = pinning.pinned.has(eventId);
      // (One change at a time: offered again once the one on its way is done.)
      items.push({ label: pinned ? t("Unpin") : t("Pin"), icon: "pin", disabled: pinning.changing, onSelect: () => act(pinning.set(eventId, !pinned)) });
    }
    if (!suspended && item.body.type !== "redacted" && elsewhere.length > 0) items.push({ label: t("Forward"), icon: "forward", onSelect: () => setAsking("forward") });
    // Several to forward together: this one first.
    if (!suspended && forwardable(item) && elsewhere.length > 0) items.push({ label: t("Select"), icon: "save", onSelect: () => choosing.begin(item.id) });
    // A picture's or a video's details: who sent it and when, its name, kind, size, width and
    // height, a video's length and how it is coded (MediaDetails.tsx); last of what leaves it
    // as it is, as on iOS. Both offer these details on the viewer’s bar as well.
    if (item.body.type === "media" && (item.body.media === "image" || item.body.media === "video")) {
      items.push({ label: t("Details"), icon: "info", onSelect: () => setAsking("details") });
    }
    // With developer mode on: the event as the server sent it, and decrypted (Sources.tsx). Once
    // it has reached the server, which is where its source comes from.
    if (developerMode() && item.event_id) items.push({ label: t("View source"), icon: "code", onSelect: () => setAsking("source") });
    if (reports) items.push({ label: t("Report"), icon: "report", danger: true, apart: true, onSelect: () => setAsking("report") });
    // One's own, and anyone's for those who keep order in the room.
    if (item.is_own || mayDeleteOthers) items.push({ label: t("Delete"), icon: "delete", danger: true, apart: item.is_own, onSelect: () => setAsking("delete") });
    return items;
  };
  return (
    <li
      className={[
        "message",
        item.is_own ? "own" : "",
        continues ? "continues" : "",
        introduced ? "introduced" : "",
        byThird ? "third" : "",
        item.highlighted ? "highlighted" : "",
        found ? "found" : "",
        isChoosing ? "choosing" : "",
        isChosen ? "chosen" : "",
      ].join(" ")}
      // While messages are being chosen, a click anywhere on one chooses it or lets it go,
      // and does nothing else.
      onClickCapture={(e) => {
        if (!isChoosing) return;
        e.preventDefault();
        e.stopPropagation();
        if (forwardable(item)) choosing.toggle(item.id);
      }}
      data-event-id={item.event_id ?? undefined}
      data-at={item.timestamp}
      data-item={item.id}
      data-send-state={item.send_state?.state}
      data-touched={touched || asking || menu ? "" : undefined}
      // A right click brings up what can be done with the message, where the pointer is;
      // on who wrote it, what can be done about them. (Where nothing can be done with the
      // message, the browser's own menu.)
      onContextMenu={(e) => {
        if (isChoosing) return;
        const on = e.target as HTMLElement;
        if (on.closest(".sender")) {
          const at = menuPoint(e);
          if (at) setPersonAt(at);
          return;
        }
        if (item.actionable ? !timeline : !copyable) return;
        const at = menuPoint(e);
        if (at) setMenu({ at, link: on.closest<HTMLAnchorElement>("a[href]")?.href, unsent: !item.actionable });
      }}
    >
      {/* The message a link, a search or what is pinned led to says so first. */}
      {found && <span className="sr-only">{t("Linked message")}</span>}
      {menu && <ContextMenu at={menu.at} label={t("Message actions")} items={menuItems()} onClose={() => setMenu(undefined)} />}
      {personAt && (
        <PersonMenu client={client} roomId={here} userId={item.sender} name={sender} at={personAt} onClose={() => setPersonAt(undefined)} onProblem={setProblem} />
      )}
      {isChoosing && forwardable(item) && (
        <button type="button" role="checkbox" aria-checked={isChosen} className="choose-mark" aria-label={t("Choose this message")}>
          {isChosen && <Icon name="save" />}
        </button>
      )}
      {alone !== undefined && !continues && !item.is_own && !byThird && <span className="sr-only">{sender}</span>}
      {/* The picture beside the first of a run of someone else's messages, over the corner
          of its ground, and the name over that ground, off it. */}
      {introduced && (
        // The picture and the name do the same: both show who this is, and a right click
        // on them (a long press) brings up what can be done about them (PersonMenu.tsx).
        // Their Matrix ID shows while the pointer rests on them, as the name alone may not
        // tell one person from another.
        <button
          type="button"
          className="sender"
          aria-label={t("About {sender}", { sender })}
          title={item.sender}
          onClick={() => onPerson(item.sender)}
        >
          <Avatar client={client} id={item.sender} url={item.sender_avatar} name={sender} small />
          <span className={`sender-name ${hueOf(item.sender)}`}>{sender}</span>
        </button>
      )}
      {/* The message on a ground of its own, as wide as what it says, up to most of the
          conversation's width, with its reactions under it, from where it starts. */}
      <div className="speech">
      {/* On a touch screen there is no hovering: a tap on the message brings up its
          actions. A tap on something in it that does its own thing does not. */}
      <div
        className={["line bubble", quiet ? "quiet" : "", bare ? "bare" : "", wordsEnd ? "words-end" : ""].join(" ")}
        // (How long its time is, for the room kept for it after the last line: see .tail.)
        style={{ "--tail": tailText.length } as CSSProperties}
        onClick={(e) => {
          // A tap shows what can be done with a message where there is no pointer to
          // hover with. With a mouse, hovering does that, and a click marks nothing.
          if (window.matchMedia("(hover: hover)").matches) return;
          // (Code among words copies itself: MessageText.tsx.)
          if (!(e.target as HTMLElement).closest("button, a, audio, video, input, [role=button]")) setTouched((was) => !was);
        }}
      >
        {item.forwarded_from && <Forwarded from={item.forwarded_from} />}
        {quote && (
          <button type="button" className="quote" title={t("Go to the original message")} onClick={() => goToMessage(quote.event_id)}>
            {quote.picture && <SmallPicture client={client} roomId={here} picture={quote.picture} />}
            <span className="quote-words">
              {quote.sender && <strong>{quote.sender}</strong>}
              <span className="quote-text">{quote.text === null ? t("An earlier message") : oneLine(quote.text)}</span>
            </span>
          </button>
        )}
        {filesOf(item).map(({ id, body, label }) => (
          <MessageFile key={id} id={id} client={client} body={body} label={label} own={item.is_own} choosing={isChoosing} />
        ))}
        {item.body.type === "location" && <PlaceCard body={item.body} />}
        {item.body.type === "live_location" && <LiveLocationCard body={item.body} client={client} own={item.is_own} />}
        {item.body.type === "poll" && (
          <Poll
            body={item.body}
            me={client.userId}
            mayVote={Boolean(timeline) && item.actionable}
            onVote={(answers) => inOpen((open) => open.vote(item.id, answers))}
            onEnd={item.is_own ? () => inOpen((open) => open.endPoll(item.id)) : undefined}
          />
        )}
        {text &&
          (wordsEnd ? (
            // The time beside the last line of the words, and there it stays: a link's
            // preview that comes later goes under both, and moves neither.
            <div className="worded">
              {words}
              {tail}
            </div>
          ) : (
            words
          ))}
        {text && item.body.type !== "media" && item.body.type !== "gallery" && (
          <LinkCard
            client={client}
            text={text}
            html={formatting}
            inSight={inSight}
            bundled={item.link_preview}
            own={item.is_own}
          />
        )}
        {failed && (
          // It is tried again by itself, after a while; the user need not wait for that,
          // and need not keep what they no longer want sent.
          <span className="state failed" role="group" aria-label={t("This message was not sent")}>
            {t("Not sent")}
            <button className="link" onClick={() => inOpen((open) => open.retry(item.id))}>
              {t("Try again")}
            </button>
            <Button kind="text" danger onClick={() => inOpen((open) => open.deleteMessage(item.id))}>
              {t("Delete")}
            </Button>
          </span>
        )}
        {/* The thread under it: how many answers, and the latest; a click opens it. */}
        {openThread && item.thread && item.event_id && (
          <button type="button" className="thread-under" onClick={() => openThread(item.event_id!)}>
            <strong>{item.thread.replies === 1 ? t("1 reply") : t("{n} replies", { n: item.thread.replies })}</strong>
            {item.thread.latest_text !== null && (
              <span className="muted">
                {item.thread.latest_sender}: {oneLine(item.thread.latest_text)}
              </span>
            )}
          </button>
        )}
        {!wordsEnd && tail}
      </div>
      {/* What can be done with it, under the pointer: beside its ground, at the top, on the
          side away from the edge it stands at, where it covers no other message. */}
        {item.actionable && timeline && !isChoosing && (
        <span className="message-actions" role="group" aria-label={t("Message actions")}>
          {answers && <IconButton icon="reply" label={t("Reply")} onClick={() => onReply(item)} />}
          {reacts && (
            <IconButton
              icon="react"
              ref={reactButton}
              label={t("React")}
              aria-expanded={asking === "reaction"}
              onClick={() => setAsking(asking === "reaction" ? undefined : "reaction")}
            />
          )}
          {editLabel && <IconButton icon="edit" label={editLabel} onClick={() => onEdit(item)} />}
          {copyable && (
            <IconButton
              icon="copy"
              label={t("Copy text")}
              onClick={() => void navigator.clipboard.writeText(copyable).catch(() => setProblem(t("The text could not be copied.")))}
            />
          )}
          {/* The message's menu, under it at its right; from the keyboard with its first entry marked. */}
          <IconButton
            icon="more"
            label={t("More")}
            aria-haspopup="menu"
            aria-expanded={menu !== undefined}
            onClick={(e) => {
              const box = e.currentTarget.getBoundingClientRect();
              setMenu({ at: { x: box.right, y: box.bottom + 4, end: true, keys: e.detail === 0, from: e.currentTarget } });
            }}
          />
          {/* One's own, and anyone's for those who keep order in the room: last, as on Android. */}
          {(item.is_own || mayDeleteOthers) && <IconButton icon="delete" label={t("Delete")} onClick={() => setAsking("delete")} />}
        </span>
      )}
      {/* The reactions under the message, lying a little over the bottom of its ground, as
          in WhatsApp. */}
      {item.reactions.length > 0 && (
        <span className="reactions given" ref={chips}>
          {item.reactions.map((r) => (
            <button
              key={r.key}
              className={r.own ? "reaction own" : "reaction"}
              aria-pressed={r.own}
              aria-label={`${reactionName(r.key)}, ${r.count}`}
              // Who gave it, at a glance; all of them by name with a right click (a long
              // press, where there is no mouse).
              title={r.by.map((p) => p.display_name ?? localpart(p.user_id)).join(", ")}
              // (Suspended, or where only some members react: who gave it can still be
              // looked at; giving is said not to work. One's own is taken back also where
              // somebody's changed identity holds back what is sent: that is a deletion.)
              onClick={() =>
                suspended
                  ? say(suspendedWords())
                  : adding.held_back && !r.own
                    ? say(t("Until you verify them again or withdraw the verification, nothing is sent here."))
                    : !adding.may_react && !adding.held_back
                      ? say(t("Only some members can react in this conversation."))
                      : inOpen((open) => open.toggleReaction(item.id, r.key))
              }
              onContextMenu={(e) => {
                e.preventDefault();
                setReacted(true);
              }}
            >
              <ReactionKey client={client} reactionKey={r.key} /> {r.count}
            </button>
          ))}
        </span>
      )}
      </div>
      {/* Where the message stands, under it on the right, off its ground, as in Element X
: who has read up to it, else whether one's own is on its way
          or with the server. */}
      {/* (In a place that opens and closes at the motion token "medium", rather than at
          once: as people read on, the row goes from one message to a later one, and the
          messages between slide rather than jump.) */}
      <div className={item.read_by.length > 0 || sending || (item.is_own && latest) ? "standing-place open" : "standing-place"}>
        <div className="standing">
          {item.read_by.length > 0 ? (
            <Readers client={client} readers={item.read_by} onPerson={onPerson} />
          ) : sending && ownPicture ? (
            <PendingPicture onStop={timeline ? () => timeline.deleteMessage(item.id) : undefined} />
          ) : sending ? (
            <Receipt sent={false} />
          ) : (
            item.is_own && latest && <Receipt sent words={ownPicture ? t("Sent") : undefined} />
          )}
        </div>
      </div>
      {asking === "reaction" && reacts && (
        <QuickReactions
          client={client}
          opener={reactButton}
          onClose={() => setAsking(undefined)}
          onReact={(key) => {
            // Picked, as one from all of them is: counted once more.
            picked(client, key);
            inOpen((open) => open.toggleReaction(item.id, key));
          }}
          onMore={setPickingAt}
        />
      )}
      {pickingAt && (
        <EmojiPicker
          anchor={pickingAt}
          userId={client.userId}
          onPick={(key) => {
            setPickingAt(undefined);
            inOpen((open) => open.toggleReaction(item.id, key));
          }}
          custom={
            here
              ? {
                  client,
                  roomId: here,
                  onPick: (image) => {
                    setPickingAt(undefined);
                    inOpen((open) => open.toggleCustomReaction(item.id, image.url, image.name));
                  },
                }
              : undefined
          }
          onClose={() => setPickingAt(undefined)}
        />
      )}
      {/* (Not in this row, as its menu is not. After a dialog in the row was left, Chromium
          often took the words in it for pointed at and the row itself not: none of its buttons
          came until the pointer had left it. 35 times of 40 after More, Report, Escape.) */}
      {asking && asking !== "reaction" && createPortal(
        <>
          {asking === "forward" && (
            <ChooseRooms
              client={client}
              rooms={elsewhere}
              onChosen={(to, words) => {
                setAsking(undefined);
                setProblem(undefined);
                forwardTo([item.id], to, words);
              }}
              onClose={() => setAsking(undefined)}
            />
          )}
          {asking === "versions" && timeline && <EditHistory timeline={timeline} id={item.id} onClose={() => setAsking(undefined)} />}
          {asking === "source" && timeline && <EventSourceDialog timeline={timeline} id={item.id} onClose={() => setAsking(undefined)} />}
          {asking === "details" && item.body.type === "media" && (
            <MediaDetailsDialog
              client={client}
              media={detailedOf(item.body)}
              from={{ id: item.sender, name: sender, avatar: item.sender_avatar, timestamp: item.timestamp }}
              onClose={() => setAsking(undefined)}
            />
          )}
          {asking === "shared" && item.shared_by && (
            <Dialog title={t("Shared history")} onClose={() => setAsking(undefined)}>
              <p>{sharedText(item.shared_by)}</p>
              <span className="dialog-actions">
                <Button kind="text" onClick={() => setAsking(undefined)}>
                  {t("OK")}
                </Button>
              </span>
            </Dialog>
          )}
          {asking === "shield" && item.shield && (
            <Dialog title={t("Who sent this")} onClose={() => setAsking(undefined)}>
              <p>{shieldText(item.shield)}</p>
              <p className="muted">{shieldMeaning(item.shield)}</p>
              <span className="dialog-actions">
                <Button kind="text" onClick={() => setAsking(undefined)}>
                  {t("OK")}
                </Button>
              </span>
            </Dialog>
          )}
          {asking === "report" && reports && timeline && (
            <ReportMessageDialog client={client} timeline={timeline} item={item} onClose={() => setAsking(undefined)} />
          )}
          {asking === "delete" && timeline && item.actionable && (item.is_own || mayDeleteOthers) && (
            <DeleteMessageDialog timeline={timeline} id={item.id} onClose={() => setAsking(undefined)} />
          )}
        </>,
        overPage(),
      )}
      {reacted && (
        <WhoReacted
          client={client}
          reactions={item.reactions}
          onClose={() => setReacted(false)}
          onPerson={(userId) => {
            setReacted(false);
            onPerson(userId);
          }}
        />
      )}
      {/* Why it was not sent, in place under it, in the error role. */}
      {failed && item.send_state?.state === "failed" && <NotSentWhy state={item.send_state} />}
    </li>
  );
});

/**
 * Reports a message to those who run the server, and, only where that is ticked, ignores who
 * wrote it, in every room. Two requests: the second only once the server took the first, and a
 * refusal of the second never offers the first again. It begins with no reason and unticked
 * each time. The message corrected or deleted meanwhile leaves the question standing: it is
 * the event that is reported, and its writer must not be able to take the question away.
 */
function ReportMessageDialog({ client, timeline, item, onClose }: {
  client: Client;
  timeline: Timeline;
  item: EventItem;
  onClose: () => void;
}) {
  const say = useContext(Toasts);
  const [reason, setReason] = useState("");
  const [ignore, setIgnore] = useState(false);
  const [busy, setBusy] = useState(false);
  const label = t("Also ignore this person");
  return (
    <ConfirmDialog
      title={t("Report this message?")}
      text={t("It is reported to those who run your server. Nobody in the conversation is told.")}
      action={t("Report")}
      lockWhileBusy
      onConfirm={async () => {
        setBusy(true);
        try {
          await timeline.report(item.id, reason.trim() || undefined);
        } catch (error) {
          setBusy(false);
          throw error;
        }
        // (Ignoring takes this row out of the conversation, maybe before the answer is here:
        // the toast is the conversation's, and goes on.)
        const ignored = !ignore || (await client.setIgnored(item.sender, true).then(() => true, () => false));
        onClose();
        say(ignored ? t("Reported.") : t("Reported, but this person could not be ignored."));
      }}
      onCancel={onClose}
    >
      <TextInput label={t("Reason (optional)")} value={reason} onChange={setReason} limit={300} autoComplete="off" disabled={busy} />
      <ListRow
        className="outset"
        density="compact"
        wrap
        disabled={busy}
        leading={{ check: { checked: ignore, onChange: setIgnore, label } }}
        headline={label}
        supporting={<bdi>{item.sender}</bdi>}
      />
    </ConfirmDialog>
  );
}

/** The question before a message that was sent is deleted, with why if the user says: that is the room's to read. */
function DeleteMessageDialog({ timeline, id, onClose }: { timeline: Timeline; id: string; onClose: () => void }) {
  const [reason, setReason] = useState("");
  return (
    <ConfirmDialog
      title={t("Delete this message?")}
      text={t("It is deleted for everyone in the conversation.")}
      action={t("Delete")}
      lockWhileBusy
      onConfirm={async () => {
        await timeline.deleteMessageWithReason(id, reason.trim());
        onClose();
      }}
      onCancel={onClose}
    >
      <TextInput
        label={t("Reason (optional)")}
        supporting={t("Others in the room can see the reason.")}
        value={reason}
        onChange={setReason}
        limit={300}
        autoComplete="off"
      />
    </ConfirmDialog>
  );
}

/**
 * Why a message was not sent, in the same words on all three apps: the app's own for the
 * kind of failure the core tells apart (`NotSent`, several.rs), then, smaller and quieter,
 * what the server said where it refused it; where it said nothing and the kind has no words
 * of its own, how the core put it. Never the refusal as the core passes it on ("[403 /
 * M_FORBIDDEN] …").
 */
function NotSentWhy({ state }: { state: Extract<SendState, { state: "failed" }> }) {
  const unexplained = state.why === "other" || state.why === "unreadable" || state.why === "not_fetched" || state.why === "too_large_here";
  const detail = state.server_said !== null
    ? t("The server said: {words}", { words: state.server_said })
    : unexplained && state.message.trim() ? state.message : null;
  return (
    <div className="not-sent-why" role="alert">
      <span className="error-text">{unsentWords(state.why)}</span>
      {detail && <span className="not-sent-detail">{detail}</span>}
    </div>
  );
}

/** What a message not sent says of why, by the kind of failure (as on Android and iOS). */
export function unsentWords(why: NotSent): string {
  switch (why) {
    case "not_allowed":
      return t("You may not write in this conversation.");
    case "room_gone":
      return t("This conversation is gone or was replaced.");
    case "too_large":
      return t("It is too large for the server.");
    case "too_many":
      return t("Too many at once. Try again in a moment.");
    case "no_connection":
      return t("No connection to the server.");
    case "suspended":
      return t("Your account is suspended: you can read, but not send.");
    case "identity_changed":
      return t("Someone's identity has changed since you verified them.");
    case "unreadable":
    case "not_fetched":
    case "too_large_here":
    case "other":
      return t("Something went wrong while sending.");
  }
}

/**
 * What a message holds to be looked at, listened to or saved: its one file, or the several that
 * were sent together (a gallery), each with an ID of its own, what it is called, and what was said
 * under it, or else under all of them. (By that ID the core forwards the one file.)
 */
function filesOf({ id, body, words }: EventItem): { id: string; body: MediaBody; label: string; caption?: string }[] {
  if (body.type === "media") {
    const label = fileTitle(body, words);
    return [{ id, body, label, caption: body.text ? label : undefined }];
  }
  if (body.type !== "gallery") return [];
  const together = body.text ? (words === null ? body.text : oneLine(words)) : undefined;
  return body.files.flatMap((file, at) =>
    // (Of a file among others the core gives the plain words already.)
    file.type === "media" ? [{ id: `${id} ${at}`, body: file, label: fileTitle(file, file.text || null), caption: file.text ? oneLine(file.text) : together }] : [],
  );
}

/** One file of a message, as its kind is shown. */
function MessageFile({ client, id, body, label, own, choosing }: { client: Client; id: string; body: MediaBody; label: string; own: boolean; choosing: boolean }) {
  // Others' pictures and videos as the user wants them shown (pictures.ts); one asked for stays shown.
  const media = useContext(RoomMedia);
  if ((body.media === "image" || body.media === "video") && media.hidden(body, own)) {
    return (
      <button type="button" className="media-hidden" onClick={() => media.reveal(body)}>
        <Icon name={body.media === "image" ? "photo" : "play"} />
        <span>{body.media === "image" ? t("Show the picture") : t("Show the video")}</span>
        <span className="muted small">{label}</span>
      </button>
    );
  }
  if (body.media === "image") return <Picture client={client} body={body} label={label} onView={() => media.open(id)} />;
  if (body.media === "file") return <FileChip client={client} body={body} />;
  if (body.voice) return <Voice client={client} body={body} />;
  if (body.media === "audio") return <Sound key={body.source} client={client} body={body} choosing={choosing} />;
  return <Player client={client} body={body} label={label} onView={() => media.open(id)} />;
}

/** A picture this narrow or this low, in pixels, would be covered by the time over its corner. */
const SMALL_PICTURE = { width: 160, height: 80 };

/** A picture in the conversation; a click shows it by itself, as large as the window allows. */
function Picture({ client, body, label, onView }: { client: Client; body: MediaBody; label: string; onView: () => void }) {
  // A picture that may move (a GIF) is shown as itself, so that it does: its small
  // version is a still.
  const moves = body.mime === "image/gif" || body.mime === "image/webp" || body.mime === "image/apng";
  const source = moves ? body.source : (body.thumbnail ?? body.source);
  const { picture, retry } = usePictureMedia(client, source, source === body.source ? body.mime : undefined);
  const waiting = useShownAfter(undefined, picture.state === "loading");
  const focusAfterRetry = useRef(false);
  const pictureButton = useCallback((button: HTMLButtonElement | null) => {
    if (button && focusAfterRetry.current) {
      focusAfterRetry.current = false;
      button.focus({ preventScroll: true });
    }
  }, []);
  const ratio = body.width && body.height ? body.width / body.height : undefined;
  const shape = ratio ?? (picture.state === "ready" ? picture.ratio : undefined);
  // A timestamp over a panorama can hide a line of text across the photo; over a small picture,
  // which is drawn no larger than it is, most of it.
  const small = ratio !== undefined && (body.width! < SMALL_PICTURE.width || body.height! < SMALL_PICTURE.height);
  const timeUnder = small || (shape !== undefined && shape >= 3);
  const className = `picture ${ratio ? "sized" : "unsized"}${timeUnder ? " time-under" : ""}`;
  const style = shape ? ({ "--ratio": shape, "--wide": ratio && `${body.width}px` } as CSSProperties) : undefined;
  return (
    <>
      {picture.state === "slow" || picture.state === "failed" ? (
        <div className={`${className} has-problem`} style={style}>
          <PictureRetry
            slow={picture.state === "slow"}
            onRetry={() => {
              focusAfterRetry.current = true;
              retry();
            }}
            onOpenOriginal={source !== body.source ? onView : undefined}
          />
        </div>
      ) : (
        <button
          type="button"
          ref={pictureButton}
          aria-busy={picture.state === "loading" || undefined}
          className={`${className}${picture.state === "ready" ? " shown" : ""}`}
          style={style}
          onClick={onView}
          aria-label={t("Show picture: {label}", { label })}
        >
          {picture.state === "ready" ? <img src={picture.url} alt={label} /> : waiting && (
            <span className="loading inline" role="status">
              <span className="spinner small" aria-hidden="true" /> {t("Loading picture…")}
            </span>
          )}
        </button>
      )}
    </>
  );
}

const KIND = { image: t("Picture"), video: t("Video"), audio: t("Sound"), file: t("File") };

/**
 * A question with its answers. A click on an answer votes for it, or takes the vote back;
 * where several may be chosen, each click adds or takes one. How many chose what is
 * shown once the poll allows it, as a number and as a bar behind the answer.
 */
function Poll({
  body,
  me,
  mayVote,
  onVote,
  onEnd,
}: {
  body: Extract<EventBody, { type: "poll" }>;
  me: string;
  mayVote: boolean;
  onVote: (answers: string[]) => void;
  /** Ends the poll; absent for those who may not. */
  onEnd?: () => void;
}) {
  const mine = body.answers.filter((a) => a.voters.includes(me)).map((a) => a.id);
  const voters = new Set(body.answers.flatMap((a) => a.voters)).size;
  const choose = (id: string) => {
    if (mine.includes(id)) onVote(mine.filter((m) => m !== id));
    else if (body.max_selections <= 1) onVote([id]);
    else if (mine.length < body.max_selections) onVote([...mine, id]);
  };
  return (
    <div className="poll" role="group" aria-label={t("Poll: {question}", { question: body.question })}>
      <strong>{body.question}</strong>
      {body.answers.map((answer) => {
        const chosen = mine.includes(answer.id);
        const share = body.shows_votes && voters > 0 ? (answer.voters.length / voters) * 100 : 0;
        return (
          <button
            key={answer.id}
            type="button"
            className={chosen ? "poll-answer own" : "poll-answer"}
            aria-pressed={chosen}
            disabled={!mayVote || body.ended}
            onClick={() => choose(answer.id)}
          >
            <span className="poll-bar" style={{ width: `${share}%` }} aria-hidden="true" />
            <span className="poll-text">{answer.text}</span>
            {body.shows_votes && <span className="poll-count">{answer.voters.length}</span>}
          </button>
        );
      })}
      <span className="muted small poll-foot">
        {body.ended
          ? `${t("The poll has ended.")} ${votes(voters)}`
          : body.shows_votes
            ? votes(voters)
            : t("Who chose what is shown when the poll ends.")}
        {!body.ended && body.max_selections > 1 && ` ${t("Choose up to {n}.", { n: body.max_selections })}`}
        {!body.ended && onEnd && (
          <button type="button" className="link" onClick={onEnd}>
            {t("End the poll")}
          </button>
        )}
      </span>
    </div>
  );
}

function votes(n: number): string {
  return n === 0 ? t("No votes yet.") : n === 1 ? t("1 person voted.") : t("{n} people voted.", { n });
}

/** One line that stands for a message where there is no room for all of it. */
function preview({ body, words }: EventItem): string {
  if (body.type === "media") return fileTitle(body, words);
  if (body.type === "gallery" && !body.text) return body.files.map((file) => (file.type === "media" ? file.filename : "")).join(", ");
  if (body.type === "poll") return t("Poll: {question}", { question: body.question });
  if (body.type === "location" && body.place) return `📍 ${placeTitle(body)}`;
  if (body.type === "live_location") return `📍 ${body.description ?? t("Live location")}`;
  return words === null ? messageText(body).text : oneLine(words);
}

/** How many readers of a message are shown by their picture; the rest are counted. */
const READERS_SHOWN = 3;

/** The send queue owns the upload. A pending picture can be taken out by its original item ID. */
function PendingPicture({ onStop }: { onStop?: () => Promise<void> }) {
  const slow = useShownAfter(10_000);
  const [confirm, setConfirm] = useState(false);
  return (
    <div className="pending-picture">
      <span role="status">
        <Receipt sent={false} words={slow ? t("Still sending. Check your connection.") : t("Sending…")} />
      </span>
      {onStop && (
        <Button kind="text" onClick={() => setConfirm(true)}>{t("Stop sending")}</Button>
      )}
      {confirm && onStop && (
        <ConfirmDialog
          title={t("Stop sending this attachment?")}
          text={t("If it was already sent, Smaltino will ask the server to remove it from the conversation.")}
          action={t("Stop sending")}
          onConfirm={onStop}
          onCancel={() => setConfirm(false)}
        />
      )}
    </div>
  );
}

/** An open circle on the way to the server, a ticked one once the server has the message. */
function Receipt({ sent, words }: { sent: boolean; words?: string }) {
  const label = words ?? (sent ? t("Sent") : t("Sending…"));
  return (
    <span className="receipt" role="img" aria-label={label} title={label}>
      {words && <span className="receipt-words">{words}</span>}
      <svg viewBox="0 0 16 16" aria-hidden="true">
        <circle cx="8" cy="8" r="6.25" />
        {sent && <path d="M5.3 8.3l1.9 1.9 3.6-4" />}
      </svg>
    </span>
  );
}

/**
 * The people who have read up to this message and no further, the latest first. A click lists
 * who they are, all of them, also those there was no room to show, in the app's dialog, as who
 * reacted is (WhoReacted.tsx), after Element X's "Seen by": each as
 * people are listed everywhere (their picture, their name and their address), and at the end
 * when they read it (`readAt`: the time today, else the day too). A click on someone leads to
 * who it is. As on Android (MessageActions.kt, `ReadersList`) and iOS (ReadersView.swift).
 */
function Readers({ client, readers, onPerson }: { client: Client; readers: Reader[]; onPerson: (userId: string) => void }) {
  const [listed, setListed] = useState(false);
  if (readers.length === 0) return null;
  const name = (p: Person) => p.display_name ?? localpart(p.user_id);
  const label = t("Read by {names}", { names: readers.map((r) => name(r.person)).join(", ") });
  return (
    <>
      <button type="button" className="readers" aria-label={label} title={label} onClick={() => setListed(true)}>
        {readers.slice(0, READERS_SHOWN).map(({ person: p }) => (
          <Avatar key={p.user_id} client={client} id={p.user_id} url={p.avatar_url} name={name(p)} tiny />
        ))}
        {readers.length > READERS_SHOWN && <span className="muted small">+{readers.length - READERS_SHOWN}</span>}
      </button>
      {listed && (
        <Dialog title={t("Read by")} onClose={() => setListed(false)}>
          {/* (Reaching out over the dialog's padding, as who reacted's list does.) */}
          <ul className="readers-list outset" aria-label={t("Read by")}>
            {readers.map(({ person: p, timestamp }) => (
              <li key={p.user_id}>
                <ListRow
                  title={t("About {name}", { name: name(p) })}
                  headline={name(p)}
                  supporting={p.user_id}
                  leading={{ avatar: { client, id: p.user_id, url: p.avatar_url, name: name(p) } }}
                  trailing={timestamp == null ? undefined : { meta: readAt(timestamp) }}
                  onClick={() => {
                    setListed(false);
                    onPerson(p.user_id);
                  }}
                />
              </li>
            ))}
          </ul>
        </Dialog>
      )}
    </>
  );
}

/** A flat line, for a voice message whose sender measured no loudness. */
const FLAT = Array.from({ length: 40 }, () => 200);

/** The speeds a voice message can play at, in the order a click goes through them, as Element X has them. */
const SPEEDS = [1, 1.5, 2, 0.5];
/** How fast voice messages play, for as long as the page is open: the same for each of them. */
let voiceSpeed = 1;
const voiceSpeedChanged = new EventTarget();

/** How fast voice messages play now, and the way to the next speed. */
function useVoiceSpeed(): [number, () => void] {
  const [speed, setSpeed] = useState(voiceSpeed);
  useEffect(() => {
    const changed = () => setSpeed(voiceSpeed);
    voiceSpeedChanged.addEventListener("change", changed);
    return () => voiceSpeedChanged.removeEventListener("change", changed);
  }, []);
  const faster = () => {
    voiceSpeed = SPEEDS[(SPEEDS.indexOf(voiceSpeed) + 1) % SPEEDS.length]!;
    voiceSpeedChanged.dispatchEvent(new Event("change"));
  };
  return [speed, faster];
}

/** A voice message: its loudness drawn as bars, and a button that plays it in place. */
function Voice({ client, body, file }: { client: Client; body: Pick<MediaBody, "source" | "mime" | "duration" | "waveform">; file?: File }) {
  const [wanted, setWanted] = useState(false);
  const [speed, faster] = useVoiceSpeed();
  const [playing, setPlaying] = useState(false);
  const [progress, setProgress] = useState(0);
  // Where to go once the sound is there, when the bars were touched before it was.
  const goTo = useRef<number | undefined>(undefined);
  const player = useRef<HTMLAudioElement>(null);
  const fetched = useMedia(client, wanted && !file ? body.source : undefined, body.mime);
  // (One recorded here and not sent yet is at hand: `file`.)
  const [at, setAt] = useState<string>();
  useEffect(() => {
    if (!file) return;
    const made = URL.createObjectURL(file);
    setAt(made);
    return () => URL.revokeObjectURL(made);
  }, [file]);
  const url = file ? (wanted ? at : undefined) : fetched;
  /** How long it is, in seconds: a browser's own recording often does not say so itself. */
  const lengthOf = (audio: HTMLAudioElement) => (Number.isFinite(audio.duration) ? audio.duration : (body.duration ?? 0) / 1000);
  const bars = body.waveform.length > 0 ? body.waveform : FLAT;
  const length = body.duration != null ? playTime(body.duration) : undefined;

  /** Moves to a place in it, `fraction` of the way through; plays it from there if it was not playing. */
  function seek(fraction: number) {
    const to = Math.min(1, Math.max(0, fraction));
    setProgress(to);
    const audio = player.current;
    if (!audio || audio.readyState === 0 || lengthOf(audio) === 0) {
      goTo.current = to;
      setWanted(true);
      return;
    }
    audio.currentTime = to * lengthOf(audio);
    if (audio.paused) void audio.play().catch(() => setPlaying(false));
  }

  function toggle() {
    if (!wanted) {
      setWanted(true);
      return;
    }
    const audio = player.current;
    if (!audio) return;
    if (audio.paused) void audio.play().catch(() => setPlaying(false));
    else audio.pause();
  }

  return (
    <span className="voice" role="group" aria-label={`${t("Voice message")}${length ? `, ${length}` : ""}`}>
      {/* Play and pause drawn, on a filled round button of 40, as on Android and iOS. */}
      <IconButton
        icon={playing ? "pause" : "play"}
        className="voice-play filled"
        label={playing ? t("Pause voice message") : t("Play voice message")}
        onClick={toggle}
      />
      {/* A touch on the bars moves there; the arrow keys move by a twentieth. */}
      <span
        className="bars"
        role="slider"
        tabIndex={0}
        aria-label={t("Place in the voice message")}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(progress * 100)}
        onClick={(event) => {
          const bounds = event.currentTarget.getBoundingClientRect();
          if (bounds.width > 0) seek((event.clientX - bounds.left) / bounds.width);
        }}
        onKeyDown={(event) => {
          if (event.key === "ArrowRight" || event.key === "ArrowLeft") {
            event.preventDefault();
            seek(progress + (event.key === "ArrowRight" ? 0.05 : -0.05));
          }
        }}
      >
        {bars.map((value, index) => (
          <span
            key={index}
            className={index / bars.length < progress ? "played" : undefined}
            style={{ height: `${Math.max(10, (value / 1024) * 100)}%` }}
          />
        ))}
      </span>
      <span className={url === "failed" ? "error-text" : "muted small"}>{url === "failed" ? t("Could not be loaded") : wanted && !url ? t("Loading…") : length}</span>
      {/* Faster or slower, as Element X has it: for every voice message from then on. */}
      {!file && (
        <button type="button" className="voice-speed" aria-label={t("Playback speed: {speed}", { speed: `${speed}×` })} onClick={faster}>
          {`${speed}×`}
        </button>
      )}
      {url && url !== "failed" && (
        <audio
          ref={(element) => {
            player.current = element;
            // (One's own recording, listened to before it goes, plays as it was said.)
            if (element) element.playbackRate = file ? 1 : speed;
          }}
          src={url}
          autoPlay
          onPlay={() => setPlaying(true)}
          onPause={() => setPlaying(false)}
          onLoadedMetadata={(e) => {
            const audio = e.currentTarget;
            if (goTo.current != null && lengthOf(audio) > 0) audio.currentTime = goTo.current * lengthOf(audio);
            goTo.current = undefined;
          }}
          onEnded={() => setProgress(0)}
          onTimeUpdate={(e) => {
            const audio = e.currentTarget;
            if (lengthOf(audio) > 0) setProgress(Math.min(1, audio.currentTime / lengthOf(audio)));
          }}
          onError={() => setPlaying(false)}
        />
      )}
    </span>
  );
}

/** How long, in milliseconds, "Send recording" waits after "Stop", whose place it takes: the second of two quick clicks must not send. */
const NOT_A_SECOND_CLICK = 500;

/**
 * A voice message recorded here and not sent yet, in place of the box: played and paused, its
 * loudness and its length, and the two ways on, deleting and sending it. It lies ready in the
 * conversation as a picked file does (drafts.ts), so that it is there again after another
 * conversation, a call or a new load of the page.
 */
function RecordedPreview({ client, file, voice, onDelete, onSend }: { client: Client; file: File; voice: Voiced; onDelete: () => void; onSend: () => void }) {
  const [settled, setSettled] = useState(false);
  const row = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const settling = setTimeout(() => setSettled(true), NOT_A_SECOND_CLICK);
    // The button that stopped is gone, and the focus with it: on to playing.
    if (document.activeElement === document.body) row.current?.querySelector<HTMLElement>(".voice-play")?.focus();
    return () => clearTimeout(settling);
  }, []);
  const body = useMemo(
    () => ({ source: "", mime: file.type, duration: voice.duration, waveform: voice.waveform.map((level) => Math.round(Math.min(1, Math.max(0, level)) * 1024)) }),
    [file, voice],
  );
  return (
    <div
      ref={row}
      className="recorded"
      role="group"
      aria-label={t("Voice message to send")}
      onKeyDown={(e) => {
        // (Enter still held down from stopping plays nothing and sends nothing.)
        if (e.key === "Enter" && e.repeat) e.preventDefault();
      }}
    >
      <Voice client={client} body={body} file={file} />
      <IconButton icon="delete" label={t("Delete recording")} onClick={onDelete} />
      <IconButton icon="send" label={t("Send recording")} className="filled" disabled={!settled} onClick={onSend} />
    </div>
  );
}

/**
 * A video or a sound. It is fetched when the user asks to play it, not before: the whole
 * file has to come down and be decrypted first, and it may be large.
 */
function Player({ client, body, label, onView }: { client: Client; body: MediaBody; label: string; onView: () => void }) {
  // The tile still plays in place. Its corner opens the same viewer as a picture.
  return (
    <span className="video-open">
      <InlinePlayer client={client} body={body} />
      <IconButton
        icon="open"
        label={t("Show video: {label}", { label })}
        onClick={(event) => {
          event.currentTarget.parentElement?.querySelector("video")?.pause();
          onView();
        }}
      />
    </span>
  );
}

function InlinePlayer({ client, body }: { client: Client; body: MediaBody }) {
  const [wanted, setWanted] = useState(false);
  const url = useMedia(client, wanted ? body.source : undefined, body.mime);
  const coming = wanted && url === undefined;
  // (Kept while it plays too: the player shows it until its first picture is drawn.)
  const poster = useMedia(client, body.thumbnail ?? undefined);
  // (As all that waits, it says so only once it has waited a moment: Loading.tsx.)
  const slow = useShownAfter(undefined, coming);
  const what = body.media === "video" ? "video" : "sound";
  const about = [KIND[body.media], body.duration != null && playTime(body.duration), body.size != null && fileSize(body.size)]
    .filter(Boolean)
    .join(", ");
  const still = poster && poster !== "failed" ? poster : undefined;
  if (wanted && url !== undefined) return <Playing client={client} body={body} what={what} url={url} still={still} />;
  if (what === "video") {
    // As messaging apps show a video: its still picture (dark where the sender sent none),
    // in its shape, with a round play button over the middle and its length in a corner.
    // As wide as a picture is (see .picture.sized); 16:9 where its shape is not known.
    // While its file comes, it stays as it is, as large and with its still picture, the same
    // button (which keeps the focus), busy: a spinner turns in its play button's place, and
    // "Loading…" is said. Then the player takes its place, as large, showing the still picture
    // until it has one of its own. (It gave way to a line "Loading…" until 3 December 2026: for
    // a reader above the end, what was under it jumped up by all that it was high, and back down
    // as the player came; at the end, the picture looked gone, a line of words in its place.)
    const ratio = body.width && body.height ? body.width / body.height : 16 / 9;
    return (
      <>
        <button
          type="button"
          className="video-tile"
          aria-busy={coming || undefined}
          onClick={() => setWanted(true)}
          style={{ "--ratio": ratio } as CSSProperties}
        >
          {still && <img className="poster" src={still} alt="" />}
          <span className="sr-only">{t("Play video: {name}", { name: body.filename })}</span>
          <span className={slow ? "play-mark loading" : "play-mark"} aria-hidden="true">
            {slow ? <span className="spinner large" /> : <Icon name="play" />}
          </span>
          {body.duration != null && (
            <span className="length" aria-hidden="true">
              {playTime(body.duration)}
            </span>
          )}
        </button>
        {coming && (
          <span className="sr-only" role="status">
            {slow ? t("Loading…") : ""}
          </span>
        )}
      </>
    );
  }
  if (coming) return <span className="muted small">{t("Loading…")}</span>;
  return (
    <button type="button" className="file play" onClick={() => setWanted(true)}>
      {/* Named by all that is written on it, with what a touch does said first for who cannot see the sign. */}
      <span className="file-name">
        <Icon name="play" />
        <span className="sr-only">{t("Play sound: {name}", { name: body.filename })}</span>
        <span aria-hidden="true">{body.filename}</span>
      </span>
      <span className="muted small">
        {about}. {t("Click to play.")}
      </span>
    </button>
  );
}

/**
 * The player of a video or a sound whose file (`url`) has come, or what kept it from playing;
 * a video shows its `still` picture until it has drawn one of its own.
 */
function Playing({ client, body, what, url, still }: { client: Client; body: MediaBody; what: "video" | "sound"; url: string | "failed"; still?: string }) {
  const [problem, setProblem] = useState(false);
  // The player with what is under it is taller than what it replaces (a sound's line; a
  // video's tile, around which it has a ground): all of it in view, or the end (IntoView).
  const bring = useContext(IntoView);
  const intoView = (event: { currentTarget: Element }) => bring(event.currentTarget);
  const save = (
    <button type="button" className="link small" onClick={() => download(client, body.source, body.filename, body.mime).catch(() => setProblem(true))}>
      {t("Save {name}", { name: body.filename })}
    </button>
  );
  if (url === "failed" || problem) {
    return (
      <span className="file">
        <span className="error-text" role="alert">
          {what === "video"
            ? url === "failed"
              ? t("This video could not be loaded.")
              : t("This video could not be played here.")
            : url === "failed"
              ? t("This sound could not be loaded.")
              : t("This sound could not be played here.")}
        </span>
        {url !== "failed" && save}
      </span>
    );
  }
  return (
    <span className="file">
      {what === "video" ? (
        <video
          className="player"
          src={url}
          poster={still}
          controls
          autoPlay
          playsInline
          aria-label={body.filename}
          // As large as its tile was (see .picture.sized).
          style={{ "--ratio": body.width && body.height ? body.width / body.height : 16 / 9 } as CSSProperties}
          onLoadedMetadata={intoView}
          onError={() => setProblem(true)}
        />
      ) : (
        <audio
          className="player"
          src={url}
          controls
          autoPlay
          aria-label={body.filename}
          onLoadedMetadata={intoView}
          onError={() => setProblem(true)}
        />
      )}
      {save}
    </span>
  );
}

/**
 * A file: a row with its drawing, its name, and under that its kind and size ("TXT · 20 bytes"),
 * as on Android and iOS; a click saves it.
 */
function FileChip({ client, body }: { client: Client; body: MediaBody }) {
  const [problem, setProblem] = useState(false);
  const about = [fileKind(body.filename), body.size != null && fileSize(body.size)].filter(Boolean).join(" · ");
  return (
    <button
      type="button"
      className="file-row"
      title={t("Save: {name}", { name: body.filename })}
      onClick={() => {
        setProblem(false);
        download(client, body.source, body.filename, body.mime).catch(() => setProblem(true));
      }}
    >
      <span className="file-drawing">
        <Icon name="file" />
      </span>
      <span className="file-about">
        <span className="sr-only">{KIND[body.media]}: </span>
        <span className="file-called">{body.filename}</span>
        {about && <span className="file-kind"> {about}</span>}
        {problem && <span className="error-text" role="alert"> {t("Could not be loaded. Click to try again.")}</span>}
      </span>
    </button>
  );
}

/** Fetch on first play. The file's own length then takes precedence over the sender's estimate. */
function Sound({ client, body, choosing }: { client: Client; body: MediaBody; choosing?: boolean }) {
  const [wanted, setWanted] = useState(false);
  const [playing, setPlaying] = useState(false);
  const [at, setAt] = useState(0);
  const [duration, setDuration] = useState(0);
  const [problem, setProblem] = useState<string>();
  const player = useRef<HTMLAudioElement>(null);
  const url = useMedia(client, wanted ? body.source : undefined, body.mime);

  function toggle() {
    if (!wanted) return setWanted(true);
    const audio = player.current;
    if (!audio) return;
    if (audio.paused) void audio.play().catch(() => setPlaying(false));
    else audio.pause();
  }

  const length = duration || body.duration || 0;
  const time = `${playTime(at)} / ${length > 0 ? playTime(length) : "–:––"}`;
  return (
    <span className="sound" role="group" aria-label={body.filename}>
      <IconButton
        icon={playing ? "pause" : "play"}
        label={playing ? t("Pause sound: {name}", { name: body.filename }) : t("Play sound: {name}", { name: body.filename })}
        onClick={toggle}
      />
      <span className="sound-about">
        <span className="sound-name">{body.filename}</span>
        <button
          type="button"
          className="link"
          onClick={() => download(client, body.source, body.filename, body.mime).catch(() => setProblem(t("This sound could not be loaded.")))}
        >
          {t("Save")}
        </button>
      </span>
      <span className="sound-position">
        <input
          type="range"
          aria-label={t("Playback position")}
          aria-valuetext={time}
          min={0}
          max={duration}
          step="any"
          value={Math.min(at, duration)}
          disabled={!duration || choosing}
          onContextMenu={(e) => {
            // Holding the thumb should not bring up the message menu.
            e.preventDefault();
            e.stopPropagation();
          }}
          onChange={(e) => {
            const audio = player.current;
            if (!audio) return;
            const ms = e.currentTarget.valueAsNumber;
            audio.currentTime = ms / 1000;
            setAt(ms);
          }}
        />
        <span className="muted">{time}</span>
      </span>
      {(problem || url === "failed") && (
        <span className="error-text" role="alert">
          {problem ?? t("This sound could not be loaded.")}
        </span>
      )}
      {url && url !== "failed" && (
        <audio
          ref={player}
          src={url}
          autoPlay
          onPlay={() => setPlaying(true)}
          onPause={() => setPlaying(false)}
          onDurationChange={(e) => {
            const seconds = e.currentTarget.duration;
            setDuration(Number.isFinite(seconds) && seconds > 0 ? seconds * 1000 : 0);
          }}
          onTimeUpdate={(e) => setAt(e.currentTarget.currentTime * 1000)}
          onEnded={() => setAt(0)}
          onError={() => {
            setPlaying(false);
            setDuration(0);
            setProblem(t("This sound could not be played here."));
          }}
        />
      )}
    </span>
  );
}

/** The word with an @ in front of the caret that is being typed, if there is one. */
function mentionQuery(text: string, caret: number): { start: number; query: string } | undefined {
  const query = /(?:^|\s)@([^\s@]*)$/.exec(text.slice(0, caret))?.[1];
  if (query === undefined) return undefined;
  return { start: caret - query.length - 1, query };
}

/** Where the word begins that ends at the caret, if there is one and it is not a command or begun with "@". */
function wordStart(text: string, caret: number): number | undefined {
  const word = /(?:^|\s)([^\s@/][^\s@]*)$/.exec(text.slice(0, caret))?.[1];
  return word === undefined ? undefined : caret - word.length;
}

/** The start of a name that Tab was pressed after, for as long as the caret is still in that word. */
function tabQuery(text: string, caret: number, start: number | undefined): { start: number; query: string } | undefined {
  if (start === undefined || caret <= start || wordStart(text, caret) !== start) return undefined;
  return { start, query: text.slice(start, caret) };
}

/**
 * The people in the room whose name or ID starts with what was typed, those first, then
 * the rest that have it in them; with `startOnly`, only the first kind.
 */
function candidates(members: Member[], query: string, startOnly = false): Member[] {
  const wanted = query.toLowerCase();
  const name = (m: Member) => (m.display_name?.trim() || localpart(m.user_id)).toLowerCase();
  const others = members.filter((m) => !m.is_own);
  const starting = others.filter((m) => name(m).startsWith(wanted) || localpart(m.user_id).toLowerCase().startsWith(wanted));
  const containing = others.filter((m) => !starting.includes(m) && (name(m).includes(wanted) || m.user_id.toLowerCase().includes(wanted)));
  return (startOnly ? starting : [...starting, ...containing]).slice(0, 8);
}

/** How someone is written in a message: by name, or by ID when the name is shared or missing. */
function mentionText(member: Member, members: Member[]): string {
  const name = member.display_name?.trim();
  if (!name || members.some((m) => m.user_id !== member.user_id && m.display_name?.trim() === name)) return member.user_id;
  return `@${name}`;
}

/**
 * Where the people named in `text` are written: every place of each one's words, the longer
 * words first, as the core makes them into links when the message goes (so "@Ann Lee" is not
 * taken for "@Ann"). In the order they stand in. As on Android (`namedIn`).
 */
export function namedIn(text: string, mentions: Mention[]): { start: number; end: number }[] {
  const taken: { start: number; end: number }[] = [];
  const longerFirst = mentions.filter((m) => m.text).sort((a, b) => b.text.length - a.text.length);
  for (const { text: words } of longerFirst) {
    for (let at = text.indexOf(words); at !== -1; at = text.indexOf(words, at + words.length)) {
      const end = at + words.length;
      if (!taken.some((one) => one.start < end && at < one.end)) taken.push({ start: at, end });
    }
  }
  return taken.sort((a, b) => a.start - b.start);
}

/** What may stand right before a name typed out, and after it (before a space or the end). */
const OPENING_A_NAME = new Set(["(", "[", "{", '"', "'", "“", "‘", "«", "¿", "<", "*", "_", "~"]);
const CLOSING_A_NAME = new Set([",", ".", ";", ":", "!", "?", ")", "]", "}", '"', "'", "’", "”", "»", "…", ">", "*", "_", "~"]);

/**
 * The names typed out with an "@" in `text` that stand for someone in the room, where they
 * stand, as the core makes them mentions when the message goes (`named_html` in the core's
 * timeline.rs): the name someone goes by ("@Tess Ray"), the first part of their ID ("@tess"),
 * both in any case where that still says who, or their whole ID. Only where it stands for
 * exactly one of the joined members and not for the user; as a word of its own; not in code.
 * Not one that ends at `typing` (where the caret is): that is still being written, and
 * becomes a pill with the space or the stop after it. The longer ones first, as the core
 * has it ("@Ann Lee" is not "@Ann"). As on Android and iOS (`typedNames`).
 */
export function typedNames(text: string, members: Member[], typing?: number): (Mention & { start: number; end: number })[] {
  if (!text.includes("@") || members.length === 0) return [];
  const exact = new Map<string, Set<string>>();
  const anyCase = new Map<string, Set<string>>();
  const add = (ways: Map<string, Set<string>>, way: string, userId: string) => ways.set(way, (ways.get(way) ?? new Set()).add(userId));
  const own = new Set<string>();
  for (const m of members) {
    if (m.membership !== "joined") continue;
    if (m.is_own) own.add(m.user_id);
    const ways = [`@${localpart(m.user_id)}`];
    const name = m.display_name?.trim();
    if (name) ways.push(`@${name}`);
    for (const way of ways) add(anyCase, way.toLowerCase(), m.user_id);
    for (const way of [...ways, m.user_id]) add(exact, way, m.user_id);
  }
  // (Only those written somewhere in it: a room can have thousands of people.)
  const lower = text.toLowerCase();
  const ways: { way: string; anyCase: boolean; userId: string }[] = [];
  for (const [whose, folded] of [[exact, false], [anyCase, true]] as const) {
    for (const [way, meant] of whose) {
      const userId = meant.size === 1 ? [...meant][0]! : undefined;
      if (!userId || own.has(userId) || way === "@room") continue;
      if ((folded ? lower : text).includes(way)) ways.push({ way, anyCase: folded, userId });
    }
  }
  ways.sort((a, b) => b.way.length - a.way.length || Number(a.anyCase) - Number(b.anyCase));
  // Code is left as written, as the core leaves it: blocks between ``` and words between `.
  const code = [...text.matchAll(/```[\s\S]*?(?:```|$)|`[^`\n]*`/g)].map((m) => ({ start: m.index, end: m.index + m[0].length }));
  const found: (Mention & { start: number; end: number })[] = [];
  for (const { way, anyCase: folded, userId } of ways) {
    for (let at = text.indexOf("@"); at !== -1; at = text.indexOf("@", at + 1)) {
      const written = text.slice(at, at + way.length);
      if ((folded ? written.toLowerCase() : written) !== way) continue;
      const end = at + way.length;
      if (end === typing || !standsAlone(text, at, end)) continue;
      if (code.some((c) => c.start <= at && end <= c.end) || found.some((f) => f.start < end && at < f.end)) continue;
      found.push({ user_id: userId, text: written, start: at, end });
    }
  }
  return found.sort((a, b) => a.start - b.start);
}

/** Whether what stands from `at` to `end` in `text` is a word of its own (`stands_alone` in the core). */
function standsAlone(text: string, at: number, end: number): boolean {
  const before = text[at - 1];
  if (before !== undefined && !/\s/.test(before) && !OPENING_A_NAME.has(before)) return false;
  let after = end;
  while (after < text.length && CLOSING_A_NAME.has(text[after]!)) after++;
  return after === text.length || /\s/.test(text[after]!);
}

/** How far the people offered for a name keep from the header over them and from the field, in pixels (--space-s). */
const OFFERS_GAP = 8;

/** What makes the layer of pills lay its words out as the field does, taken from the field. */
const LAID_OUT_AS_THE_FIELD = [
  "fontFamily", "fontSize", "fontWeight", "fontStyle", "fontStretch", "fontVariant", "fontFeatureSettings", "fontVariationSettings",
  "lineHeight", "letterSpacing", "wordSpacing", "textTransform", "textIndent", "tabSize", "direction",
  "paddingTop", "paddingRight", "paddingBottom", "paddingLeft",
  "borderTopWidth", "borderRightWidth", "borderBottomWidth", "borderLeftWidth", "boxSizing",
] as const;

function Composer({
  client,
  roomId,
  thread,
  timeline,
  whenOpen,
  namer,
  draft,
  onDone,
  onAgain,
  correcting,
  onFilled,
  onTyping,
  onWrite,
  toLatest,
  onCommanded,
  onEditLast,
}: {
  client: Client;
  roomId: string;
  /** For a thread: the event ID of the message it hangs under. */
  thread?: string;
  timeline?: Timeline;
  /** The timeline once it is open, for what is sent before `timeline` is there. */
  whenOpen: () => Promise<Timeline>;
  /** Where the box leaves the way to name someone in it, for their menu among the messages. */
  namer?: { current: ((person: Member, among: Member[]) => void) | undefined };
  draft: Draft;
  onDone: (completed: Draft) => void;
  /** Called with a correction that could not be sent, to go on with it: the box is free. */
  onAgain: (item: EventItem, words: string) => void;
  /** Where the box leaves the words of a message that is being changed, as they are now. */
  correcting: { current: string | undefined };
  /** Told whether the box holds something not sent: words, files laid ready, a recording. */
  onFilled?: (filled: boolean) => void;
  onTyping: (typing: boolean) => void;
  /** Called at every change the user types into the box, also to a message being changed. */
  onWrite?: () => void;
  /** Brings the conversation to its latest message: asked for when a message is sent, as Element does it. */
  toLatest: () => void;
  /** Called when what was written was a command such as "/part" or "/join", and is done. */
  onCommanded: (outcome: Commanded) => void;
  /** Takes up the latest message of one's own to change it (arrow up in an empty box); whether there was one. */
  onEditLast?: () => boolean;
}) {
  // What was written here earlier and not sent is in the box again: each conversation
  // keeps its own (see drafts.ts). Not the words of a message that is being changed: those
  // are that message's, and the draft waits behind them.
  // A thread keeps what was written in it apart from what was written in its room.
  const kept = thread ? `${roomId} ${thread}` : roomId;
  const [text, setText] = useState(() => draftOf(client.userId, kept));
  // The preview that goes with what is written, kept by its first link (LinkCard.tsx). A room
  // not known yet is taken to be encrypted: its preview is offered, not fetched.
  const [outgoing, setOutgoing] = useState<Outgoing>({});
  const encrypted = useContext(KnownRooms).find((room) => room.id === roomId)?.is_encrypted ?? true;
  useOutgoing(client, roomId, text, encrypted, outgoing, setOutgoing);
  const [restoredSelection, setRestoredSelection] = useState(() => selectionOf(client.userId, kept, text.length));
  const [caret, setCaret] = useState(restoredSelection[0]);
  const box = useRef<HTMLTextAreaElement>(null);
  // Place the selection with the restored words, before the next key or click, keeping
  // the current focus and the touch keyboard as they are.
  useLayoutEffect(() => {
    box.current?.setSelectionRange(...restoredSelection);
    setCaret(restoredSelection[0]);
  }, [restoredSelection]);
  useEffect(() => {
    correcting.current = draft.kind === "edit" ? text : undefined;
    if (draft.kind === "edit") return;
    keepDraft(client.userId, kept, text);
    if (box.current) keepSelection(client.userId, kept, box.current);
  }, [client, kept, text, draft.kind, correcting]);
  // Those named, kept with the words (drafts.ts): a name chosen is still a pill, and still
  // a mention when it goes, after the box was away and came back. Not those chosen while a
  // message is changed: those are that message's.
  const [mentions, setMentions] = useState<Mention[]>(() => {
    const words = draftOf(client.userId, kept);
    return mentionsOf(client.userId, kept).filter((m) => words.includes(m.text));
  });
  useEffect(() => {
    if (draft.kind !== "edit") keepMentions(client.userId, kept, mentions);
  }, [client, kept, mentions, draft.kind]);
  const [members, setMembers] = useState<Member[]>();
  const [chosen, setChosen] = useState(0);
  // Escape puts the list away until the word is typed on.
  const [dismissed, setDismissed] = useState<string>();
  // Where the word begins that Tab was pressed after, to complete it to a name.
  const [tabbed, setTabbed] = useState<number>();
  const [problem, setProblem] = useState<string>();
  // Files being read to send: a large video takes a while to be made smaller.
  const [preparing, setPreparing] = useState(0);
  // The people named in what is written, drawn as pills on a layer behind the field (see below).
  const pills = useRef<HTMLDivElement>(null);
  // Those chosen, and the names typed out in full that the core will make mentions of when
  // the message goes: a pill as soon as the space or the stop after one is typed, the first
  // time too.
  const chosenNamed = namedIn(text, mentions);
  const typed = useMemo(() => (members ? typedNames(text, members, caret) : []), [text, members, caret]);
  const named = [...chosenNamed, ...typed.filter((one) => !chosenNamed.some((c) => c.start < one.end && one.start < c.end))].sort(
    (a, b) => a.start - b.start,
  );
  const naming = named.length > 0;
  const picker = useRef<HTMLInputElement>(null);
  // On a phone or tablet the attach button offers the camera too, as on Android: the
  // browser opens it for a field that asks for a picture or a video to be taken.
  const photo = useRef<HTMLInputElement>(null);
  const video = useRef<HTMLInputElement>(null);
  // The plus whose panel is open (AttachPanel.tsx), where the focus goes back to.
  const [attachFrom, setAttachFrom] = useState<HTMLElement>();
  const [polling, setPolling] = useState(false);
  // Whether a place is being chosen to be sent.
  const [locating, setLocating] = useState(false);
  const placeCaret = useRef<number>(undefined);
  // Whether the box takes the focus as well, there.
  const caretFocus = useRef(true);
  // What is selected after a mark of the formatting bar, put back once the words are.
  const placeSelection = useRef<[number, number]>(undefined);
  // The formatting bar over the box, while it is wanted.
  const [formatting, setFormatting] = useState(false);
  const [pickerAt, setPickerAt] = useState<DOMRect>();
  // On a narrow window the picker stands under the box, here (StickerPicker.tsx), as tall as
  // the keyboard was (pickerSize.ts).
  const [dock, setDock] = useState<HTMLDivElement | null>(null);
  const narrow = useNarrow();
  useKeyboardKept();
  const listId = useId();
  // A voice message being recorded, and for how long.
  const [recording, setRecording] = useState<Recording>();
  // Files that were picked, pasted or dropped in, shown above the box until "Send": a
  // picture as itself, anything else by its name. Nothing goes out by being picked.
  // Like the words, they wait with their conversation and are there again when one comes
  // back to it, also after the page was loaded anew (drafts.ts). What shows a picture is let
  // go of when the picture is sent or taken away, not when the conversation is left.
  const [picked, setPicked] = useState<Picked[]>(() => laidReadyIn<Picked>(client.userId, kept));
  // (A voice message recorded here goes by itself, from a row of its own: RecordedPreview.)
  const files = useMemo(() => picked.filter((one) => !one.voice), [picked]);
  const attachments = useMemo(() => pickedForDisplay(files), [files]);
  const recorded = draft.kind === "edit" ? undefined : picked.find((one) => one.voice && one.file);
  // After a new load of the page, what was kept comes back from the browser's database in
  // its own time, before anything laid ready since. What the box holds is kept from then on
  // only: until then it does not know all that lies ready here.
  const [takenUp, setTakenUp] = useState(false);
  useEffect(() => {
    let current = true;
    void restoredIn<Picked>(client.userId, kept).then((back) => {
      if (!current) return;
      setPicked((were) => {
        const added = back.filter((one) => !were.some((other) => other.key === one.key));
        return added.length > 0 ? [...added, ...were] : were;
      });
      setTakenUp(true);
    });
    return () => {
      current = false;
    };
  }, [client, kept]);
  useEffect(() => {
    if (takenUp) keepLaidReady(client.userId, kept, picked);
  }, [client, kept, picked, takenUp]);
  // (Left before that: what was laid ready meanwhile is kept, after what was there.)
  const untaken = useRef<Picked[]>([]);
  untaken.current = takenUp ? [] : picked;
  useEffect(
    () => () => {
      const things = untaken.current;
      if (things.length === 0) return;
      const there = laidReadyIn(client.userId, kept).filter((one) => !things.some((other) => other.key === one.key));
      keepLaidReady(client.userId, kept, [...there, ...things]);
    },
    [client, kept],
  );
  // What was sent from here and could not go is in the box again, before what was written and
  // laid ready since (drafts.ts).
  // A correction is made again, with the words it had, as soon as nothing else is answered or
  // changed in the box; what was being written waits behind it, as behind any.
  const again = useRef<() => void>(undefined);
  again.current = () => {
    const correction = draft.kind === "new" ? takeCorrection<EventItem>(client.userId, kept) : undefined;
    if (correction) onAgain(correction.item, correction.words);
  };
  useEffect(() => again.current?.(), [client, kept, draft.kind]);
  useEffect(
    () =>
      takesBack(client.userId, kept, ({ words, mentions: pointedAt, things }) => {
        again.current?.();
        setPicked((were) => [...things.filter((one) => !were.some((other) => other.key === one.key)), ...were]);
        // (While a message is changed the box has that one's words: what was written before is
        // kept, and back once the change is done.)
        if (draft.kind === "edit" || !words) return;
        const field = box.current;
        if (field && document.activeElement === field) {
          const moved = words.length + 1;
          placeSelection.current = [field.selectionStart + moved, field.selectionEnd + moved];
        }
        setText((now) => (now.trim() ? `${words}\n${now}` : words));
        setMentions((were) => [...pointedAt, ...were]);
      }),
    [client, kept, draft.kind],
  );
  // How much of what was sent waits for the conversation to be open: said in the box.
  const [waiting, setWaiting] = useState(0);
  /** The open timeline for what is sent now: at once where it is there, else as soon as it is. */
  function opened(): Promise<Timeline> {
    if (timeline) return Promise.resolve(timeline);
    const opening = whenOpen();
    setWaiting((now) => now + 1);
    const settled = () => setWaiting((now) => now - 1);
    // (That it could not be opened is said in the conversation's place.)
    opening.then(settled, settled);
    return opening;
  }
  const [recordedFor, setRecordedFor] = useState(0);
  useEffect(() => {
    if (!recording) return;
    const started = performance.now();
    const tick = setInterval(() => setRecordedFor(performance.now() - started), 250);
    return () => clearInterval(tick);
  }, [recording]);
  // A recording left running when the conversation closes is ended: the microphone is let go
  // of, and what was said lies ready there for when one comes back. (Through a ref: a cleanup
  // on `recording` itself would also run when it is stopped.)
  const live = useRef<Recording>(undefined);
  // While the browser asks for the microphone; answered once the conversation was left, it
  // begins no recording.
  const asking = useRef<object>(undefined);
  useEffect(
    () => () => {
      asking.current = undefined;
      const going = live.current;
      live.current = undefined;
      if (!going) return;
      const giveBack = toGiveBack(client.userId, kept);
      going.stop().then((said) => said && giveBack({ things: [layReady(said)] }), () => undefined);
    },
    [client, kept],
  );
  // Closing or loading the page anew while someone speaks asks first: what is being recorded
  // is kept once it was stopped, and not before.
  useEffect(() => {
    if (!recording) return;
    const ask = (event: BeforeUnloadEvent) => event.preventDefault();
    window.addEventListener("beforeunload", ask);
    return () => window.removeEventListener("beforeunload", ask);
  }, [recording]);
  // Deleted or sent, the recording gives its place back to the box, and the focus with it
  // (not where that would bring a keyboard up on the screen).
  const hadRecorded = useRef(false);
  useEffect(() => {
    if (hadRecorded.current && !recorded && !touching() && document.activeElement === document.body) box.current?.focus();
    hadRecorded.current = recorded !== undefined;
  }, [recorded]);
  const hasFiles = draft.kind !== "edit" && files.length > 0;
  const replyTo = draft.kind === "reply" ? draft.to.id : undefined;
  const filled = text.trim() !== "" || hasFiles || recording !== undefined || recorded !== undefined;
  useEffect(() => onFilled?.(filled), [filled, onFilled]);

  // Typing goes to the message, wherever the last click was, as in Element: a click on a
  // message or a name takes the box's focus away, and the next key brings it back. The
  // key that does so is typed into the box, because the focus moves before the browser
  // acts on it. Left alone: keys meant for something else (a field, a dialog, a button
  // under the keyboard's focus, a shortcut), and a selection being copied.
  useEffect(() => {
    const onKey = (event: globalThis.KeyboardEvent) => {
      const field = box.current;
      if (!field || field.disabled || event.defaultPrevented || document.activeElement === field) return;
      const pasting = (event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === "v";
      const typing = event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey;
      if (!pasting && !typing) return;
      const at = document.activeElement;
      const elsewhere =
        at instanceof HTMLInputElement ||
        at instanceof HTMLTextAreaElement ||
        at instanceof HTMLSelectElement ||
        (at instanceof HTMLElement && at.isContentEditable);
      // A space on a button presses it.
      const pressing = event.key === " " && at instanceof HTMLElement && at !== document.body;
      if (elsewhere || pressing || document.querySelector("dialog[open]")) return;
      field.focus();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, []);

  async function record() {
    if (asking.current || live.current || recorded) return;
    setProblem(undefined);
    const mine = {};
    asking.current = mine;
    try {
      // (The microphone taken out ends it too: what was said until then can be listened to.)
      const started = await startRecording(() => void stopRecording());
      if (asking.current !== mine) return started.cancel();
      live.current = started;
      setRecordedFor(0);
      setRecording(started);
    } catch (e) {
      setProblem(e instanceof Error ? e.message : String(e));
    } finally {
      if (asking.current === mine) asking.current = undefined;
    }
  }

  /** Ends the recording: what was said lies ready, to be listened to, and goes from there. */
  async function stopRecording() {
    const going = live.current;
    if (!going) return;
    live.current = undefined;
    const giveBack = toGiveBack(client.userId, kept);
    try {
      const said = await going.stop();
      // (Also where the conversation was left meanwhile: it waits there.)
      if (said) giveBack({ things: [layReady(said)] });
    } catch (e) {
      // (As on Android and iOS, a recording with no sound in it is nothing to send.)
      setProblem(e instanceof NothingRecorded ? t("Nothing was recorded.") : e instanceof Error ? e.message : String(e));
    } finally {
      // (After what was given back is there: the box does not come between the two rows.)
      setTimeout(() => setRecording(undefined), 0);
    }
  }

  /** Sends the voice message that was listened to, by itself: as an answer, where one is being given. */
  const sentRecorded = useRef<string>(undefined);
  function sendRecorded(one: Picked) {
    // (Once, also where a second click comes before the first has taken it from the screen.)
    if (sentRecorded.current === one.key) return;
    sentRecorded.current = one.key;
    const writing = draft;
    const open = opened();
    const giveBack = toGiveBack(client.userId, kept);
    setProblem(undefined);
    setPicked((were) => were.filter((other) => other.key !== one.key));
    // Sent, it brings the reader to the latest, as what is written does.
    toLatest();
    void inOrder(roomId, () => sendOne(open, one, undefined, replyTo, giveBack, [])).then((accepted) => {
      if (!accepted) sentRecorded.current = undefined;
      else if (writing.kind === "reply") onDone(writing);
    });
  }

  // The people in the room are fetched once someone starts to be named, and kept.
  // A name is begun with "@", or, as in Element and on IRC, by Tab after its first letters.
  // Asked for at the first "@" in the box, wherever it stands, and at once for words with
  // one that come back with the conversation: a name typed out in full is a pill when it is
  // done (typedNames), which needs them. (Not when the conversation opens: in a room of
  // thousands that is a long list, fetched for nothing where no one is named.)
  const completing = mentionQuery(text, caret) ?? tabQuery(text, caret, tabbed);
  const wantMembers = members !== undefined || completing !== undefined || text.includes("@");
  useEffect(() => {
    if (!wantMembers) return;
    return client.onRoomDetails(roomId, (details) => setMembers(details.members));
  }, [client, roomId, wantMembers]);
  const choices =
    completing && members && `${completing.start}:${completing.query}` !== dismissed
      ? candidates(members, completing.query, text[completing.start] !== "@")
      : [];
  // Tab pressed before the people were known: once they are, one who alone fits is taken.
  const awaited = useRef(false);
  useEffect(() => {
    if (!awaited.current || !members) return;
    awaited.current = false;
    if (tabbed !== undefined && choices.length === 1) pick(choices[0]!);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [members]);
  // Tab's word is forgotten once the caret has left it.
  useEffect(() => {
    if (tabbed !== undefined && !tabQuery(text, caret, tabbed)) setTabbed(undefined);
  }, [text, caret, tabbed]);
  const current = Math.min(chosen, Math.max(choices.length - 1, 0));
  // The people offered stay under the header over the box (the room's, or a thread's), in the
  // window: as high as the room between that header and the box allows, five rows at most
  // (styles.css), scrolling. Where that is less than a row and a half, they reach down over
  // what stands over the field in the box (the card of an answer) as far as that gives them a
  // row and a half, never over the field. (On a short window with an answer open they ran over
  // the header, and out at the window's top.) As on Android and iOS.
  const offers = useRef<HTMLUListElement>(null);
  const offered = choices.length;
  useLayoutEffect(() => {
    const list = offers.current;
    const form = list?.parentElement;
    if (!list || !form) return;
    const fit = () => {
      const head = form.closest(".side")?.querySelector(":scope > .side-head") ?? form.closest(".room")?.querySelector(":scope > header");
      const ceiling = Math.max(0, head?.getBoundingClientRect().bottom ?? 0) + OFFERS_GAP;
      // (Where the list ends by its style: a pixel over the box's top edge.)
      const foot = form.getBoundingClientRect().top + 1;
      const field = (box.current ?? form).getBoundingClientRect().top - OFFERS_GAP;
      const style = getComputedStyle(list);
      const frame = ["paddingTop", "paddingBottom", "borderTopWidth", "borderBottomWidth"] as const;
      // (A row as it is laid out, not as drawn while the list grows in as it comes.)
      const row = list.querySelector<HTMLElement>(":scope > li")?.offsetHeight ?? 0;
      const least = Math.min(list.children.length, 1.5) * row + frame.reduce((sum, side) => sum + parseFloat(style[side]), 0);
      const above = foot - ceiling;
      const over = above >= least ? 0 : Math.max(0, Math.min(least - above, field - foot));
      list.style.setProperty("--offers-over", `${over}px`);
      list.style.setProperty("--offers-room", `${Math.max(0, above + over)}px`);
    };
    fit();
    const watching = new ResizeObserver(fit);
    watching.observe(form);
    window.addEventListener("resize", fit);
    return () => {
      watching.disconnect();
      window.removeEventListener("resize", fit);
    };
  }, [offered]);
  useEffect(() => setChosen(0), [completing?.start, completing?.query]);

  /** Lays files ready above the box, and puts the cursor in it: Enter sends them. */
  function attach(files: File[]) {
    if (files.length === 0) return;
    if (draft.kind === "edit") {
      setProblem(t("A picture can't be added while editing a message."));
      return;
    }
    setProblem(undefined);
    setPicked((were) => [
      ...were,
      ...files.map((file) => ({
        key: laidReadyKey(),
        file,
        url: file.type.startsWith("image/") ? URL.createObjectURL(file) : undefined,
      })),
    ]);
    box.current?.focus();
  }

  // Files dropped anywhere on the conversation (or on the thread, for its own box) are
  // laid ready like files that were picked. While they hover, the place says so.
  const attaching = useRef(attach);
  attaching.current = attach;
  useEffect(() => {
    const place = box.current?.closest<HTMLElement>(".side.thread, .room");
    if (!place) return;
    const files = (event: DragEvent) => event.dataTransfer?.types.includes("Files") === true;
    // Entering a child is leaving its parent: counted, so the mark stays while over any of it.
    let over = 0;
    const mark = (on: boolean) => {
      place.classList.toggle("dropping", on);
      place.dataset.drop = t("Drop the files here to attach them");
    };
    const enter = (event: DragEvent) => {
      if (!files(event) || draft.kind === "edit") return;
      over += 1;
      mark(true);
    };
    const leave = (event: DragEvent) => {
      if (!files(event)) return;
      over = Math.max(0, over - 1);
      if (over === 0) mark(false);
    };
    const hover = (event: DragEvent) => {
      if (!files(event)) return;
      // Without this the browser would open the file in place of the app.
      event.preventDefault();
      if (event.dataTransfer) event.dataTransfer.dropEffect = draft.kind === "edit" ? "none" : "copy";
    };
    const drop = (event: DragEvent) => {
      if (!files(event)) return;
      event.preventDefault();
      // The thread's box takes what is dropped on the thread; the room's the rest.
      event.stopPropagation();
      over = 0;
      mark(false);
      attaching.current([...(event.dataTransfer?.files ?? [])]);
    };
    place.addEventListener("dragenter", enter);
    place.addEventListener("dragleave", leave);
    place.addEventListener("dragover", hover);
    place.addEventListener("drop", drop);
    return () => {
      place.removeEventListener("dragenter", enter);
      place.removeEventListener("dragleave", leave);
      place.removeEventListener("dragover", hover);
      place.removeEventListener("drop", drop);
      mark(false);
    };
  }, [draft.kind]);

  // A keyboard user stays at the same place in the list. Wait for the new
  // numbers on the buttons before the next one is read out.
  const afterUnpick = useRef<HTMLElement | null>(null);
  useLayoutEffect(() => {
    const next = afterUnpick.current;
    afterUnpick.current = null;
    if (next?.isConnected && document.activeElement === document.body) next.focus();
  }, [picked]);

  function unpick(one: Picked, from: HTMLButtonElement | null) {
    if (from && from === document.activeElement) {
      const row = from.closest("li");
      const next = row?.nextElementSibling ?? row?.previousElementSibling;
      afterUnpick.current = next?.querySelector("button") ?? box.current;
    }
    if (one.url) URL.revokeObjectURL(one.url);
    setPicked((were) => were.filter((other) => other.key !== one.key));
  }

  /** Sends one picked attachment. An explicit reply uses the same target for every file. */
  async function sendOne(
    opening: Promise<Timeline>,
    one: Picked,
    caption: string | undefined,
    target: string | undefined,
    giveBack: (unsent: Unsent) => void,
    pointedAt: Mention[],
  ) {
    try {
      const open = await opening;
      if (one.file && one.voice) {
        const bytes = new Uint8Array(await one.file.arrayBuffer());
        const { duration, waveform } = one.voice;
        await open.sendFile({ name: one.file.name, mime: one.file.type, bytes, duration, voice: Float32Array.from(waveform), caption, replyTo: target });
      } else if (one.file) {
        setPreparing((now) => now + 1);
        const read = await readFile(client, one.file).finally(() => setPreparing((now) => now - 1));
        await open.sendFile({ ...read, caption, replyTo: target });
      } else if (one.sticker && !caption && !target) {
        await open.sendSticker(one.sticker);
      } else if (one.sticker) {
        // A sticker laid ready before replying can go as a picture with a caption or reply.
        const bytes = await client.media(JSON.stringify({ url: one.sticker.url }));
        await open.sendFile({
          name: one.sticker.body || one.sticker.name,
          mime: one.sticker.mime ?? "image/png",
          bytes,
          width: one.sticker.width ?? undefined,
          height: one.sticker.height ?? undefined,
          caption,
          replyTo: target,
        });
      }
      if (one.url) URL.revokeObjectURL(one.url);
      return true;
    } catch (e) {
      // Only a file that never reached the queue is laid ready again.
      setProblem(e instanceof Error ? e.message : String(e));
      giveBack({ words: caption, mentions: caption ? pointedAt : [], things: [one] });
      return false;
    }
  }

  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    // As high as what is written, up to a limit. The box's edge counts towards its height
    // and is not part of what `scrollHeight` measures: left out, the words are two pixels
    // too tall for the box, and the browser draws a scroll bar over its right side. A bar
    // is for a message longer than the limit, and only then.
    // (The composer keeps its height while the box is measured at one line: the conversation
    // over it would have the room of a box one line high for that moment, and the browser
    // keeps the view within what there is. At the end of the conversation, the view went up by
    // all the lines but one at every letter typed, and stayed there with the box as high
    // again: the latest messages went out of sight behind the box, and what came was no
    // longer followed (a report from the owner, December 2026). A box that really grows or
    // shrinks changes the room the conversation has once, after this, which keeps the reader
    // at the end there, and in place elsewhere: see Messages.)
    const composing = el.closest<HTMLElement>(".composer");
    if (composing) composing.style.minHeight = `${composing.getBoundingClientRect().height}px`;
    el.style.height = "auto";
    const needed = el.scrollHeight + (el.offsetHeight - el.clientHeight);
    el.style.height = `${Math.min(needed, 200)}px`;
    if (composing) composing.style.minHeight = "";
    el.style.overflowY = needed > 200 ? "auto" : "hidden";
    // The layer of pills, its words where the field's are: laid out alike, as wide (a scroll
    // bar of the same kind where the field has one) and scrolled as far.
    const layer = pills.current;
    if (layer) {
      const field = getComputedStyle(el);
      for (const property of LAID_OUT_AS_THE_FIELD) layer.style[property] = field[property];
      layer.style.overflowY = el.style.overflowY;
      layer.scrollTop = el.scrollTop;
    }
    if (placeSelection.current) {
      el.setSelectionRange(...placeSelection.current);
      el.focus();
      placeSelection.current = undefined;
    }
    if (placeCaret.current !== undefined) {
      el.setSelectionRange(placeCaret.current, placeCaret.current);
      if (caretFocus.current) el.focus();
      placeCaret.current = undefined;
      caretFocus.current = true;
    }
  }, [text, naming]);

  // Changing a message starts from its words; answering one starts empty. Either way the
  // user wants to type next.
  const subject = draft.kind === "reply" ? draft.to : draft.kind === "edit" ? draft.item : undefined;
  useEffect(() => {
    if (draft.kind === "edit") setText(draft.words ?? draft.item.typed ?? messageText(draft.item.body).text);
    if (draft.kind !== "new") box.current?.focus();
    // Only when the message being answered or changed is another one.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [draft.kind, subject?.id]);
  // A message being changed comes with the preview it had, or the word that it wanted none;
  // its link is not fetched or offered anew by itself. What was being written before it has
  // none of that.
  useEffect(() => {
    if (draft.kind !== "edit") {
      setOutgoing((was) => (was.original === undefined ? was : { link: was.link }));
      return;
    }
    const item = draft.item;
    let current = true;
    void client.firstLink(messageText(item.body).text).then((link) => {
      if (current) setOutgoing((was) => ({ ...outgoingFrom(item.link_preview, link), link: was.link }));
    });
    return () => {
      current = false;
    };
    // (As above.)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [draft.kind, subject?.id]);

  function restoreDraft() {
    const words = draftOf(client.userId, kept);
    setText(words);
    setMentions(mentionsOf(client.userId, kept));
    setRestoredSelection(selectionOf(client.userId, kept, words.length));
  }

  function cancel() {
    if (draft.kind === "edit") restoreDraft();
    onDone(draft);
  }
  // What is answered or changed is a message of the conversation as it was opened: opened
  // anew elsewhere (at the latest from an older part of the room, or the other way), it is not
  // among its messages, and the answer or change is given up. The words stay in the box.
  const answeredIn = useRef(timeline);
  useEffect(() => {
    if (!timeline) return;
    if (answeredIn.current && answeredIn.current !== timeline && draft.kind !== "new") cancel();
    answeredIn.current = timeline;
    // (Only when the conversation is opened anew.)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [timeline]);

  /** Puts an emoji from the picker where the caret stands. */
  function insert(emoji: string, focus = true) {
    setText(`${text.slice(0, caret)}${emoji}${text.slice(caret)}`);
    placeCaret.current = caret + emoji.length;
    caretFocus.current = focus;
    setCaret(caret + emoji.length);
    if (draft.kind !== "edit") onTyping(true);
  }

  /**
   * Names someone where the caret stands, as if they had been chosen after an "@": asked
   * for from their menu among the messages (PersonMenu.tsx), with the room's people as that
   * menu knew them, to tell whether their name is shared.
   */
  function nameFromMenu(person: Member, among: Member[]) {
    const written = mentionText(person, among.length > 0 ? among : (members ?? []));
    // Where the caret stood last, which a box without the focus still knows.
    const where = Math.min(box.current?.selectionEnd ?? caret, text.length);
    const before = text.slice(0, where);
    const after = text.slice(where);
    const lead = before === "" || /\s$/.test(before) ? "" : " ";
    const then = after.startsWith(" ") ? "" : " ";
    setText(`${before}${lead}${written}${then}${after}`);
    setMentions((were) => [...were.filter((m) => m.text !== written), { user_id: person.user_id, text: written }]);
    const end = before.length + lead.length + written.length + then.length;
    placeCaret.current = end;
    setCaret(end);
    if (draft.kind !== "edit") onTyping(true);
  }
  useEffect(() => {
    if (!namer) return;
    namer.current = nameFromMenu;
    return () => {
      namer.current = undefined;
    };
  });

  /** Puts the chosen person's name in place of what was typed after the @. */
  function pick(member: Member, at = completing) {
    if (!at) return;
    const written = mentionText(member, members ?? []);
    // Someone named first is spoken to: a colon follows, as Tab gives on IRC.
    const then = at.start === 0 && text[0] !== "@" ? ": " : " ";
    setText(`${text.slice(0, at.start)}${written}${then}${text.slice(caret)}`);
    setMentions((were) => [...were.filter((m) => m.text !== written), { user_id: member.user_id, text: written }]);
    setTabbed(undefined);
    const after = at.start + written.length + then.length;
    placeCaret.current = after;
    setCaret(after);
    onTyping(true);
  }

  function send() {
    const message = text.trim();
    if (!message && !hasFiles) return;
    // Sent before the conversation is open, it waits for that in its place among what is sent
    // here; what cannot go is back in the box, or waits there where that was left (drafts.ts).
    const open = opened();
    const giveBack = toGiveBack(client.userId, kept);
    // What is sent comes in at the end, and its writer is brought there to see it, from
    // wherever in the conversation they were reading (as in Element). Not for the new
    // words of a message: those stand where the message does.
    if (draft.kind !== "edit") toLatest();
    if (hasFiles) {
      // Reserve all send turns now, before the first file is read. The words are the
      // first file's caption, including when every file answers the same message.
      const sent = files.map((one, i) => inOrder(roomId, () => sendOne(open, one, i === 0 ? message || undefined : undefined, replyTo, giveBack, mentions)));
      setPicked((were) => were.filter((one) => one.voice));
      setProblem(undefined);
      setText("");
      setMentions([]);
      onTyping(false);
      if (draft.kind === "reply") {
        void Promise.all(sent).then((accepted) => {
          if (accepted.every(Boolean)) onDone(draft);
        });
      }
      return;
    }
    // Only the people still written in the message are pointed at.
    const pointedAt = mentions.filter((m) => message.includes(m.text));
    // With the preview the box shows, or none where its card was taken away.
    const preview = outgoingChoice(outgoing);
    setOutgoing({});
    // After a change, what was being written before it is back, with the people named in it.
    if (draft.kind === "edit") restoreDraft();
    else {
      setText("");
      setMentions([]);
    }
    onTyping(false);
    setProblem(undefined);
    // A command such as "/invite" or "/topic" is done and not sent; anything else goes
    // out as a message. What a message is corrected to is never a command that does something
    // (the core reads "/spoiler" there, which says how it is shown). Messages sent one right
    // after another go out in that order: the core keeps a room's order
    // (turns.rs), and here they wait only behind what is made ready before it is sent, a
    // file that is read (sendOrder.ts).
    const writing = draft;
    const sending = inOrder(roomId, async () => {
      const timeline = await open;
      if (writing.kind === "edit") return timeline.edit(writing.item.id, message, preview);
      const outcome = await client.runCommand(roomId, message);
      if (outcome.done) return onCommanded(outcome);
      return writing.kind === "reply" ? timeline.sendReply(writing.to.id, message, pointedAt, preview) : timeline.sendText(message, pointedAt, preview);
    });
    if (writing.kind !== "reply") onDone(writing);
    sending.then(() => {
      if (writing.kind === "reply") onDone(writing);
    }, (e) => {
      setProblem(e instanceof Error ? e.message : String(e));
      giveBack(writing.kind === "edit" ? { correction: { item: writing.item, words: message } } : { words: message, mentions: pointedAt });
    });
  }

  /** Hides what is selected, or shows it again: as the core says it is written. */
  async function hideSelected(start: number, end: number) {
    const done = await client.hideSelected(text, start, end);
    // (Not over what was typed in the meantime.)
    if (done.text === text || box.current?.value !== text) return;
    setText(done.text);
    placeSelection.current = [done.start, done.end];
  }

  function onKeyDown(event: KeyboardEvent<HTMLTextAreaElement>) {
    const field = event.currentTarget;
    const mod = (event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey;
    // Marks for what is selected, as the formatting bar puts them (and Element's keys).
    const keyed = mod ? ({ b: "bold", i: "italic", u: "underline", e: "code" } as const)[event.key.toLowerCase() as "b" | "i" | "u" | "e"] : undefined;
    if (keyed) {
      event.preventDefault();
      const done = marked(text, field.selectionStart, field.selectionEnd, keyed);
      setText(done.text);
      placeSelection.current = [done.start, done.end];
      return;
    }
    // The conversation scrolled from the box, a page at a time.
    if ((event.key === "PageUp" || event.key === "PageDown") && !event.ctrlKey && !event.altKey && !event.metaKey) {
      const list = field.closest(".room, .side")?.querySelector<HTMLElement>(".messages");
      if (list) {
        event.preventDefault();
        list.scrollBy({ top: (event.key === "PageUp" ? -1 : 1) * list.clientHeight * 0.9 });
      }
      return;
    }
    // Arrow up in an empty box: the latest message of one's own, to change it.
    if (event.key === "ArrowUp" && !text && choices.length === 0 && draft.kind === "new" && !event.shiftKey && !event.ctrlKey && !event.altKey && !event.metaKey) {
      if (onEditLast?.()) event.preventDefault();
      return;
    }
    // Enter may still be down when the last removal returns focus here.
    // Wait for a new press to take a name or send. Shift+Enter can still type newlines.
    if (event.key === "Enter" && event.repeat && !event.nativeEvent.isComposing && (choices.length > 0 || !event.shiftKey)) {
      event.preventDefault();
      return;
    }
    if (choices.length > 0) {
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        event.preventDefault();
        const step = event.key === "ArrowDown" ? 1 : choices.length - 1;
        setChosen((current + step) % choices.length);
        return;
      }
      if (event.key === "Enter" || event.key === "Tab") {
        event.preventDefault();
        pick(choices[current]!);
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        setDismissed(`${completing?.start}:${completing?.query}`);
        return;
      }
    }
    if (event.key === "Tab" && !event.shiftKey && !event.ctrlKey && !event.altKey && !event.metaKey) {
      // Tab after the first letters of a name completes it: at once if only one person
      // fits, else from the list. After anything else Tab does what it always does.
      const start = wordStart(text, caret);
      if (start === undefined) return;
      const fitting = members ? candidates(members, text.slice(start, caret), true) : undefined;
      // Nobody by those letters: the key is not kept here, it moves on through the page.
      if (fitting?.length === 0) return;
      event.preventDefault();
      if (fitting?.length === 1) pick(fitting[0]!, { start, query: text.slice(start, caret) });
      else {
        awaited.current = !members;
        setTabbed(start);
      }
      return;
    }
    if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
      event.preventDefault();
      // Focus can arrive here while Enter is still down after the last removal.
      if (!event.repeat) send();
    } else if (event.key === "Escape" && draft.kind !== "new") {
      cancel();
    }
  }

  function sentFromPanel() {
    toLatest();
    if (draft.kind === "reply") onDone(draft);
  }

  // What is being answered or corrected: a card at the top of the box, its sender over up to
  // two lines of it, as Element X has it.
  const drafting = subject && (
    <div
      className="drafting"
      role="group"
      aria-label={
        draft.kind === "reply"
          ? t("Replying to {who}: {text}", { who: subject.sender_name ?? localpart(subject.sender), text: preview(subject) || t("a message") })
          : t("Editing your message")
      }
    >
      <span className="drafting-words" aria-hidden="true">
        <strong>{draft.kind === "reply" ? (subject.sender_name ?? localpart(subject.sender)) : t("Editing your message")}</strong>
        {draft.kind === "reply" && <span>{preview(subject) || t("a message")}</span>}
      </span>
      <IconButton icon="close" label={t("Cancel")} onClick={cancel} />
    </div>
  );

  return (
    <>
    <form
      className="composer"
      onSubmit={(e) => {
        e.preventDefault();
        send();
      }}
    >
      {waiting > 0 && <LoadingInline className="preparing" words={t("Sending once the conversation is open…")} />}
      {preparing > 0 && <LoadingInline className="preparing" words={t("Getting the file ready…")} />}
      {problem && <ErrorText text={problem} assertive />}
      {choices.length > 0 && (
        <ul ref={offers} className="mention-list" role="listbox" aria-label={t("People to mention")} id={listId}>
          {choices.map((member, index) => {
            const name = member.display_name?.trim() || localpart(member.user_id);
            // Someone with their address: a row of two lines, as everywhere else.
            return (
              <ListRow
                as="li"
                key={member.user_id}
                id={`${listId}-${index}`}
                role="option"
                aria-selected={index === current}
                selected={index === current}
                onMouseDown={(e) => {
                  // Not a click: the field would lose focus first.
                  e.preventDefault();
                  pick(member);
                }}
                headline={name}
                supporting={member.user_id}
                leading={{ avatar: { client, id: member.user_id, url: member.avatar_url, name } }}
              />
            );
          })}
        </ul>
      )}
      {hasFiles && (
        <ul className="picked" aria-label={t("Files to send")}>
          {attachments.map(({ one, name, remove }) => (
            <li key={one.key}>
              {one.sticker ? (
                <span className="picked-sticker">
                  <Sticker client={client} image={one.sticker} />
                </span>
              ) : one.url ? (
                <img src={one.url} alt={name} />
              ) : (
                <span className="file-name">{name}</span>
              )}
              {one.file && <span className="muted">{fileSize(one.file.size)}</span>}
              <IconButton
                icon="close"
                label={remove}
                onKeyDown={(e) => {
                  // Holding Enter must not remove the next file too.
                  if (e.key === "Enter" && e.repeat) e.preventDefault();
                }}
                onClick={(e) => unpick(one, e.detail === 0 ? e.currentTarget : null)}
              />
            </li>
          ))}
        </ul>
      )}
      {!hasFiles && !recording && !recorded && <OutgoingCard client={client} encrypted={encrypted} outgoing={outgoing} setOutgoing={setOutgoing} />}
      {pickerAt && timeline && (
        <Picker
          client={client}
          roomId={roomId}
          anchor={pickerAt}
          dock={dock}
          // A sticker or a GIF goes with a new message, not with an answer's correction.
          onlyEmoji={draft.kind !== "new"}
          // It stays for more than one emoji; what is picked goes where the caret stood. Under
          // the box on a touch screen, without the box taking the focus: the keyboard would
          // come up over the picker.
          onEmoji={(emoji) => insert(emoji, !(narrow && touching()))}
          // Laid ready above the box like a file: sent with Enter, with words or without,
          // or taken out again.
          onSticker={(sticker) => {
            setProblem(undefined);
            setPicked((were) => [...were, { key: laidReadyKey(), sticker }]);
          }}
          onGif={(gif) => attach([gif])}
          onClose={() => {
            setPickerAt(undefined);
            box.current?.focus();
          }}
        />
      )}
      <input
        ref={picker}
        type="file"
        multiple
        hidden
        onChange={(e) => {
          attach([...(e.target.files ?? [])]);
          e.target.value = "";
        }}
      />
      {/* (Only where the page is used by touch: elsewhere the browser could not take one.) */}
      {touching() &&
        (
          [
            [photo, "image/*"],
            [video, "video/*"],
          ] as const
        ).map(([ref, kind]) => (
          <input
            key={kind}
            ref={ref}
            type="file"
            accept={kind}
            capture="environment"
            hidden
            onChange={(e) => {
              attach([...(e.target.files ?? [])]);
              e.target.value = "";
            }}
          />
        ))}
      {/* As on Android, and as WhatsApp has it: what is added to a message at the start of
          the box, inside it, emoji at its end, and the button that sends right of it. With
          nothing to send, that button records a voice message: one place for both.
          A recording takes the whole row until it is stopped, and then until it is sent or
          deleted (RecordedPreview). */}
      {recording ? (
        <>
          <span className="recording" role="status">
            <span className="dot" aria-hidden="true" />
            {t("Recording {time}", { time: playTime(recordedFor) })}
          </span>
          <IconButton
            icon="close"
            label={t("Cancel")}
            onClick={() => {
              // (Not once it was stopped: then there is something to listen to.)
              if (!live.current) return;
              live.current.cancel();
              live.current = undefined;
              setRecording(undefined);
            }}
          />
          {/* (It has the focus the microphone had; Enter still held down does not stop it.) */}
          <IconButton
            icon="stop"
            label={t("Stop recording")}
            className="filled"
            autoFocus
            onKeyDown={(e) => {
              if (e.key === "Enter" && e.repeat) e.preventDefault();
            }}
            onClick={() => void stopRecording()}
          />
        </>
      ) : recorded?.file && recorded.voice ? (
        <>
          {drafting}
          <RecordedPreview
            key={recorded.key}
            client={client}
            file={recorded.file}
            voice={recorded.voice}
            onDelete={() => setPicked((were) => were.filter((one) => one.key !== recorded.key))}
            onSend={() => sendRecorded(recorded)}
          />
        </>
      ) : (
        <>
          {attachFrom && (
            <AttachPanel
              from={attachFrom}
              actions={[
                ...(draft.kind === "edit" ? [] : [
                  // The system's picker of photos and videos; files of any kind under File. One
                  // field for both, told each time what it is for (tests and drops find one).
                  {
                    label: t("Gallery"),
                    icon: "gallery",
                    onSelect: () => {
                      if (!picker.current) return;
                      picker.current.accept = "image/*,video/*";
                      picker.current.click();
                    },
                  },
                  // (Only where the page is used by touch: elsewhere the browser could not take one.)
                  ...(touching()
                    ? ([
                        { label: t("Camera"), icon: "photo", onSelect: () => photo.current?.click() },
                        { label: t("Video"), icon: "call", onSelect: () => video.current?.click() },
                      ] satisfies AttachAction[])
                    : []),
                  {
                    label: t("File"),
                    icon: "file",
                    onSelect: () => {
                      if (!picker.current) return;
                      picker.current.accept = "";
                      picker.current.click();
                    },
                  },
                  { label: t("Poll"), icon: "poll", onSelect: () => setPolling(true) },
                  { label: t("Location"), icon: "place", onSelect: () => setLocating(true) },
                ] satisfies AttachAction[]),
                // Marks for bold, a list and so on, over the box (as in Element X).
                { label: t("Formatting"), icon: "format", on: formatting, onSelect: () => setFormatting((on) => !on) },
              ] satisfies AttachAction[]}
              onClose={() => setAttachFrom(undefined)}
            />
          )}

          {formatting && (
            <div className="format-bar" role="toolbar" aria-label={t("Text formatting")}>
              {(
                [
                  ["bold", t("Bold")],
                  ["italic", t("Italic")],
                  ["underline", t("Underline")],
                  ["strike", t("Strikethrough")],
                  ["spoiler", t("Spoiler")],
                  ["code", t("Code")],
                  ["link", t("Link")],
                  ["quote", t("Quote")],
                  ["bullets", t("Bulleted list")],
                  ["numbers", t("Numbered list")],
                ] as const
              ).map(([mark, label]) => (
                <IconButton
                  key={mark}
                  icon={mark === "spoiler" ? "eye-off" : mark}
                  label={label}
                  // (The box keeps what is selected while the mark is chosen.)
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() => {
                    const field = box.current;
                    if (!field) return;
                    const [start, end] = [field.selectionStart, field.selectionEnd];
                    if (mark === "spoiler") return void hideSelected(start, end);
                    const done = marked(text, start, end, mark);
                    setText(done.text);
                    placeSelection.current = [done.start, done.end];
                  }}
                  disabled={!timeline}
                />
              ))}
              <IconButton icon="close" label={t("Close text formatting")} className="format-close" onClick={() => setFormatting(false)} />
            </div>
          )}
          {/* The box a message is written in, as WhatsApp has it: one
              filled field from the row's start to the button that sends, which only grows
              taller as lines are added; the plus and the emoji inside it, at its foot, the
              words between them; the button that sends beside it. Nothing moves sideways as
              lines come and go. As on Android (ComposerRow.kt) and iOS. */}
          <div className="entry">
          <div className="box">
            {drafting}
            {/* What goes into a message besides words: a panel of round buttons, as Signal and
                WhatsApp have it (asked for on 2026-12-04; AttachPanel.tsx). A plus, as it leads to
                more than files. */}
            <IconButton
              icon="plus"
              label={t("Attach")}
              aria-haspopup="dialog"
              aria-expanded={attachFrom !== undefined}
              onClick={(e) => setAttachFrom(e.currentTarget)}
              disabled={!timeline}
            />
            {/* The people named in it as pills, as in the messages (and as Element has them):
                the same words on a layer behind the field, in the same places, the field's
                own letters clear over them while there are any. */}
            <div className={naming ? "field named" : "field"}>
            {naming && (
              <div className="field-pills" ref={pills} aria-hidden="true">
                {named.map((one, index) => (
                  <Fragment key={one.start}>
                    {text.slice(named[index - 1]?.end ?? 0, one.start)}
                    <span className="pill">{text.slice(one.start, one.end)}</span>
                  </Fragment>
                ))}
                {text.slice(named.at(-1)?.end ?? 0)}
                {/* (A last line that is empty counts too, as in the field.) */}
                {"\u200b"}
              </div>
            )}
            <textarea
              ref={box}
              rows={1}
              value={text}
              onScroll={(e) => {
                if (pills.current) pills.current.scrollTop = e.currentTarget.scrollTop;
              }}
              onChange={(e) => {
                setText(e.target.value);
                setCaret(e.target.selectionStart);
                onWrite?.();
                // Changing a message one has sent is not writing a new one.
                if (draft.kind !== "edit") onTyping(e.target.value.trim() !== "");
              }}
              onSelect={(e) => {
                setCaret(e.currentTarget.selectionStart);
                if (draft.kind !== "edit") keepSelection(client.userId, kept, e.currentTarget);
              }}
              // A touch on the box brings the keyboard up in the picker's place under it: one
              // or the other, as in the apps.
              onPointerDown={(e) => {
                if (pickerAt && narrow && e.pointerType === "touch") setPickerAt(undefined);
              }}
              onKeyDown={onKeyDown}
              onPaste={(e) => {
                const files = [...e.clipboardData.files];
                if (files.length > 0) {
                  e.preventDefault();
                  attach(files);
                }
              }}
              placeholder={hasFiles ? t("Add a few words") : t("Message…")}
              aria-label={t("Message")}
              aria-autocomplete="list"
              aria-controls={choices.length > 0 ? listId : undefined}
              aria-activedescendant={choices.length > 0 ? `${listId}-${current}` : undefined}
            />
            </div>
            {/* (By the button, a click beside the picker closes it; under the box, the button does.) */}
            <IconButton
              icon="react"
              label={t("Emoji")}
              aria-expanded={pickerAt !== undefined}
              onClick={(e) => setPickerAt(pickerAt ? undefined : e.currentTarget.getBoundingClientRect())}
              disabled={!timeline}
            />
          </div>
          {/* One button, the microphone while there is nothing to send and the way to send it
              once there is: its drawing changes over (Icon.tsx), and it keeps the focus. */}
          <IconButton
            swap
            className="filled"
            {...(canRecord() && draft.kind === "new" && !text.trim() && picked.length === 0
              ? { icon: "microphone", label: t("Record a voice message"), onClick: () => void record(), disabled: !timeline }
              : {
                  type: "submit",
                  icon: draft.kind === "edit" ? "save" : "send",
                  label: draft.kind === "edit" ? t("Save") : t("Send"),
                  disabled: !text.trim() && !hasFiles,
                })}
          />
          </div>
        </>
      )}
    </form>
    {/* Where the picker stands on a narrow window: under the box, in the keyboard's place. */}
    <div className="picker-dock" ref={setDock} />
    {/* A poll or a place sent from its dialog is a message sent: it leads to the latest too. */}
    {/* Dialogs with forms stand outside the composer's form, so only one gets submitted. */}
    {polling && timeline && <PollDialog roomId={roomId} timeline={timeline} replyTo={replyTo} onSent={sentFromPanel} onDone={() => setPolling(false)} />}
    {locating && timeline && (
      <LocationDialog client={client} roomId={roomId} timeline={timeline} replyTo={replyTo} onSent={sentFromPanel} onDone={() => setLocating(false)} />
    )}
    </>
  );
}

/** The most links of one message that are offered for copying, as on Android. */
const LINKS_OFFERED = 4;

/**
 * The web addresses written in `text` (as `URL_IN_TEXT` finds them), each once, without the
 * full stop or bracket after it; one written from `www.` on with `https://` before it.
 */
function linksIn(text: string): string[] {
  const found = [...text.matchAll(URL_IN_TEXT)].map((m) => withScheme(sentenceOff(m[0])));
  return [...new Set(found)].slice(0, LINKS_OFFERED);
}

/**
 * An address without the full stops, commas and brackets after it, which are the sentence's:
 * in one pass back from its end. (A pattern for them is tried again from each one on, where
 * a run of them is not the end: in an engine that only backtracks, as V8 without the fallback
 * that Chromium gives it, three seconds for 60,000 brackets, at every drawing of the message.)
 */
function sentenceOff(address: string): string {
  let end = address.length;
  while (end > 0 && ".,;:!?)]'".includes(address[end - 1]!)) end -= 1;
  return address.slice(0, end);
}

/** "Copy link", or with several, which one: by its address without the scheme, cut short. */
function linkLabel(link: string, of: number): string {
  return of === 1 ? t("Copy link") : t("Copy link: {link}", { link: link.replace(/^[a-z]+:\/\//, "").slice(0, 32) });
}


/** Whether the page is used by touch (a phone, a tablet), where the browser can take a photo for a field. */
function touching(): boolean {
  return window.matchMedia("(pointer: coarse)").matches;
}

/**
 * A poll asked from the attach panel, as Element has it, or one's own changed from its
 * message: the question, two to twenty
 * answers (one more field whenever the last is filled in), and whether several may be
 * chosen and whether who chose what is kept until it has ended.
 */
function PollDialog(props: { roomId: string; timeline: Timeline; onDone: () => void } & (
  /** `onSaving`: told as its change is on its way (true), and once that failed (false). */
  | { edit: PollItem; onSaving: (saving: boolean) => void }
  | { edit?: undefined; replyTo?: string; onSent: () => void }
)) {
  const { roomId, timeline, edit, onDone } = props;
  const [question, setQuestion] = useState(edit?.body.question ?? "");
  const [answers, setAnswers] = useState(() => {
    if (!edit) return ["", ""];
    const texts = edit.body.answers.map((answer) => answer.text);
    return texts.length < 20 ? [...texts, ""] : texts;
  });
  const [several, setSeveral] = useState((edit?.body.max_selections ?? 1) > 1);
  const [hidden, setHidden] = useState(edit ? !edit.body.shows_votes : false);
  const [busy, setBusy] = useState(false);
  const saving = !!edit && busy;
  const [problem, setProblem] = useState<string>();
  const filled = answers.filter((answer) => answer.trim());
  // (Nothing changed: nothing to save.)
  const changed = !edit || question.trim() !== edit.body.question || several !== edit.body.max_selections > 1 ||
    hidden === edit.body.shows_votes || filled.map((answer) => answer.trim()).join("\n") !== edit.body.answers.map((answer) => answer.text).join("\n");
  const ready = question.trim() !== "" && filled.length >= 2 && changed;
  // Whether this form still stands as the answer to its change comes: the conversation may have
  // taken it away, or the account may be left.
  const current = useRef(false);
  useLayoutEffect(() => {
    if (!edit) return;
    current.current = true;
    const cancel = () => {
      current.current = false;
      onDone();
    };
    window.addEventListener(LEAVING_ACCOUNT, cancel);
    return () => {
      current.current = false;
      window.removeEventListener(LEAVING_ACCOUNT, cancel);
    };
  }, [edit, onDone]);
  return (
    <Dialog title={edit ? t("Edit poll") : t("Poll")} onClose={onDone} busy={saving}>
      <form
        className="stack poll-form"
        onSubmit={(e) => {
          e.preventDefault();
          if (!ready || busy) return;
          setBusy(true);
          setProblem(undefined);
          // A new poll goes in its place among what is sent; a change to one does not wait for that.
          if (props.edit) props.onSaving(true);
          (props.edit
            ? besideOrder(() => timeline.editPoll(props.edit.id, question, filled, several, hidden))
            : inOrder(roomId, () => timeline.sendPoll(question, filled, several, hidden, props.replyTo))
          ).then(() => {
            if (!props.edit) props.onSent();
            else if (!current.current) return;
            onDone();
          }, (e) => {
            setProblem(errorWords(e));
            setBusy(false);
            if (props.edit && current.current) props.onSaving(false);
          });
        }}
      >
        <TextInput kind="multiline" lines={4} label={t("Question")} value={question} onChange={setQuestion} disabled={saving} autoFocus />
        {answers.map((answer, n) => (
          <span key={n} className="poll-answer-field">
            <TextInput
              label={t("Answer {n}", { n: n + 1 })}
              value={answer}
              disabled={saving}
              onChange={(value) => {
                const now = answers.map((was, m) => (m === n ? value : was));
                // One more field once the last is written in, up to twenty.
                if (n === answers.length - 1 && value.trim() && answers.length < 20) now.push("");
                setAnswers(now);
              }}
            />
            {answers.length > 2 && (
              <IconButton icon="close" label={t("Remove answer {n}", { n: n + 1 })} disabled={saving} onClick={() => {
                const now = answers.filter((_, m) => m !== n);
                // (Out of the full twenty: again a field to fill in.)
                setAnswers(answer.trim() && now.at(-1)?.trim() ? [...now, ""] : now);
              }} />
            )}
          </span>
        ))}
        {/* Boxes the whole row ticks, reaching out over the dialog's padding, in line with the fields. */}
        <ListRow
          className="outset"
          density="compact"
          wrap
          disabled={saving}
          leading={{ check: { checked: several, onChange: setSeveral } }}
          headline={t("Several answers may be chosen")}
        />
        <ListRow
          className="outset"
          density="compact"
          wrap
          disabled={saving}
          leading={{ check: { checked: hidden, onChange: setHidden } }}
          headline={t("Results only when the poll has ended")}
          supporting={t("Until then everyone sees only their own choice.")}
        />
        {problem && <ErrorText text={problem} assertive />}
        <span className="dialog-actions">
          <button type="button" className="link" onClick={onDone} disabled={saving}>
            {t("Cancel")}
          </button>
          <button type="submit" className="link" disabled={busy || !ready}>
            {edit ? (busy ? t("Saving…") : t("Save")) : (busy ? t("Asking…") : t("Ask"))}
          </button>
        </span>
      </form>
    </Dialog>
  );
}
