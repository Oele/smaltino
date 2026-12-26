import { t } from "./i18n";
import { ALL_CONVERSATIONS, KnownRooms, useScopedRooms } from "./known-rooms";
import { RoomLists, useChosenList, useListChips } from "./OwnLists";
import { RoomMenu } from "./RoomMenu";
import { APP_LINK, shareApp } from "./projectSite";
import { Ringing } from "./Ringing";
import { ContextMenu, type MenuPoint, menuPoint } from "./ContextMenu";
import { useEffect, useLayoutEffect, useMemo, useRef, useState, useCallback, type CSSProperties } from "react";
import { Call, type CallState } from "./call";
import { CallBar, type Calls, CallScreen, CallsContext } from "./CallBar";
import { rememberName } from "./core";
import type { AccountState, Client, LeftRoom, Person, PictureRules, PublicRoom, RoomList, RoomListFilter, RoomSummary, Security, SyncState, Verification, WatchedRooms } from "./core";
import { AccountLocked, AccountStateContext, LEAVING_ACCOUNT, SuspendedBanner, suspendedWords, useSuspended } from "./account";
import { Avatar } from "./Avatar";
import { MatrixLinks } from "./MessageText";
import { Button } from "./Button";
import { ConfirmDevice } from "./ConfirmDevice";
import { Dialog } from "./Dialog";
import { foldKeys, ShortcutsDialog, withMod } from "./Shortcuts";
import { MediaAskedList, NOT_KNOWN_YET, PictureRulesContext, PictureSettingOpener } from "./pictures";
import { showTheme } from "./appearance";
import { localpart } from "./format";
import { ListRow } from "./ListRow";
import { RailRoom, RoomRow, UnreadBadge } from "./RoomRow";
import { InvitationAnswers, InvitationReports } from "./Invitation";
import { SectionHeader } from "./SectionHeader";
import { NewChat, STARTING, type Starting } from "./NewChat";
import { announce, announceMissed, attending, notifyDecided, notifyNotNow, type NotifyState, notifyState, onAttention, onNotifyChange, ringsAgain, seen, takeMissed, takenElsewhere, turnOnNotifications } from "./notify";
import { onNotificationOpen, roomAsked, startWebPush, stopWebPush } from "./webPush";
import { followed, onOutsideLink, waitingLink } from "./outsideLink";
import { JoinFailedLater } from "./joins";
import { LinkedPerson } from "./LinkedPerson";
import { LinkJoining } from "./LinkJoining";
import { RoomView } from "./RoomView";
import { SearchPanel, type SearchState } from "./SearchPanel";
import { LeaveSpace } from "./LeaveSpace";
import { SpaceInfo } from "./SpaceInfo";
import { SpaceRoom } from "./SpaceRoom";
import { Toast, useToasts } from "./Toast";
import { showBadge } from "./badge";
import { partyOf, type PersonParty, PersonVerificationDialog, SecurityBanner, SettingsDialog, VerificationBanner } from "./Security";
import { leaveSettings, useSettings } from "./settingsPlace";
import { Icon, IconButton } from "./Icon";
import { Unfold } from "./Unfold";
import { Banner } from "./Banner";
import { EmptyState } from "./EmptyState";
import { ErrorText } from "./ErrorText";
import { TextInput } from "./TextInput";
import { LoadingBar, LoadingRows, LoadingView } from "./Loading";
import { duration, easing, lessMotion, useListMotion } from "./motion";
import { ConversationFilters } from "./ConversationFilters";
import { Chip, ChipSet } from "./Choices";
import { ONE_PANE, useNarrow } from "./pickerSize";
import { windowAtMost } from "./textSize";

/** Where the panes slide: at a phone's width, for those who have not asked for less motion. */
const slides = () => windowAtMost(ONE_PANE) && window.matchMedia("(prefers-reduced-motion: no-preference)").matches;
/** How long a pane takes to slide away, in milliseconds; the styles say the same. */
const SLIDE = 300;
/** How many placeholder rows stand in the room list while it comes: as many as fill it. */
const ROOMS_WAITING = 8;

// The list's width where the user chose one: no narrower than its rows can be read at,
// and never so wide that little is left of the conversation.
const LIST_WIDTH_KEY = "smaltino.list-width";
const LIST_NARROWEST = 224;
const listWidest = () => Math.max(LIST_NARROWEST, Math.min(640, Math.round(window.innerWidth * 0.6)));
function keptListWidth(): number | undefined {
  try {
    const kept = Number(localStorage.getItem(LIST_WIDTH_KEY));
    return kept >= LIST_NARROWEST ? Math.min(kept, listWidest()) : undefined;
  } catch {
    return undefined;
  }
}

/**
 * How the list stands beside the conversation, where both are in sight: whole, folded to a rail
 * of the rooms' pictures, or hidden, the conversation alone. Chosen from "List view" at the
 * list's top, or with Ctrl+\ (`foldKeys`), which goes from one to the next; "Show the list" brings back
 * the last of the first two. Both kept in this browser. One pane at a time (a device's width) is
 * as it always was, whatever was chosen. As Android's and iOS's.
 */
type ListFold = "full" | "compact" | "hidden";
type ShownFold = Exclude<ListFold, "hidden">;
const FOLDS: ListFold[] = ["full", "compact", "hidden"];
const SHOWN_FOLDS: ShownFold[] = ["full", "compact"];
const LIST_FOLD_KEY = "smaltino.list-fold";
const LIST_SHOWN_KEY = "smaltino.list-shown";
/** One of `among` as kept under `key` in this browser, or `otherwise`. */
function keptChoice<T extends string>(key: string, among: readonly T[], otherwise: T): T {
  try {
    const kept = localStorage.getItem(key);
    return among.find((one) => one === kept) ?? otherwise;
  } catch {
    return otherwise;
  }
}

/** When the rooms left are asked for again after the room list changed (see `left`). */
const LEFT_ASKED_AGAIN_MS = [1500, 5000];

export function Chat({
  client,
  fresh,
  onSignOut,
  onSignedOut,
  onSignInAgain,
}: {
  client: Client;
  /** A device that has just signed in, not one that was signed in here before. */
  fresh: boolean;
  onSignOut: () => void;
  /** The server has ended this device's session, from another device for instance. */
  onSignedOut: () => void;
  /** The server ended the session but kept the device: the user is to sign in again as it. */
  onSignInAgain: () => void;
}) {
  const [sync, setSync] = useState<SyncState>({ state: "idle" });
  const [account, setAccount] = useState<AccountState>({ state: "usable" });
  const [security, setSecurity] = useState<Security>();
  const [verification, setVerification] = useState<Verification>({ stage: "idle" });
  // The person a verification is with, if it is not between two devices of the account.
  const [person, setPerson] = useState<PersonParty>();
  // Whether the device is still to be confirmed: a step of signing in, before any conversation.
  const [confirming, setConfirming] = useState(fresh);
  // The room of a call answered during that step: it goes past the step, and into the call.
  const [answered, setAnswered] = useState<string>();
  useEffect(() => {
    const stop = [
      client.onSyncState(setSync),
      client.onAccountState(setAccount),
      client.onSecurity(setSecurity),
      client.onVerification((next) => {
        setVerification(next);
        const party = partyOf(next);
        if (party) setPerson(party.person);
        else if (next.stage === "idle") setPerson(undefined);
      }),
    ];
    // In development builds and those built for the tests only: a browser that a test gave a
    // camera (see `Comparison`).
    if ((import.meta.env.DEV || import.meta.env.VITE_SMALTINO_VERSION === "test-built") && "smaltinoHasCamera" in window) void client.setScansCodes(true);
    void client.startSync();
    return () => stop.forEach((s) => s());
  }, [client]);

  const openKey = openRoomKey(client);
  const forgetOpenRoom = () => {
    try {
      localStorage.removeItem(openKey);
    } catch {
      // Nothing was kept, then.
    }
  };
  const signOut = () => {
    forgetOpenRoom();
    onSignOut();
  };

  const signedOut = sync.state === "signed_out";
  const signInAgain = sync.state === "sign_in_again";
  useEffect(() => {
    if (signedOut) {
      forgetOpenRoom();
      onSignedOut();
    } else if (signInAgain) {
      onSignInAgain();
    }
    // Once: the page is loaded again from there.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [signedOut, signInAgain]);

  if (confirming) {
    return (
      <AccountStateContext.Provider value={account}>
        {account.state === "locked" ? (
          <AccountLocked reason={account.reason} onSignOut={signOut} />
        ) : (
          <ConfirmDevice
            client={client}
            security={security}
            // (Someone else who asks to verify is answered from the conversations, after this.)
            verification={person ? { stage: "idle" } : verification}
            onDone={() => setConfirming(false)}
            onSignOut={signOut}
          />
        )}
        {account.state !== "locked" && (
          <Ringing
            client={client}
            onAnswer={(roomId) => {
              setAnswered(roomId);
              setConfirming(false);
            }}
          />
        )}
      </AccountStateContext.Provider>
    );
  }
  return (
    <Conversations
      client={client}
      sync={sync}
      account={account}
      security={security}
      verification={verification}
      person={person}
      answered={answered}
      onSignOut={signOut}
    />
  );
}

/** Where the conversation that was open last is kept in this browser, for each account. */
const openRoomKey = (client: Client) => `smaltino.open-room.${client.userId}`;

/** The conversations and their list, once this device has been through its sign-in. */
function Conversations({
  client,
  sync,
  account,
  security,
  verification,
  person,
  answered,
  onSignOut,
}: {
  client: Client;
  sync: SyncState;
  account: AccountState;
  security?: Security;
  verification: Verification;
  person?: PersonParty;
  /** The room of a call that was answered before the conversations showed. */
  answered?: string;
  onSignOut: () => void;
}) {
  const [list, setList] = useState<RoomList>();
  const rooms = list?.rooms;
  const baseWatch = useRef<WatchedRooms>(undefined);
  const [search, setSearch] = useState<SearchState>();
  const finding = search?.tab === "chats" ? search.text : "";
  const [filters, setFilters] = useState<RoomListFilter[]>(ALL_CONVERSATIONS);
  const narrowed = finding.trim() !== "";
  // The one call this page can be in, kept here so that it goes on whatever is looked at.
  const [callState, setCallState] = useState<CallState>();
  // Whether the call has the whole page: from when it is started or answered, until the
  // way back to the conversation is taken.
  const [callScreen, setCallScreen] = useState(false);
  const call = useRef<Call>(undefined);
  const calls = useMemo<Calls>(
    () => ({
      state: callState,
      join: (room, person) => {
        if (account.state !== "usable" || room.membership !== "joined") return false;
        if (person && ((call.current && !call.current.over) || room.call_partner !== person.userId)) return false;
        // Answered or joined: the calls missed there are answered for too.
        void takeMissed(room.id);
        // One call at a time: joining another leaves the one before.
        call.current?.leave();
        const begun = new Call(client, room.id, room.is_encrypted, (state) => {
          if (call.current === begun) setCallState(state);
        });
        call.current = begun;
        setCallScreen(true);
        void begun.start(person);
        return true;
      },
      mute: (muted) => void call.current?.mute(muted),
      film: (on) => void call.current?.film(on),
      share: (on) => void call.current?.share(on),
      gesture: (what) => void call.current?.gesture(what),
      listen: (on) => call.current?.listen(on),
      leave: () => call.current?.leave(),
      dismiss: () => {
        call.current = undefined;
        setCallState(undefined);
        setCallScreen(false);
      },
      screen: callScreen && callState !== undefined,
      showScreen: setCallScreen,
    }),
    [client, callState, callScreen, account.state],
  );
  // A call that ended as asked needs no word left standing; one that broke off does.
  useEffect(() => {
    if (callState?.over && !callState.problem) calls.dismiss();
  }, [callState, calls]);
  // The page going away leaves the call: said to the others at once, not found out later.
  useEffect(() => {
    const leave = () => call.current?.leave();
    window.addEventListener("pagehide", leave);
    return () => {
      window.removeEventListener("pagehide", leave);
      leave();
    };
  }, []);
  // Spaces are groups of rooms, not conversations: they are not in the list themselves.
  // One of them can be chosen above it, and the list then holds its rooms only; those of
  // its rooms the user is not in yet are offered under the list, to join.
  const spaces = (rooms ?? []).filter((r) => r.is_space && r.membership === "joined");
  const [space, setSpace] = useState<string>();
  // The space ID identifies which hierarchy we have received.
  const [inSpace, setInSpace] = useState<{ space: string; rooms: PublicRoom[] }>();
  const [spaceProblem, setSpaceProblem] = useState<string>();
  // Whether that is why the space's rooms could not be had (and not a room of it joined); and
  // whether they are asked for again after that ("Try again", which bumps `spaceAsked`).
  const [spaceFailed, setSpaceFailed] = useState(false);
  const [spaceAsked, setSpaceAsked] = useState(0);
  const [askingAgain, setAskingAgain] = useState(false);
  // How the user wants pictures, kept with the account: known to every screen.
  const [pictureRules, setPictureRules] = useState<PictureRules>(NOT_KNOWN_YET);
  useEffect(() => client.onPictureRules(setPictureRules), [client]);
  // The theme is the account's: shown as it is kept, and as it changes on another device.
  useEffect(() => client.onThemeChoice(showTheme), [client]);
  // The rooms the user has left, asked again as the rooms in the list change; and whether they
  // are shown.
  const [left, setLeft] = useState<LeftRoom[]>([]);
  const [showingLeft, setShowingLeft] = useState(false);
  // Which rooms the list holds, and how the user stands in each: what changes as a room is left
  // (it goes from the list), joined again (it comes back) or more of the list is shown. Not
  // their order, names, counts or latest messages, which change with every message anywhere:
  // asked at each of those, the rooms left were asked for all the time in a tab where much
  // was said.
  const standings = useMemo(
    () =>
      rooms
        ?.map((r) => `${r.id} ${r.membership}`)
        .sort()
        .join("\n"),
    [rooms],
  );
  useEffect(() => {
    let current = true;
    let latest = 0;
    const ask = () => {
      const mine = ++latest;
      client.leftRooms().then(
        // (The same rooms as before are no change.)
        (now) => current && mine === latest && setLeft((was) => (JSON.stringify(was) === JSON.stringify(now) ? was : now)),
        () => undefined,
      );
    };
    ask();
    // The list can change before the room counts as left here: sync can tell of a leave
    // before the leave's own answer is in, or bring the room once more as it was. Asked again
    // after a moment, and after a longer one, so that the rooms left are not missing until
    // the list next changes.
    const later = LEFT_ASKED_AGAIN_MS.map((ms) => setTimeout(ask, ms));
    return () => {
      current = false;
      later.forEach(clearTimeout);
    };
    // (And as their list is opened: what this device knows of a room left beyond the part of
    // the list shown so far.)
  }, [client, standings, showingLeft]);
  const joinedCount = (rooms ?? []).filter((r) => r.membership === "joined").length;
  // Bumped when a room was made here: the list has it before the space it was made in says
  // that it holds it.
  const [made, setMade] = useState(0);
  useEffect(() => {
    setSpaceProblem(undefined);
    setSpaceFailed(false);
    if (!space) {
      setInSpace(undefined);
      setAskingAgain(false);
      return;
    }
    let current = true;
    client.spaceRooms(space).then(
      (found) => {
        if (!current) return;
        setInSpace({ space, rooms: found });
        setAskingAgain(false);
      },
      (e) => {
        if (!current) return;
        setSpaceProblem(e instanceof Error ? e.message : String(e));
        setSpaceFailed(true);
        // (Which of the list's rooms are the space's is not known: none, with what went
        // wrong in their place. Those known of it before stay, where it was asked again.)
        setInSpace((now) => (now?.space === space ? now : { space, rooms: [] }));
        setAskingAgain(false);
      },
    );
    return () => {
      current = false;
    };
    // Asked again when a room was joined or left: what is offered to join follows.
  }, [client, space, joinedCount, made, spaceAsked]);
  // The space looked at closely (SpaceInfo.tsx), and the one that is asked about whether to
  // leave it (LeaveSpace.tsx); both over the list.
  const [spaceInfo, setSpaceInfo] = useState<string>();
  const [leavingSpace, setLeavingSpace] = useState<{ id: string; name: string }>();
  const infoOf = spaces.find((s) => s.id === spaceInfo);
  // A space that was left is no longer chosen.
  useEffect(() => {
    if (space && rooms && !rooms.some((r) => r.id === space)) setSpace(undefined);
  }, [space, rooms]);
  // Until its own hierarchy arrives, another space's rooms must stay out of this scope.
  const askingSpace = !!space && (inSpace?.space !== space || askingAgain);
  const spaceIds = useMemo(() => !space ? undefined : inSpace?.space === space ? inSpace.rooms.map((r) => r.id) : [], [space, inSpace]);
  // Name search is global. The background subscription keeps the space picker, tab badge
  // and open conversation up to date while the visible list is filtered.
  const [query, setQuery] = useState("");
  useEffect(() => {
    const timer = setTimeout(() => setQuery(finding.trim()), 150);
    return () => clearTimeout(timer);
  }, [finding]);
  const searching = search?.everywhere && search.tab === "chats";
  const viewFilters = searching ? ALL_CONVERSATIONS : filters;
  const unfiltered = viewFilters.length === 0;
  // One of the user's own lists, chosen beside the filters: its conversations, whatever space is chosen.
  const chosenList = useChosenList(client);
  const ownList = chosenList.list;
  const scope = searching ? undefined : chosenList.ids ?? spaceIds;
  // The space whose rooms the list holds: none while a list of the user's own is shown.
  const shownSpace = ownList ? undefined : space;
  const showSpace = (id: string | undefined) => {
    chosenList.choose(undefined);
    setSpace(id);
  };
  const showAll = () => {
    setFilters(ALL_CONVERSATIONS);
    chosenList.choose(undefined);
  };
  const nameQuery = searching ? query : "";
  const { list: visible, watch } = useScopedRooms(client, true, viewFilters, scope, nameQuery, searching ? undefined : chosenList.key);
  const sections = unfiltered || viewFilters.includes("invitations") ? ONE_LIST : MATCHES;
  const inList = visible?.rooms;
  // Paging All also discovers older spaces in the background room inventory.
  const moreBase = unfiltered && !scope && !nameQuery && list?.has_more;
  const showMore = () => {
    if (visible?.has_more) watch.current?.showMore();
    if (moreBase) baseWatch.current?.showMore();
  };
  // The space's rooms to join. (Not one that the list has as joined by now: the space is asked
  // again for that, which takes a moment, and it would stand in both.)
  const more = useMemo(() => {
    if (searching || filters.length > 0 || !shownSpace || inSpace?.space !== shownSpace) return [];
    const joined = new Set([...(rooms ?? []), ...(inList ?? [])].filter((r) => r.membership === "joined").map((r) => r.id));
    return inSpace.rooms.filter((r) => !r.joined && !joined.has(r.id));
  }, [searching, filters, shownSpace, inSpace, rooms, inList]);
  // The rows of the list, and its headings, go to their new places as rooms move up with
  // something new, come, go, or are found by name (motion.ts), as on Android.
  const roomsNav = useRef<HTMLElement>(null);
  useListMotion(roomsNav);
  // The sections that are folded away under their headings, kept in this browser; but for the
  // invitations, which stand open until the user folds them and again once a new one comes: the
  // core says so (invites.rs).
  const [folded, setFolded] = useState<string[]>(() => {
    try {
      const kept: unknown = JSON.parse(localStorage.getItem(FOLDED_KEY) ?? '["Low priority"]');
      return Array.isArray(kept) ? kept.filter((t): t is string => typeof t === "string") : [];
    } catch {
      return [];
    }
  });
  function fold(title: string, closed: boolean) {
    if (title === INVITES) {
      // (Where it cannot be kept it holds as long as the core runs.)
      client.foldInvitations(!closed).catch((e) => console.warn("the invitations' fold was not kept", e));
      return;
    }
    const now = folded.includes(title) ? folded.filter((t) => t !== title) : [...folded, title];
    setFolded(now);
    try {
      localStorage.setItem(FOLDED_KEY, JSON.stringify(now));
    } catch {
      // Without storage the choice lasts as long as the page.
    }
  }
  const catchingUp = useCatchingUp(client);
  // The open conversation is remembered, per account, so that a reload comes back to it.
  const openKey = openRoomKey(client);
  // A click on a notification that opened the page leads to its room.
  const [selected, setSelected] = useState<string | undefined>(() => roomAsked ?? remembered(openKey));
  // A call answered before the conversations showed: joined, once, as soon as its room is known.
  const toJoin = useRef(answered);
  useEffect(() => {
    const room = toJoin.current === undefined ? undefined : rooms?.find((r) => r.id === toJoin.current);
    if (!room) return;
    toJoin.current = undefined;
    calls.join(room);
    setSelected(room.id);
  }, [rooms, calls]);
  /** Opens the search from the room list, across all conversations: as it was left, or anew on its Chats. */
  const searchAll = () => setSearch((now) => (now?.everywhere ? now : { everywhere: true, roomId: selected ?? "", text: "", tab: "chats" }));
  // The keys that work everywhere (Shortcuts.tsx): finding a conversation, the one above or
  // below in the list (unread ones only with Shift), and the list of keys.
  const [showingKeys, setShowingKeys] = useState(false);
  const keyState = useRef({ selected, inList, sections });
  keyState.current = { selected, inList, sections };
  // The next way for the list to stand (Ctrl+\, `foldKeys`): set once the list's fold is known, below.
  const nextFold = useRef<() => void>(undefined);
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.defaultPrevented) return;
      if (withMod(event, "k")) {
        event.preventDefault();
        searchAll();
        return;
      }
      if (withMod(event, "/")) {
        event.preventDefault();
        setShowingKeys(true);
        return;
      }
      // (Not under a dialog, which may stand in the list: it would be hidden with it.)
      if (foldKeys(event) && nextFold.current && !document.querySelector("dialog[open]")) {
        event.preventDefault();
        nextFold.current();
        return;
      }
      if (event.altKey && !event.ctrlKey && !event.metaKey && (event.key === "ArrowUp" || event.key === "ArrowDown")) {
        const { selected: now, inList: shown, sections: groups } = keyState.current;
        // In the order the list shows them.
        const order = groups.flatMap(({ holds }) => (shown ?? []).filter(holds));
        const candidates = event.shiftKey ? order.filter((r) => r.id === now || r.unread_messages > 0 || r.unread_notifications > 0 || r.marked_unread || r.membership === "invited") : order;
        if (candidates.length === 0) return;
        event.preventDefault();
        const at = candidates.findIndex((r) => r.id === now);
        const step = event.key === "ArrowDown" ? 1 : -1;
        const next = at < 0 ? (step > 0 ? 0 : candidates.length - 1) : (at + step + candidates.length) % candidates.length;
        const target = candidates[next];
        if (target && target.id !== now) setSelected(target.id);
      }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  /**
   * Opens a conversation from its row. The row of the one that is open beside the list opens it
   * once more: marked as unread meanwhile (from its row's menu), it is read now, and the mark
   * goes. (The conversation itself leaves a mark be that was set while it was open.)
   */
  const openRow = (room: RoomSummary) => {
    if (room.id === selected && room.marked_unread) client.markRoomUnread(room.id, false).catch(() => {});
    setSelected(room.id);
  };
  /** Opens a conversation found among the Chats: the search has done its work. */
  const openChat = (roomId: string) => {
    setSearch(undefined);
    setSelected(roomId);
  };
  // A found message in another room than the one the search was looked at in: where to go
  // once that room is open.
  const [found, setFound] = useState<{ roomId: string; eventId: string }>();
  // A room that a link led to and the user is not in: asked about before it is joined.
  const [joining, setJoining] = useState<{ address: string; eventId?: string }>();
  // A join that failed after what asked for it was closed is said over whatever is shown now.
  const overAll = useToasts();
  const listChips = useListChips(client, chosenList, overAll.say);
  // The conversation whose lists are asked about, from its menu. (Not its row's to keep: taken
  // out of the list that is shown, its row goes, and what was asked stays.)
  const [listing, setListing] = useState<RoomSummary>();
  // Someone a link leads to, outside a conversation of theirs (LinkedPerson.tsx); and a
  // link from outside that leads nowhere in Matrix, which is said.
  const [linkedPerson, setLinkedPerson] = useState<string>();
  const [nowhere, setNowhere] = useState(false);
  // A link to a room or a message leads there, in this window; to a person, to who they are.
  // Anything else, or a link nothing can be told about, is a link like any other; except one
  // that came from outside (`fromOutside`, below), or a `matrix:` one, which the browser
  // could only hand back to this app: those are said to lead nowhere.
  const follow = useCallback(
    (href: string, fromOutside = false) => {
      const outside = () =>
        fromOutside || href.startsWith("matrix:") ? setNowhere(true) : window.open(href, "_blank", "noopener,noreferrer");
      client.linkTarget(href).then((target) => {
        if (target?.room_id && target.joined) {
          if (target.event_id) setFound({ roomId: target.room_id, eventId: target.event_id });
          setSelected(target.room_id);
        } else if (target?.address) {
          setJoining({ address: target.address, eventId: target.event_id ?? undefined });
        } else if (target?.user_id) {
          setLinkedPerson(target.user_id);
        } else {
          outside();
        }
      }, outside);
    },
    [client],
  );
  useEffect(() => {
    // Gone to once; coming back to that room later is not a find.
    if (found && selected !== found.roomId) setFound(undefined);
  }, [selected]);
  // What the "+" under the list offers, while its menu is open; and what was chosen from it.
  const [newMenu, setNewMenu] = useState<MenuPoint>();
  const [starting, setStarting] = useState<Starting>();
  const invite = useRef<AbortController>(undefined);
  const dismissInviteCopy = useRef<() => void>(undefined);
  const [manualLink, setManualLink] = useState<HTMLElement>();
  useLayoutEffect(() => {
    const clear = () => {
      invite.current?.abort();
      setManualLink(undefined);
      setNewMenu(undefined);
    };
    clear();
    window.addEventListener(LEAVING_ACCOUNT, clear);
    window.addEventListener("pagehide", clear);
    return () => {
      invite.current?.abort();
      window.removeEventListener(LEAVING_ACCOUNT, clear);
      window.removeEventListener("pagehide", clear);
    };
  }, [client, account.state]);
  async function inviteToApp() {
    const from = newMenu?.from;
    if (!from || account.state !== "usable") return;
    dismissInviteCopy.current?.();
    dismissInviteCopy.current = undefined;
    from.focus({ preventScroll: true });
    const request = new AbortController();
    invite.current = request;
    const result = await shareApp(request.signal);
    if (request.signal.aborted) return;
    invite.current = undefined;
    if (result === "copied") dismissInviteCopy.current = overAll.say(t("Link copied."));
    if (result === "failed") setManualLink(from);
  }
  // The settings, and where in them (the page's address says it: settingsPlace.ts). Left in the
  // middle of a verification of another device, that is called off.
  const leftSettings = () => {
    setAnswering(false);
    if (!person && verification.stage !== "idle") void client.endVerification();
  };
  const { place: settings, open: openSettings, toList: toSettingsList, close: closeSettings } = useSettings(leftSettings);
  // At when pictures show, from the offer of that choice by a picture that waits (MediaOffer.tsx).
  const openPictureSetting = useCallback(() => openSettings({ page: "conversations", sought: "pictures" }), [openSettings]);
  // A link the page was opened with (or given since, in its address): a room, a message or a
  // person, from another site or app (outsideLink.ts). Followed here, once, also where a
  // sign-in came between; whatever lay over the conversations gives way to it. (A room the
  // user is in that has not come yet, so soon after signing in, the core finds all the same.)
  useEffect(() => {
    const take = () => {
      const link = waitingLink();
      if (!link) return;
      followed();
      setSearch(undefined);
      setStarting(undefined);
      closeSettings();
      follow(link, true);
    };
    take();
    return onOutsideLink(take);
    // (The states set are React's own, the same from one drawing to the next.)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [follow]);
  const [verifyingPerson, setVerifyingPerson] = useState(false);
  // Whether the settings were opened to answer another device's request: they go with it.
  const [answering, setAnswering] = useState(false);
  // The account's own picture, for the top left corner. Looked up again when the settings
  // close, where it may just have been changed.
  const [me, setMe] = useState<Person>();
  // Counted up when a command in a conversation may have changed it ("/nick").
  const [renamed, setRenamed] = useState(0);
  const inSettings = settings !== undefined;
  useEffect(() => {
    if (inSettings) return;
    let current = true;
    client.profile().then(
      (own) => {
        if (!current) return;
        setMe(own);
        // For the list of accounts, where this one is not on screen.
        rememberName(client.userId, own.display_name ?? undefined);
      },
      () => {
        // The initial stands in until the next look.
      },
    );
    return () => {
      current = false;
    };
  }, [client, inSettings, renamed]);

  useEffect(() => {
    const follow = takenElsewhere(() => onScreen.current);
    const watching = client.watchRooms((list) => {
      setList(list);
      follow(list);
    });
    baseWatch.current = watching;
    return watching.stop;
  }, [client]);

  // Asking someone opens the dialog for it; a request from someone is announced in the
  // sidebar first, so that nothing pops up on its own.
  useEffect(() => {
    if (verification.stage === "waiting" && !verification.is_self) setVerifyingPerson(true);
    if (verification.stage === "idle") {
      setVerifyingPerson(false);
      if (answering) {
        setAnswering(false);
        closeSettings();
      }
    }
  }, [verification, answering, closeSettings]);

  useEffect(() => {
    try {
      if (selected) localStorage.setItem(openKey, selected);
      else localStorage.removeItem(openKey);
    } catch {
      // Without storage a reload starts at the list, as it always did.
    }
  }, [openKey, selected]);

  // What arrives is announced by the desktop, if the user asked for that: while they are
  // elsewhere, and while they look at the page, for every room but the one on screen, as in
  // Element X. A click on it leads to the room.
  const onScreen = useRef(selected);
  onScreen.current = selected;
  useEffect(
    () =>
      client.onAnnouncement(
        (announcement) => void announce(client, announcement, onScreen.current, () => setSelected(announcement.room_id)),
      ),
    [client],
  );
  // A call that rang here unanswered is said so, as on Android.
  useEffect(() => client.onMissedCall((ring) => void announceMissed(client, ring, () => setSelected(ring.room_id))), [client]);
  // Unless they were gone for a moment only, and ring again.
  useEffect(
    () =>
      client.onRings((rings) => {
        for (const ring of rings) if (ring.goes_on_from) void ringsAgain(client, ring, () => setSelected(ring.room_id));
      }),
    [client],
  );
  // The room on screen: the calls missed there are answered for, when it is opened and when
  // the user comes back to the page with it open, as on Android; and what was announced of it
  // is seen.
  useEffect(() => {
    if (!selected) return;
    void takeMissed(selected);
    if (attending()) void seen(selected);
    return onAttention(() => {
      if (!attending()) return;
      void takeMissed(selected);
      void seen(selected);
    });
  }, [selected]);
  // While notifications are on, the homeserver wakes this browser with no tab open too (Web
  // Push, where this build has a push gateway); turned off, no longer. A click on a
  // notification shown through the service worker comes back here.
  useEffect(() => {
    const follow = () =>
      void (notifyState() === "on" ? startWebPush(client) : stopWebPush(client)).catch((e: unknown) => console.warn("Web Push:", e));
    follow();
    return onNotifyChange(follow);
  }, [client]);
  useEffect(() => onNotificationOpen(setSelected), []);

  // The unfiltered subscription supplies the tab badge.
  const [waiting, setWaiting] = useState(0);
  useEffect(() => {
    if (!rooms) return;
    setWaiting(rooms.reduce((sum, r) => sum + (r.membership === "invited" ? 1 : r.unread_notifications), 0));
  }, [rooms]);
  useEffect(() => {
    document.title = waiting > 0 ? `(${waiting > 99 ? "99+" : waiting}) Smaltino` : "Smaltino";
    void showBadge(waiting);
  }, [waiting]);
  // Plain again once the rooms are gone (signed out): not between one count and the next, which
  // had the tab's icons written twice for each.
  useEffect(
    () => () => {
      document.title = "Smaltino";
      void showBadge(0);
    },
    [],
  );

  // A deep link, search result, or filtered list can open a room beyond the first
  // page. Keep observing it by ID when the global list does not contain it.
  const listed = rooms?.find((r) => r.id === selected);
  const selectedIds = useMemo(() => selected ? [selected] : undefined, [selected]);
  const selectedRoom = useScopedRooms(client, !!selected && !listed, ALL_CONVERSATIONS, selectedIds);
  const offPage = selectedRoom.list?.rooms.find((r) => r.id === selected);
  const open = listed ?? offPage ?? inList?.find((r) => r.id === selected);
  // What the room on screen knows of the rooms: also itself, where it is not on that page (the
  // viewer and the choice of where to forward look there whether one is still in it). Only as
  // the server's list has it now, not a search result or the room that slides away.
  const known = useMemo(() => {
    const listed = rooms ?? [];
    return offPage?.membership === "joined" ? [...listed, offPage] : listed;
  }, [rooms, offPage]);
  // On a phone the conversation slides away when it is left (see the styles): for as long
  // as that takes it is still drawn, as it was, which is why this is worked out here and
  // not a moment later.
  const lastOpen = useRef<RoomSummary>(undefined);
  if (open) lastOpen.current = open;
  const [gone, setGone] = useState<string>();
  useEffect(() => {
    if (open) return setGone(undefined);
    const left = lastOpen.current?.id;
    const timer = setTimeout(() => setGone(left), SLIDE);
    return () => clearTimeout(timer);
  }, [open]);
  const leaving =
    !selected && !search?.everywhere && lastOpen.current?.id !== gone && slides()
      ? lastOpen.current
      : undefined;
  const room = open ?? leaving;

  // The conversation a reload came back to is not waited for forever: it may have been left
  // from another device, or be further down than the list goes. On a phone the pane that
  // says "Opening…" has no way back, so after a while the list takes its place.
  const returningTo = useRef(selected);
  const loaded = rooms !== undefined;
  useEffect(() => {
    if (!returningTo.current || selected !== returningTo.current) return;
    if (open) {
      returningTo.current = undefined;
      return;
    }
    if (!loaded) return;
    const timer = setTimeout(() => setSelected(undefined), 15_000);
    return () => clearTimeout(timer);
  }, [selected, open, loaded]);

  const callRoom = callState && (open?.id === callState.roomId ? open : rooms?.find((r) => r.id === callState.roomId));
  // How wide the list is, where the user has moved its edge: kept in this browser.
  const [listWidth, setListWidth] = useState<number | undefined>(keptListWidth);
  const widen = (to: number | undefined) => {
    const width = to === undefined ? undefined : Math.round(Math.max(LIST_NARROWEST, Math.min(to, listWidest())));
    setListWidth(width);
    try {
      if (width === undefined) localStorage.removeItem(LIST_WIDTH_KEY);
      else localStorage.setItem(LIST_WIDTH_KEY, String(width));
    } catch {
      // Not kept, then: it holds for this page.
    }
  };
  const sidebar = useRef<HTMLElement>(null);
  // How the list stands beside the conversation (`ListFold`); as it always was in one pane.
  const narrow = useNarrow();
  const [listFold, setListFold] = useState<ListFold>(() => keptChoice(LIST_FOLD_KEY, FOLDS, "full"));
  const [lastShown, setLastShown] = useState<ShownFold>(() => keptChoice(LIST_SHOWN_KEY, SHOWN_FOLDS, "full"));
  const folding: ListFold = narrow ? "full" : listFold;
  const railed = folding === "compact";
  const chat = useRef<HTMLDivElement>(null);
  // How wide the list was as another way was chosen, for its move to the new width; and where
  // the focus goes once that is drawn, where what had it has gone ("show": the way to bring the
  // list back, as it was hidden from itself; "list": "List view", as it comes back).
  const foldFrom = useRef<number>(undefined);
  const focusAfterFold = useRef<"show" | "list">(undefined);
  const chooseFold = (to: ListFold) => {
    if (to === listFold) return;
    if (!lessMotion()) foldFrom.current = sidebar.current?.getBoundingClientRect().width;
    focusAfterFold.current = to === "hidden" && document.activeElement?.closest(".sidebar, [role='menu']") ? "show" : undefined;
    setListFold(to);
    if (to !== "hidden") setLastShown(to);
    try {
      localStorage.setItem(LIST_FOLD_KEY, to);
      if (to !== "hidden") localStorage.setItem(LIST_SHOWN_KEY, to);
    } catch {
      // Not kept, then: it holds for this page.
    }
  };
  const showList = () => {
    chooseFold(lastShown);
    focusAfterFold.current = "list";
  };
  nextFold.current = narrow ? undefined : () => chooseFold(FOLDS[(FOLDS.indexOf(listFold) + 1) % FOLDS.length] ?? "full");
  // The list's place opens or closes to its new width in the design system's time for what
  // comes and goes in a screen (tokens.css, motion.ts), the conversation beside it following;
  // the list fades out as it goes and in as it comes. At once where less motion is asked for.
  // (The conversation's reader at its end stays there as its width changes: RoomView.tsx.)
  useLayoutEffect(() => {
    const from = foldFrom.current;
    const wants = focusAfterFold.current;
    foldFrom.current = undefined;
    focusAfterFold.current = undefined;
    if (wants === "show") chat.current?.querySelector<HTMLElement>(".show-list")?.focus();
    else if (wants === "list") sidebar.current?.querySelector<HTMLElement>(".list-view")?.focus();
    const grid = chat.current;
    const side = sidebar.current;
    if (from === undefined || !grid || !side) return;
    const to = side.getBoundingClientRect().width;
    if (Math.abs(from - to) < 1) return;
    const timing = { duration: duration("medium"), easing: easing("standard") };
    grid.animate([{ gridTemplateColumns: `${from}px minmax(0, 1fr)` }, { gridTemplateColumns: `${to}px minmax(0, 1fr)` }], timing);
    side.animate(to < 1 ? [{ visibility: "visible", opacity: 1 }, { visibility: "visible", opacity: 0 }] : [{ opacity: 0 }, { opacity: 1 }], timing);
  }, [folding]);
  // Where the list is hidden: the way to bring it back, first in the conversation's bar, or in
  // the corner of what stands in its place.
  const showButton = folding === "hidden" ? <IconButton icon="panel" label={t("Show the list")} className="show-list" onClick={showList} /> : undefined;
  // What the list says over itself about the account: someone who asks to verify, what its
  // safety asks for (to verify this device, to set up recovery), and the offer of
  // notifications. Over the list while it is whole; over what stands beside it while it is
  // compact or hidden (`paneNotices`); never over both. As Android's ListNotices.
  const verificationNotice = (
    <VerificationBanner
      verification={verification}
      verified={security?.device === "verified"}
      onOpen={() => {
        if (person) return setVerifyingPerson(true);
        setAnswering(true);
        openSettings({ page: "security" });
      }}
    />
  );
  const accountNotices = (
    <>
      {verificationNotice}
      {security && (
        <SecurityBanner
          security={security}
          onOpen={(page) => openSettings({ page })}
        />
      )}
      <NotifyBanner />
    </>
  );
  // Over what stands beside the list (the conversation `here`, or in its place the search or
  // nothing open: `.room-notices`): whether the server is reached and a call elsewhere; and
  // while the list is compact or hidden, what it says over itself about the account too. In a
  // narrow window, where the list is out of sight, of that only who asks to verify: they wait.
  // (Until 2026-12-22, over a conversation only: nothing was said beside the rail or the
  // hidden list where none was open.)
  const paneNotices = (here: string | undefined) => (
    <>
      <SyncBanner sync={sync} catchingUp={catchingUp} />
      {callState && callState.roomId !== here && !calls.screen && (
        <CallBar ownId={client.userId} room={callRoom} elsewhere onOpen={() => setSelected(callState.roomId)} />
      )}
      {narrow ? verificationNotice : folding !== "full" && accountNotices}
    </>
  );
  // Locked by the server's admin: nothing else works, and nothing else is shown.
  if (account.state === "locked") {
    return <AccountLocked reason={account.reason} onSignOut={onSignOut} />;
  }
  return (
    <AccountStateContext.Provider value={account}>
    <PictureRulesContext.Provider value={pictureRules}>
    {/* Others' pictures and videos asked for one by one: one list for the account (pictures.ts). */}
    <MediaAskedList>
    <PictureSettingOpener.Provider value={openPictureSetting}>
    <CallsContext.Provider value={calls}>
    <JoinFailedLater.Provider value={overAll.say}>
    <InvitationReports key={client.userId} list={list}>
    <div
      ref={chat}
      className="chat"
      data-pane={selected || search?.everywhere ? "room" : "list"}
      data-list={folding}
      style={listWidth === undefined ? undefined : ({ "--list-width": `${listWidth}px` } as CSSProperties)}
    >
      <CallScreen client={client} ownId={client.userId} room={callRoom} />
      {/* Being called: answered, the call is joined and its conversation opened. */}
      <Ringing
        client={client}
        onAnswer={(roomId) => {
          const room = rooms?.find((r) => r.id === roomId);
          if (room) calls.join(room);
          setSelected(roomId);
        }}
      />
      {/* The page's name, for whoever has it read to them: in view whichever pane is. */}
      <header className="sr-only">
        <h1>Smaltino</h1>
      </header>
      <aside className="sidebar" ref={sidebar}>
        {/* The edge between the list and the conversation: dragged, or moved with the arrow
            keys, it makes the list wider or narrower; a double click puts it back. */}
        <div
          className="list-edge"
          role="separator"
          aria-orientation="vertical"
          aria-label={t("Width of the list")}
          aria-valuemin={LIST_NARROWEST}
          aria-valuemax={listWidest()}
          aria-valuenow={Math.round(listWidth ?? sidebar.current?.getBoundingClientRect().width ?? LIST_NARROWEST)}
          tabIndex={0}
          onPointerDown={(e) => {
            if (e.button !== 0) return;
            e.preventDefault();
            const edge = e.currentTarget;
            edge.setPointerCapture(e.pointerId);
            const left = sidebar.current?.getBoundingClientRect().left ?? 0;
            const move = (moved: PointerEvent) => widen(moved.clientX - left);
            const done = () => {
              edge.removeEventListener("pointermove", move);
              edge.removeEventListener("pointerup", done);
              edge.removeEventListener("pointercancel", done);
            };
            edge.addEventListener("pointermove", move);
            edge.addEventListener("pointerup", done);
            edge.addEventListener("pointercancel", done);
          }}
          onDoubleClick={() => widen(undefined)}
          onKeyDown={(e) => {
            const now = listWidth ?? sidebar.current?.getBoundingClientRect().width ?? LIST_NARROWEST;
            const to = { ArrowLeft: now - 16, ArrowRight: now + 16, Home: LIST_NARROWEST, End: listWidest() }[e.key];
            if (to !== undefined) {
              e.preventDefault();
              widen(to);
            } else if (e.key === "Enter") {
              widen(undefined);
            }
          }}
        />
        <header>
          <button className="link me" title={t("Account")} onClick={() => openSettings()}>
            <Avatar client={client} id={client.userId} url={me?.avatar_url} name={me?.display_name ?? localpart(client.userId)} small />
            {/* The display name, as Element shows it; the ID's first part only without one. */}
            <span className="me-name">{me?.display_name ?? localpart(client.userId)}</span>
          </button>
          <span className="actions">
            {/* How the list stands beside the conversation, where it stands beside it. */}
            {!narrow && <ListView fold={folding} onChoose={chooseFold} />}
            {/* The way into the search, for conversations by name and for messages in all of
                them. (Signing out is the account's, at the foot of it, as on Android.) */}
            <IconButton icon="search" label={t("Search")} onClick={searchAll} />
          </span>
        </header>
        {/* Whether the server is reached, then a call going on elsewhere: in Android's order. */}
        <SyncBanner sync={sync} catchingUp={catchingUp} />
        {/* Suspended by the server's admin: said over the list for as long as it lasts. */}
        <Unfold>{account.state === "suspended" && <SuspendedBanner />}</Unfold>
        {/* A call that goes on in another conversation than the one that is open. */}
        {callState && callState.roomId !== selected && !calls.screen && (
          <CallBar ownId={client.userId} room={callRoom} elsewhere onOpen={() => setSelected(callState.roomId)} />
        )}
        {/* What it says about the account: over what stands beside it instead while it is
            compact or hidden (`paneNotices`), not over both. */}
        {folding === "full" && accountNotices}
        {/* The spaces the user is in: one of them narrows the list down to its rooms. Choice
            chips in one line that scrolls sideways. */}
        {spaces.length > 0 && (
          <div className="space-picker">
          <ChipSet className="spaces" label={t("Spaces")} scroll>
            <Chip kind="choice" chosen={!ownList && space === undefined} onClick={() => showSpace(undefined)}>
              {t("All spaces")}
            </Chip>
            {spaces.map((s) => (
              // (The one that is chosen: a second click shows it closely.)
              <Chip key={s.id} kind="choice" chosen={shownSpace === s.id} title={s.topic ?? undefined} onClick={() => (shownSpace === s.id ? setSpaceInfo(s.id) : showSpace(s.id))}>
                {s.name || t("Unnamed space")}
              </Chip>
            ))}
          </ChipSet>
          {shownSpace && <IconButton icon="info" label={t("Space info")} onClick={() => setSpaceInfo(shownSpace)} />}
          </div>
        )}
        {rooms !== undefined && !searching && (
          <ConversationFilters
            value={filters}
            onChange={setFilters}
            lists={listChips.chips}
            listMore={listChips.more}
            narrowed={filters.length > 0 || ownList !== undefined}
            onClear={showAll}
          />
        )}
        {/* While the hierarchy is pending, show its loading bar. */}
        {askingSpace && shownSpace && <LoadingBar words={t("Loading your conversations…")} after={askingAgain ? 0 : undefined} />}
        <nav aria-label={t("Rooms")} ref={roomsNav}>
          {/* Folded to a rail: the same rooms, in the same order, as pictures (RailRoom); and
              nothing else of what the list holds below, but the way to more of its rooms,
              as at the foot of the full list (without it the rail had only the first page). */}
          {railed && inList && (
            <ul className="rail" aria-label={t("Conversations")}>
              {sections.flatMap(({ holds }) => inList.filter(holds)).map((r) => (
                <li key={r.id} data-flip={`rail ${r.id}`}>
                  <RailRoom client={client} room={r} current={r.id === selected} onSelect={() => openRow(r)} />
                </li>
              ))}
            </ul>
          )}
          {railed && inList && (visible?.has_more || moreBase) && (
            <IconButton icon="down" label={t("Show more rooms")} className="rail-more" data-flip="rail more" onClick={showMore} />
          )}
          {/* While the list has not come, rows in its rows' shape (as many as fill it, at
              most eight); with nothing in it, a page of its own, or a line where a name is
              sought or a space is chosen (not before the space's rooms are known: what went
              wrong in their place where they could not be had). */}
          {railed ? null : inList === undefined ? (
            <LoadingRows count={ROOMS_WAITING} words={t("Loading your conversations…")} />
          ) : inList.length === 0 && !(shownSpace && (more.length > 0 || askingSpace || spaceFailed)) ? (
            !narrowed && !unfiltered ? (
              // A filter that leaves nothing: said so, with the way back to all of them (in the
              // space chosen, if one is), as Element X has it.
              <EmptyState size="page" icon="filter" text={t("No conversations match this filter.")} action={{ label: t("Show all"), onClick: () => (setFilters(ALL_CONVERSATIONS), listChips.toChosen()) }} />
            ) : ownList && !narrowed ? (
              <EmptyState size="page" icon="room" text={t("Nothing in this list yet.")} action={{ label: t("Choose conversations"), onClick: () => listChips.edit(ownList) }} />
            ) : narrowed || space ? (
              <EmptyState text={narrowed ? t("No room with that name.") : t("You are in none of this space's rooms yet.")} />
            ) : (
              <EmptyState size="page" icon="room" text={t("No conversations yet.")} />
            )
          ) : (
            sections.map(({ title, holds }) => {
              const shown = inList.filter(holds);
              // A section can be folded away under its heading, as in Element; not while
              // a room is being looked for by name, which is then nowhere to be seen.
              const plain = title === CONVERSATIONS;
              const foldable = !plain && unfiltered && !narrowed;
              const closed = foldable && (title === INVITES ? visible?.invitations_folded === true : folded.includes(title));
              const unread = shown.reduce((sum, r) => sum + (r.membership === "invited" ? 1 : r.unread_notifications || r.unread_messages), 0);
              return shown.length === 0 ? null : (
                // (An id holds no spaces: a label names its ids with spaces between.)
                <section key={title} aria-label={plain ? t("Conversations") : undefined} aria-labelledby={plain ? undefined : `rooms-${title.replace(/\s+/g, "-")}`}>
                  {/* Folded away, it says how many rooms it holds, "Rooms (4)", and how much in
                      them waits to be read in a badge at its end, under those of the rows. */}
                  {!plain && <SectionHeader
                    level={2}
                    id={`rooms-${title.replace(/\s+/g, "-")}`}
                    data-flip={`section ${title}`}
                    title={SECTION_NAMES[title] ?? title}
                    count={closed ? shown.length : undefined}
                    expanded={!closed}
                    onFold={foldable ? () => fold(title, closed) : undefined}
                    badge={closed && title !== INVITES && unread > 0 ? <UnreadBadge unread={unread} section /> : undefined}
                  />}
                  {!closed && (
                    <ul className="rooms">
                      {shown.map((r) => (
                        <RoomEntry
                          key={r.id}
                          client={client}
                          room={r}
                          current={r.id === selected}
                          onSelect={() => openRow(r)}
                          onSaid={overAll.say}
                          onLists={() => setListing(r)}
                          // A room left from the list while it is open is closed with it.
                          onLeft={() => setSelected((now) => (now === r.id ? undefined : now))}
                          // Accepted from its row: the conversation opened; a space chosen above
                          // the list instead, being no conversation (as on iOS).
                          onAccepted={() => (r.is_space ? showSpace(r.id) : setSelected(r.id))}
                        />
                      ))}
                    </ul>
                  )}
                </section>
              );
            })
          )}
          {/* (The space's rooms that could not be had are asked for again; a room of it that
              could not be joined is joined again by its own button.) */}
          {!railed && shownSpace && spaceProblem && (
            <ErrorText
              text={spaceProblem}
              assertive
              className="inset"
              onRetry={
                spaceFailed
                  ? () => {
                      setAskingAgain(true);
                      setSpaceAsked((n) => n + 1);
                    }
                  : undefined
              }
            />
          )}
          {!railed && more.length > 0 && !narrowed && (
            <section aria-labelledby="rooms-more">
              {/* (Not folded away: it is there only while a space is chosen, and short.) */}
              <SectionHeader level={2} id="rooms-more" data-flip="section more" title={t("More in this space")} />
              <ul aria-label={t("Rooms of this space to join")}>
                {more.map((r) => {
                  return (
                    <li key={r.id} data-flip={`more ${r.id}`}>
                      <SpaceRoom client={client} room={r} onJoined={setSelected} onFailed={setSpaceProblem} />
                    </li>
                  );
                })}
              </ul>
            </section>
          )}
          {!railed && (visible?.has_more || moreBase) && (
            <button type="button" className="link more" data-flip="show more" onClick={showMore}>
              {t("Show more rooms")}
            </button>
          )}
          {/* The rooms left, apart from the list, as Element keeps them: to join again or forget. */}
          {!railed && left.length > 0 && !narrowed && !space && !ownList && filters.length === 0 && (
            <button type="button" className="link more" data-flip="left" onClick={() => setShowingLeft(true)}>
              {t("Rooms you left ({n})", { n: left.length })}
            </button>
          )}
        </nav>
        {listChips.over}
        {infoOf && (
          // (A link in its topic is followed here too, out of the space's info.)
          <MatrixLinks.Provider
            value={(href) => {
              setSpaceInfo(undefined);
              follow(href);
            }}
          >
          <SpaceInfo
            key={`info ${infoOf.id}`}
            client={client}
            space={infoOf}
            spaces={spaces}
            onOpenRoom={(roomId) => {
              setSpaceInfo(undefined);
              setSelected(roomId);
            }}
            onLeave={(leaving) => setLeavingSpace({ id: leaving.id, name: leaving.name })}
            onChanged={() => setMade((n) => n + 1)}
            onClose={() => setSpaceInfo(undefined)}
          />
          </MatrixLinks.Provider>
        )}
        {leavingSpace && (
          <LeaveSpace
            key={`leave ${leavingSpace.id}`}
            client={client}
            space={leavingSpace}
            onLeft={(departure) => {
              setSelected((now) => (now && departure.left.includes(now) ? undefined : now));
              if (!departure.space_left) return;
              setSpace((now) => (now === leavingSpace.id ? undefined : now));
              setSpaceInfo((now) => (now === leavingSpace.id ? undefined : now));
              overAll.say(t("You left {name}.", { name: leavingSpace.name || t("Unnamed space") }));
            }}
            onClose={() => setLeavingSpace(undefined)}
          />
        )}
        {showingLeft && (
          <LeftRooms
            client={client}
            left={left}
            onJoined={(roomId) => {
              setShowingLeft(false);
              setSelected(roomId);
            }}
            onForgotten={(roomId) => setLeft((now) => now.filter((r) => r.room_id !== roomId))}
            onClose={() => setShowingLeft(false)}
          />
        )}
        {/* What can be started: a large "+" in the list's corner, as in Element X, with a menu of what it starts, above it. */}
        {/* (Not while the account is suspended: nothing new can be started then.) */}
        {account.state !== "suspended" && (
        <button
          type="button"
          className="fab"
          aria-label={t("New chat, room or space")}
          title={t("New chat, room or space")}
          aria-haspopup="menu"
          aria-expanded={newMenu !== undefined}
          onClick={(e) => {
            const box = e.currentTarget.getBoundingClientRect();
            invite.current?.abort();
            setNewMenu({ x: box.right, y: box.top - 8, above: true, keys: e.detail === 0, from: e.currentTarget });
          }}
        >
          <Icon name="plus" />
        </button>
        )}
        {newMenu && account.state === "usable" && (
          <ContextMenu
            at={newMenu}
            label={t("New chat, room or space")}
            items={[
              ...STARTING.map(([kind, label]) => ({
                label,
                icon: ({ person: "person", room: "room", space: "space", join: "join" } as const)[kind],
                onSelect: () => setStarting(kind),
              })),
              { label: t("Invite people to Smaltino"), icon: "share", onSelect: inviteToApp },
            ]}
            onClose={() => setNewMenu(undefined)}
          />
        )}
      </aside>
      {/* (Not in the list's pane, which is out of sight while the list is hidden, and what is in
          it with it: a dialog too.) */}
      {showingKeys && <ShortcutsDialog onClose={() => setShowingKeys(false)} />}
      {manualLink && (
        <Dialog
          title={t("Invite people to Smaltino")}
          onClose={() => {
            setManualLink(undefined);
            requestAnimationFrame(() => {
              if (document.activeElement === document.body) manualLink.focus({ preventScroll: true });
            });
          }}
        >
          <ErrorText text={t("The link could not be copied.")} assertive />
          <TextInput label={t("Link")} value={APP_LINK} readOnly autoFocus onFocus={(event) => event.currentTarget.select()} onChange={() => {}} />
        </Dialog>
      )}
      {joining && (
        <LinkJoining
          key={`${joining.address} ${joining.eventId ?? ""}`}
          client={client}
          address={joining.address}
          onClose={() => setJoining(undefined)}
          onJoined={(roomId) => {
            setJoining(undefined);
            if (joining.eventId) setFound({ roomId, eventId: joining.eventId });
            setSelected(roomId);
          }}
        />
      )}
      {linkedPerson && (
        <LinkedPerson client={client} userId={linkedPerson} onClose={() => setLinkedPerson(undefined)} onOpenRoom={setSelected} />
      )}
      {nowhere && (
        <Dialog title={t("Matrix links")} onClose={() => setNowhere(false)}>
          <p>{t("This link does not lead to a room, a message or a person.")}</p>
          <span className="dialog-actions">
            <Button kind="text" onClick={() => setNowhere(false)}>
              {t("Close")}
            </Button>
          </span>
        </Dialog>
      )}
      {/* What the page is for: the conversation, or what stands in its place. */}
      <main className="pane">
      {room ? (
        <KnownRooms.Provider value={known}>
        <MatrixLinks.Provider value={follow}>
        <RoomView
          key={room.id}
          client={client}
          ownProfile={me}
          room={room}
          // Over the conversation too, for a phone's width, where the list is out of sight.
          notices={paneNotices(room.id)}
          listButton={showButton}
          onCommand={() => setRenamed((n) => n + 1)}
          search={search}
          onSearch={setSearch}
          chats={inList}
          onChat={openChat}
          found={found?.roomId === room.id ? found : undefined}
          onFound={(roomId, eventId) => {
            setFound({ roomId, eventId });
            setSelected(roomId);
          }}
          onBack={(toResults) => {
            // From a find, the way back leads to the search and its other finds; from
            // anywhere else, to the list. (Only from this room: one that finishes leaving
            // after another was opened, as a declined invitation can, leaves that one be.)
            if (!toResults) setSearch(undefined);
            setSelected((now) => (now === room.id ? undefined : now));
          }}
          onOpenRoom={setSelected}
        />
        </MatrixLinks.Provider>
        </KnownRooms.Provider>
      ) : search?.everywhere && !selected ? (
        // The search by itself, where no conversation is open beside it.
        <section className="room search-alone" aria-label={t("Search messages")}>
          {showButton}
          {folding !== "full" && <div className="room-notices">{paneNotices(undefined)}</div>}
          <SearchPanel
            client={client}
            ownProfile={me}
            state={search}
            chats={inList}
            onChat={openChat}
            onState={(change) => setSearch((now) => now && change(now))}
            onClose={() => setSearch(undefined)}
            onJump={(roomId, eventId) => {
              setFound({ roomId, eventId });
              setSelected(roomId);
            }}
          />
        </section>
      ) : (
        <section className="room empty">
          {/* A room that was just created is selected before the server lists it. */}
          {/* On a phone this pane is all there is: it must have a way back to the list. */}
          {selected && <IconButton icon="back" label={t("Back to rooms")} className="back" onClick={() => setSelected(undefined)} />}
          {showButton}
          {folding !== "full" && <div className="room-notices">{paneNotices(selected)}</div>}
          {selected ? <LoadingView words={t("Opening…")} /> : <EmptyState size="page" icon="room" text={t("Pick a conversation, or start a new one.")} />}
        </section>
      )}
      </main>
      {settings && security && (
        <SettingsDialog
          client={client}
          security={security}
          verification={person ? { stage: "idle" } : verification}
          // (Counted where the whole list is there: of a part of it, how many is not known.)
          muted={list && !list.has_more ? list.rooms.filter((r) => r.is_muted && r.membership === "joined").length : undefined}
          place={settings}
          onGo={(page) => openSettings({ page })}
          onBack={toSettingsList}
          onClose={() => {
            closeSettings();
            leftSettings();
          }}
          onSignOut={() => {
            void leaveSettings();
            onSignOut();
          }}
        />
      )}
      {verifyingPerson && person && (
        <PersonVerificationDialog
          client={client}
          verification={verification}
          person={person}
          onClose={() => setVerifyingPerson(false)}
        />
      )}
      {starting && (
        <NewChat
          client={client}
          kind={starting}
          spaces={spaces.map((s) => ({ id: s.id, name: s.name || t("Unnamed space") }))}
          inSpace={shownSpace}
          onClose={() => setStarting(undefined)}
          onOpened={(roomId) => {
            setStarting(undefined);
            setSelected(roomId);
            setMade((n) => n + 1);
          }}
          onSpace={(spaceId) => {
            setStarting(undefined);
            showSpace(spaceId);
          }}
        />
      )}
      <div className="over-all">
        {listing && <RoomLists client={client} room={listing} onClose={() => setListing(undefined)} />}
        <Toast shown={overAll.shown} />
      </div>
    </div>
    </InvitationReports>
    </JoinFailedLater.Provider>
    </CallsContext.Provider>
    </PictureSettingOpener.Provider>
    </MediaAskedList>
    </PictureRulesContext.Provider>
    </AccountStateContext.Provider>
  );
}

/**
 * "List view", at the top of the list where it stands beside the conversation: a menu of how it
 * stands there, the way it stands now ticked (`ListFold`). Opened beside the button, under it.
 */
function ListView({ fold, onChoose }: { fold: ListFold; onChoose: (fold: ListFold) => void }) {
  const [menu, setMenu] = useState<MenuPoint>();
  const choices: [ListFold, string][] = [
    ["full", t("Full list")],
    ["compact", t("Compact list")],
    ["hidden", t("Hide the list")],
  ];
  return (
    <>
      <IconButton
        icon="panel"
        label={t("List view")}
        className="list-view"
        aria-haspopup="menu"
        aria-expanded={menu !== undefined}
        onClick={(event) => {
          const box = event.currentTarget.getBoundingClientRect();
          const keys = event.detail === 0;
          // (From the rail, at the window's start, it opens to the right of the button.)
          setMenu(fold === "compact" ? { x: box.left, y: box.bottom, keys, from: event.currentTarget } : { x: box.right, y: box.bottom, end: true, keys, from: event.currentTarget });
        }}
      />
      {menu && (
        <ContextMenu
          at={menu}
          label={t("List view")}
          items={choices.map(([to, label]) => ({ label, chosen: to === fold, onSelect: () => onChoose(to) }))}
          onClose={() => {
            menu.from?.focus({ preventScroll: true });
            setMenu(undefined);
          }}
        />
      )}
    </>
  );
}

/**
 * Asked once above the list, as on Android: whether to hear of new messages while the page
 * is behind something else. Either answer is kept; the settings can change it later.
 */
function NotifyBanner() {
  const [state, setState] = useState<NotifyState>(notifyState);
  const [decided, setDecided] = useState(notifyDecided);
  return (
    <Unfold>
      {state === "off" && !decided && (
        <Banner
          tone="info"
          text={t("Hear of new messages while Smaltino is in the background?")}
          className="notify-offer"
          dismiss={{
            onClick: () => {
              notifyNotNow();
              setDecided(true);
            },
          }}
          actions={[{ label: t("Turn on"), main: true, onClick: () => void turnOnNotifications().then(setState) }]}
        />
      )}
    </Unfold>
  );
}

/**
 * Whether the app is catching up with the server (`Client.onCatchingUp`), once that has gone
 * on for a second: what the device kept is on screen meanwhile, and a quick catch-up is not
 * worth a flash. Caught up is said at once. (As iOS's `Session.catchingUp` and Android's
 * `Account.catchingUp`.)
 */
function useCatchingUp(client: Client): boolean {
  const [shown, setShown] = useState(false);
  useEffect(() => {
    let waiting: ReturnType<typeof setTimeout> | undefined;
    const stop = client.onCatchingUp((now) => {
      clearTimeout(waiting);
      waiting = undefined;
      if (now) waiting = setTimeout(() => setShown(true), CATCHING_UP_SAID_AFTER);
      else setShown(false);
    });
    return () => {
      clearTimeout(waiting);
      stop();
      setShown(false);
    };
  }, [client]);
  return shown;
}

/** How long catching up goes on before a line says so, in milliseconds. */
const CATCHING_UP_SAID_AFTER = 1000;

/**
 * Over the list and over a conversation, one banner that changes in place: catching up with
 * the server after being away (something to know, with its spinner), offline (to act on as far
 * as one can) or a sync that failed (wrong now). As Android's `ConnectionNotice`.
 */
function SyncBanner({ sync, catchingUp }: { sync: SyncState; catchingUp: boolean }) {
  return (
    <Unfold>
      {catchingUp && sync.state === "running" ? (
        <Banner tone="info" text={t("Catching up…")} busy className="connection catching-up" />
      ) : sync.state === "offline" ? (
        <Banner tone="warning" text={t("Offline. Reconnecting…")} icon="offline" className="connection offline" />
      ) : sync.state === "error" ? (
        <Banner tone="error" text={t("Sync failed: {message}", { message: sync.message })} icon="warning" className="connection sync-failed" />
      ) : null}
    </Unfold>
  );
}

/** What `localStorage` holds under `key`, if it can be read at all. */
function remembered(key: string): string | undefined {
  try {
    return localStorage.getItem(key) ?? undefined;
  } catch {
    return undefined;
  }
}

/**
 * The rooms the user has left (or was banned from): each to join again, where the room lets
 * them, or to forget, after which the server lets go of it for them, history and all.
 */
function LeftRooms({
  client,
  left,
  onJoined,
  onForgotten,
  onClose,
}: {
  client: Client;
  left: LeftRoom[];
  onJoined: (roomId: string) => void;
  onForgotten: (roomId: string) => void;
  onClose: () => void;
}) {
  const [busy, setBusy] = useState<string>();
  const [problem, setProblem] = useState<string>();
  const suspended = useSuspended();
  const act = (roomId: string, what: Promise<unknown>, then: () => void) => {
    setBusy(roomId);
    setProblem(undefined);
    what.then(then, (e) => setProblem(e instanceof Error ? e.message : String(e))).finally(() => setBusy(undefined));
  };
  return (
    <Dialog title={t("Rooms you left")} onClose={onClose}>
      <div className="stack">
        <p className="muted small">{t("Forgetting a room lets your server let go of it for you, and its history with it.")}</p>
        {problem && <ErrorText text={problem} assertive />}
        {suspended && <ErrorText text={suspendedWords()} />}
        {left.length === 0 ? (
          <EmptyState text={t("No rooms left.")} />
        ) : (
          // Each a compact row with its picture, reaching over the dialog's padding so that the
          // picture stands in line with the title; what can be done about it under it, in line
          // with its words, the main thing last.
          <ul className="left-rooms outset" aria-label={t("Rooms you left")}>
            {left.map((room) => (
              <li key={room.room_id}>
                <ListRow
                  density="compact"
                  headline={room.name}
                  supporting={room.banned ? t("You were banned") : undefined}
                  leading={{ avatar: { client, id: room.room_id, url: room.avatar_url, name: room.name } }}
                />
                <div className="list-row-under compact">
                  {/* Forgetting lets the room go for good: red words. */}
                  <Button kind="text" danger disabled={busy !== undefined} aria-label={t("Forget: {name}", { name: room.name })} onClick={() => act(room.room_id, client.forgetRoom(room.room_id), () => onForgotten(room.room_id))}>
                    {t("Forget")}
                  </Button>
                  {/* Joining: filled, wherever a room is offered to join. */}
                  {!room.banned && (
                    <Button kind="filled" disabled={busy !== undefined || suspended} aria-label={t("Join again: {name}", { name: room.name })} onClick={() => act(room.room_id, client.joinRoom(room.room_id), () => onJoined(room.room_id))}>
                      {t("Join again")}
                    </Button>
                  )}
                </div>
              </li>
            ))}
          </ul>
        )}
      </div>
    </Dialog>
  );
}

const INVITES = "Invites";
const CONVERSATIONS = "Conversations";
type ConversationSection = { title: string; holds: (room: RoomSummary) => boolean };
const MATCHES: ConversationSection[] = [{ title: CONVERSATIONS, holds: () => true }];

/** Invitations await an answer, and rooms put aside stay at the bottom. */
const ONE_LIST: ConversationSection[] = [
  { title: INVITES, holds: (r) => r.membership === "invited" },
  { title: CONVERSATIONS, holds: (r) => r.membership !== "invited" && !r.is_low_priority },
  // (Put aside: last, here too.)
  { title: "Low priority", holds: (r) => r.membership !== "invited" && r.is_low_priority },
];

/** Where the sections that are folded away are kept, in this browser (not the invitations: `fold`). */
const FOLDED_KEY = "smaltino.rooms-folded";

const SECTION_NAMES: Record<string, string> = {
  Invites: t("Invites"),
  "Low priority": t("Low priority"),
};

/**
 * A room in the list: its row, and the menu behind its dots, which a right click on the row
 * opens too. An invitation has no menu: it is answered under its row, or where it is opened
 * (`onAccepted`: the room joined from its row, to open).
 */
function RoomEntry({
  client,
  room,
  current,
  onSelect,
  onSaid,
  onLists,
  onLeft,
  onAccepted,
}: {
  client: Client;
  room: RoomSummary;
  current: boolean;
  onSelect: () => void;
  onSaid: (text: string) => void;
  onLists: () => void;
  onLeft: () => void;
  onAccepted: () => void;
}) {
  const [pointer, setPointer] = useState<MenuPoint>();
  const invited = room.membership === "invited";
  return (
    <li data-flip={room.id} onContextMenu={invited ? undefined : (e) => setPointer(menuPoint(e) ?? pointer)}>
      <RoomRow client={client} room={room} current={current} onSelect={onSelect} />
      {invited ? (
        <InvitationAnswers key={room.inviter?.user_id} client={client} room={room} onAccepted={onAccepted} onDeclined={onLeft} />
      ) : (
        <RoomMenu client={client} room={room} pointer={pointer} onLists={onLists} onLeft={onLeft} onSaid={onSaid} />
      )}
    </li>
  );
}
