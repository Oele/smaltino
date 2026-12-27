// The typed face of the Rust core for the rest of the web app.
//
// Everything Matrix happens in WebAssembly (crates/smaltino-core through crates/smaltino-web),
// and that runs in a worker (worker.ts) so that syncing and decrypting cannot make the page
// stutter. This file is the page's end of the line: it turns calls into messages and
// messages into answers and updates, and deals with the browser-specific parts of a
// session: where it is remembered and how its local databases are deleted.

import {
  accounts,
  adding,
  drop,
  forgetKeptWithoutAccounts,
  forgetUnreadable,
  keep,
  keptStoreOf,
  newestSession,
  notRestored,
  noteSignInAgain,
  rebuildUnreadable,
  renew,
  sessionsUnreadable,
  signInAgain,
  signInAgainOf,
  type SignInAgain,
  type Unread,
} from "./accounts";
import { deviceName } from "../deviceName";
import { forgetDrafts, forgetLaidReady } from "../drafts";
import { forgetOwnList } from "../emojiKept";
import { spokenWords } from "../i18n";
import type { Announcement } from "./generated/Announcement";
import type { Ring } from "./generated/Ring";
import type { CallSfu } from "./generated/CallSfu";
import type { CallUpdate } from "./generated/CallUpdate";
import type { Device } from "./generated/Device";
import type { Person } from "./generated/Person";
import type { RoomDetails } from "./generated/RoomDetails";
import type { Posting } from "./generated/Posting";
import type { CommandHelp } from "./generated/CommandHelp";
import type { Commanded } from "./generated/Commanded";
import type { Notifying } from "./generated/Notifying";
import type { Gif } from "./generated/Gif";
import type { History } from "./generated/History";
import type { ImagePack } from "./generated/ImagePack";
import type { HeldPacks } from "./generated/HeldPacks";
import type { LinkedPacks } from "./generated/LinkedPacks";
import type { PackDetails } from "./generated/PackDetails";
import type { EmojiPermissions } from "./generated/EmojiPermissions";
import type { EmojiZipPreview } from "./generated/EmojiZipPreview";
import type { Bringing } from "./generated/Bringing";
import type { Brought } from "./generated/Brought";
import type { ServerEmoji } from "./generated/ServerEmoji";
import type { ServerEmojiList } from "./generated/ServerEmojiList";
import type { SignalPack } from "./generated/SignalPack";
import type { Joining } from "./generated/Joining";
import type { SignInWays } from "./generated/SignInWays";
import type { Levels } from "./generated/Levels";
import type { Role } from "./generated/Role";
import type { RoomSettings } from "./generated/RoomSettings";
import type { LinkTarget } from "./generated/LinkTarget";
import type { PackImage } from "./generated/PackImage";
import type { PictureForMessage } from "./generated/PictureForMessage";
import type { Pinned } from "./generated/Pinned";
import type { Pins } from "./generated/Pins";
import type { PublicRoom } from "./generated/PublicRoom";
import type { Standing } from "./generated/Standing";
import type { Tending } from "./generated/Tending";
import type { RoomListFilter } from "./generated/RoomListFilter";
import type { RoomList } from "./generated/RoomList";
import type { RoomFiles } from "./generated/RoomFiles";
import type { RoomPolls } from "./generated/RoomPolls";
import type { RoomSummary } from "./generated/RoomSummary";
import type { LinkPreview } from "./generated/LinkPreview";
import type { MarkedText } from "./generated/MarkedText";
import type { MessageLink } from "./generated/MessageLink";
import type { OutgoingPreview } from "./generated/OutgoingPreview";
import type { SearchResults } from "./generated/SearchResults";
import type { SearchFilter } from "./generated/SearchFilter";
import type { SearchAbilities } from "./generated/SearchAbilities";
import type { SearchKind } from "./generated/SearchKind";
import type { Security } from "./generated/Security";
import type { SignOutRisk } from "./generated/SignOutRisk";
import type { SpaceDeparture } from "./generated/SpaceDeparture";
import type { SpaceHome } from "./generated/SpaceHome";
import type { SpaceLeaving } from "./generated/SpaceLeaving";
import type { IdentityReset } from "./generated/IdentityReset";
import type { IdentityChange } from "./generated/IdentityChange";
import type { PackUse } from "./generated/PackUse";
import type { RoomThread } from "./generated/RoomThread";
import type { Privacy } from "./generated/Privacy";
import type { Status } from "./generated/Status";
import type { JoinRequest } from "./generated/JoinRequest";
import type { LocationShare } from "./generated/LocationShare";
import type { EmailAddresses } from "./generated/EmailAddresses";
import type { LeftRoom } from "./generated/LeftRoom";
import type { PictureRules } from "./generated/PictureRules";
import type { ThemeChoice } from "./generated/ThemeChoice";
import type { OwnList } from "./generated/OwnList";
import type { ShowMedia } from "./generated/ShowMedia";
import type { ExportedEvent } from "./generated/ExportedEvent";
import type { ExportPeriod } from "./generated/ExportPeriod";
import type { ExportProgress } from "./generated/ExportProgress";
import type { SentTo } from "./generated/SentTo";
import type { QrStep } from "./generated/QrStep";
import type { Presence } from "./generated/Presence";
import type { MessageVersion } from "./generated/MessageVersion";
import type { EventSource } from "./generated/EventSource";
import type { RoomSources } from "./generated/RoomSources";
import type { RoomPreview } from "./generated/RoomPreview";
import type { Hearing } from "./generated/Hearing";
import type { SyncState } from "./generated/SyncState";
import type { AccountState } from "./generated/AccountState";
import type { TimelineChange } from "./generated/TimelineChange";
import type { TimelineItem } from "./generated/TimelineItem";
import type { Verification } from "./generated/Verification";
import type { Reply, Request, SignedIn } from "./worker";

export type { RoomListFilter } from "./generated/RoomListFilter";
export type { Effect } from "./generated/Effect";
export type { IdentityReplaced } from "./generated/IdentityReplaced";
export type { IdentityReset } from "./generated/IdentityReset";
export type { IdentityChange } from "./generated/IdentityChange";
export type { Shield } from "./generated/Shield";
export type { BundledPreview } from "./generated/BundledPreview";
export type { OutgoingPreview } from "./generated/OutgoingPreview";
export type { PackUse } from "./generated/PackUse";
export type { RoomThread } from "./generated/RoomThread";
export type { RoomPoll } from "./generated/RoomPoll";
export type { Privacy } from "./generated/Privacy";
export type { Status } from "./generated/Status";
export type { JoinRequest } from "./generated/JoinRequest";
export type { LocationShare } from "./generated/LocationShare";
export type { EmailAddresses } from "./generated/EmailAddresses";
export type { LeftRoom } from "./generated/LeftRoom";
export type { PictureRules } from "./generated/PictureRules";
export type { Posting } from "./generated/Posting";
export type { ThemeChoice } from "./generated/ThemeChoice";
export type { OwnList } from "./generated/OwnList";
export type { ShowMedia } from "./generated/ShowMedia";
export type { ExportedEvent } from "./generated/ExportedEvent";
export type { ExportPeriod } from "./generated/ExportPeriod";
export type { ExportProgress } from "./generated/ExportProgress";
export type { SentTo } from "./generated/SentTo";
export type { NotSent } from "./generated/NotSent";
export type { SendState } from "./generated/SendState";
export type { QrStep } from "./generated/QrStep";
export type { Presence } from "./generated/Presence";
export type { MessageVersion } from "./generated/MessageVersion";
export type { EventSource } from "./generated/EventSource";
export type { RoomSources } from "./generated/RoomSources";
export type { StateSource } from "./generated/StateSource";
export type { AccountDataSource } from "./generated/AccountDataSource";
export type { Access } from "./generated/Access";
export type { RoomPreview } from "./generated/RoomPreview";
export type { Hearing } from "./generated/Hearing";
export type { EventBody } from "./generated/EventBody";
export type { CallStanding } from "./generated/CallStanding";
export type { LatestEvent } from "./generated/LatestEvent";
export type { MediaKind } from "./generated/MediaKind";
export type { Reaction } from "./generated/Reaction";
export type { Reader } from "./generated/Reader";
export type { ReplyPreview } from "./generated/ReplyPreview";
export type { SmallPicture } from "./generated/SmallPicture";
export type { ForwardedFrom } from "./generated/ForwardedFrom";
export type { Banned } from "./generated/Banned";
export type { Member } from "./generated/Member";
export type { Role } from "./generated/Role";
export type { RoomFile } from "./generated/RoomFile";
export type { SearchHit } from "./generated/SearchHit";
export type { VerificationEmoji } from "./generated/VerificationEmoji";
export type { Ring } from "./generated/Ring";
export type { SignOutRisk } from "./generated/SignOutRisk";
export type { LeavingRoom } from "./generated/LeavingRoom";
export type { SpaceDeparture } from "./generated/SpaceDeparture";
export type { SpaceHome } from "./generated/SpaceHome";
export type { SpaceLeaving } from "./generated/SpaceLeaving";
export type {
  Announcement,
  Device,
  Person,
  RoomDetails,
  RoomFiles,
  RoomList,
  RoomPolls,
  RoomSummary,
  LinkPreview,
  MessageLink,
  SearchAbilities,
  SearchFilter,
  SearchKind,
  SearchResults,
  Security,
  CommandHelp,
  Commanded,
  Notifying,
  Gif,
  History,
  ImagePack,
  HeldPacks,
  LinkedPacks,
  PackDetails,
  EmojiPermissions,
  EmojiZipPreview,
  Bringing,
  Brought,
  ServerEmoji,
  ServerEmojiList,
  SignalPack,
  Joining,
  Levels,
  RoomSettings,
  LinkTarget,
  PackImage,
  Pinned,
  Pins,
  PublicRoom,
  Standing,
  Tending,
  SyncState,
  AccountState,
  TimelineItem,
  Verification,
};

const STALE_STORES_KEY = "smaltino.stale-stores";
/** A filter for the core's log, such as `warn,matrix_sdk::event_cache=trace`. */
const LOG_KEY = "smaltino.log";
/**
 * For the tests: how many rooms the room list holds at first and adds each time more are
 * asked for, where it is not the core's two hundred (so that a test reaches beyond the first
 * page without making hundreds of rooms).
 */
const ROOM_PAGE_KEY = "smaltino.room-page";
/**
 * For the tests: "1" has a development build take servers as the published app does, over
 * HTTPS only but for one on this device (the core's `transport.rs`). A published build does
 * so anyway.
 */
const HTTPS_ONLY_KEY = "smaltino.https-only";

/**
 * Whether servers elsewhere than on this device may be on plain HTTP: in a development build
 * or one built for the tests (`test-built`), as they run against the lab servers, unless a
 * test asked otherwise; never in the app as published (scripts/publish-web.sh).
 */
function plainHttp(): boolean {
  const forTests = import.meta.env.DEV || import.meta.env.VITE_SMALTINO_VERSION === "test-built";
  return forTests && localStorage.getItem(HTTPS_ONLY_KEY) !== "1";
}

const worker = new Worker(new URL("./worker.ts", import.meta.url), { type: "module" });
let lastNumber = 0;
const waiting = new Map<number, { resolve: (value: unknown) => void; reject: (error: Error) => void }>();
const listeners = new Map<number, (value: never) => void>();

worker.onmessage = ({ data: reply }: MessageEvent<Reply>) => {
  if ("event" in reply) {
    listeners.get(reply.event)?.(reply.value as never);
    return;
  }
  const request = waiting.get(reply.id);
  waiting.delete(reply.id);
  if ("error" in reply) {
    const error = new Error(reply.error);
    if (reply.name) error.name = reply.name;
    request?.reject(error);
  }
  else request?.resolve(reply.ok);
};
// Something broke in the worker outside any request, a crash of the core for instance.
// It is reported as an error of the page, where the rest of the app and the tests look.
worker.onerror = (event) => reportError(new Error(`the core stopped: ${event.message}`));

type Ask<T> = T extends unknown ? Omit<T, "id"> : never;

/** Sends a request to the core and resolves with its answer. */
function ask<T = void>(request: Ask<Request>, transfer: Transferable[] = []): Promise<T> {
  const id = ++lastNumber;
  return new Promise<T>((resolve, reject) => {
    waiting.set(id, { resolve: resolve as (value: unknown) => void, reject });
    worker.postMessage({ id, ...request }, transfer);
  });
}

/** A call of the core that takes long and can be left. */
export interface Stoppable<T> {
  done: Promise<T>;
  /**
   * Ends it, and `done` with an error. Resolves to false where that comes too late: it is over, or
   * writes by now what it is not to leave half written, and goes on to its end.
   */
  stop(): Promise<boolean>;
}

/** What a QR sign-in under way waits for from the user: the check code, the approval opened. */
export interface QrControls {
  enterCheckCode(digits: string): Promise<void>;
  approvalOpened(): Promise<void>;
  cancel(): Promise<void>;
}

const qrControls: QrControls = {
  enterCheckCode: (digits) => ask({ op: "qr", method: "enterCheckCode", args: [digits] }),
  approvalOpened: () => ask({ op: "qr", method: "approvalOpened", args: [] }),
  cancel: () => ask({ op: "qr", method: "cancel", args: [] }),
};

/** A stream of the core's updates: the number it goes by in the worker, and how to end it. */
interface Listening {
  number: number;
  /** Resolves once the core has started the stream; calls to it wait for that. */
  started: Promise<void>;
  stop: () => void;
}

/** Has a stream of the core's updates delivered to `listener`. `args` go to the core's method before its callback. */
function listening<T>(method: string, listener: (value: T) => void, args: unknown[] = []): Listening {
  const number = ++lastNumber;
  listeners.set(number, listener);
  const started = ask({ op: "subscribe", method, args, listener: number }).catch((e) =>
    console.warn(`${method} did not start`, e),
  );
  return {
    number,
    started,
    stop: () => {
      listeners.delete(number);
      void ask({ op: "unsubscribe", listener: number });
    },
  };
}

/** As `listening`, for when stopping is all that is ever asked of the stream. */
function listen<T>(method: string, listener: (value: T) => void, args: unknown[] = []): () => void {
  return listening(method, listener, args).stop;
}

/** This device in a call: where its media goes, where others' comes from, and leaving. */
export interface JoinedCall {
  /** The SFU our own media goes to, and a token for it: a fresh one each time it is asked. */
  ownSfu(): Promise<CallSfu>;
  /** The SFU a member's media comes from, if it is on one that can be got into. */
  sfuOf(memberId: string): Promise<CallSfu | undefined>;
  /**
   * Tells whom the SFU has besides us, by the identities they go by there: all of them, at every
   * change; undefined while we are not connected to it ourselves. Someone whose membership goes
   * while the SFU has them is waited for (`CallUpdate`, "members").
   */
  atSfu(identities: string[] | undefined): void;
  /** Raises our hand, or lowers it: the listener hears of it, as of everybody's. */
  setHand(raised: boolean): Promise<void>;
  /** Shows an emoji to everybody in the call for a moment, ourselves among them. */
  react(emoji: string): Promise<void>;
  /** Leaves the call: the listener hears of it ending. */
  leave(): void;
  /** Lets go of the call for good, which leaves it too, and ends what the listener hears. */
  close(): void;
}

/** The room list while it is being watched: narrowing it down, asking for more, ending it. */
export interface WatchedRooms {
  /** Only the rooms whose name contains `text`, among all the device knows; "" for all. */
  find(text: string): void;
  setFilter(filters: RoomListFilter[], roomIds?: string[]): void;
  /** Adds the next rooms to the list, if there are any. */
  showMore(): void;
  stop(): void;
}

let loading: Promise<void> | undefined;

/** Downloads and starts the WebAssembly module; safe to call more than once. */
export function loadCore(): Promise<void> {
  const roomPage = Number(localStorage.getItem(ROOM_PAGE_KEY)) || null;
  return (loading ??= ask({ op: "init", log: localStorage.getItem(LOG_KEY), words: spokenWords(), roomPage, plainHttp: plainHttp() }));
}

/**
 * What `Client.restore` throws where the session of the account to be shown could not be
 * resumed: which account it is, and whether it ever can be (`Unread`).
 */
export class NotRestored extends Error {
  constructor(
    readonly unread: Unread,
    cause: unknown,
  ) {
    super(cause instanceof Error ? cause.message : String(cause), { cause });
  }
}

/**
 * For the tests, in a build for testing: a restore fails as many more times as
 * `smaltino.test-restore-fails` says, as where the session's databases cannot be opened.
 */
function restoreFailsForTests() {
  if (!import.meta.env.DEV && import.meta.env.VITE_SMALTINO_VERSION !== "test-built") return;
  const left = Number(localStorage.getItem("smaltino.test-restore-fails") ?? "0");
  if (!(left > 0)) return;
  localStorage.setItem("smaltino.test-restore-fails", String(left - 1));
  throw new Error("(for the tests) the session's databases could not be opened");
}

/** Has the local databases named `storeName` deleted on the next page load, when nothing holds them. */
function deleteOnNextLoad(storeName: string) {
  const stale: string[] = JSON.parse(localStorage.getItem(STALE_STORES_KEY) ?? "[]");
  localStorage.setItem(STALE_STORES_KEY, JSON.stringify([...stale, storeName]));
}

/**
 * Remembers the session of a device just signed in. Where its account was to sign in again
 * as another device (`SignInAgain`), that device's databases go: it is replaced.
 */
function keepSignedIn(device: SignedIn) {
  const before = signInAgainOf(device.userId);
  if (before && before.storeName !== device.storeName) deleteOnNextLoad(before.storeName);
  keep(device.userId, device.session);
}

/** Deletes the local databases of devices that were signed out in an earlier page load. */
async function deleteStaleStores(): Promise<void> {
  const stale: string[] = JSON.parse(localStorage.getItem(STALE_STORES_KEY) ?? "[]");
  if (stale.length === 0) return;
  const databases = await indexedDB.databases();
  for (const { name } of databases) {
    if (name && stale.some((prefix) => name.startsWith(prefix))) indexedDB.deleteDatabase(name);
  }
  localStorage.removeItem(STALE_STORES_KEY);
}

/** A small version of a picture or a video frame, to send along with the file. */
export interface Thumbnail {
  mime: string;
  bytes: Uint8Array;
  width: number;
  height: number;
}

/** A selected picture with its file name. Keep the same files in order through confirmation. */
export interface EmojiFile {
  name: string;
  bytes: Uint8Array;
}

/**
 * A picture for a pack, by the name it is to have there. `file` is what the user knows it by, its
 * file's name with its ending: one that cannot go into a pack is refused in words that say it.
 */
export interface PictureForPack extends EmojiFile {
  file?: string;
}

/** Someone a message points at: `text` is what stands for them in the message, "@Ann" say. */
export interface Mention {
  user_id: string;
  text: string;
}

/**
 * `items` with `changes` made to it, in order, each to the list as the one before left it: a
 * new list, in which every item that no change names is the very object it was. Undefined
 * where a change does not fit the list (an `at` beyond its end): then the list is not what the
 * core thinks it is.
 */
function changed(items: readonly TimelineItem[], changes: readonly TimelineChange[]): TimelineItem[] | undefined {
  let list = items.slice();
  for (const change of changes) {
    switch (change.kind) {
      case "reset":
        list = change.items;
        break;
      case "insert":
        if (change.at > list.length) return undefined;
        list.splice(change.at, 0, ...change.items);
        break;
      case "remove":
        if (change.at + change.count > list.length) return undefined;
        list.splice(change.at, change.count);
        break;
      case "set":
        if (change.at >= list.length) return undefined;
        list[change.at] = change.item;
        break;
    }
  }
  return list;
}

export class Timeline {
  /** `handle` is the number the core knows this timeline by. */
  constructor(private readonly handle: number) {}

  private call<T = void>(method: string, args: unknown[] = [], transfer: Transferable[] = []): Promise<T> {
    return ask<T>({ op: "timeline", handle: this.handle, method, args }, transfer);
  }

  /**
   * Sends a text message; `mentions` says who it points at and how they are written in it;
   * `preview` what the sender chose for the preview of its link (sent along, or none wanted).
   */
  sendText(text: string, mentions: Mention[] = [], preview?: OutgoingPreview): Promise<void> {
    return this.call("sendMessage", [text, mentions, preview ?? null]);
  }

  /** Sends a text answer to the message with the given item `id`; `mentions` and `preview` as in `sendText`. */
  sendReply(to: string, text: string, mentions: Mention[] = [], preview?: OutgoingPreview): Promise<void> {
    return this.call("sendReply", [to, text, mentions, preview ?? null]);
  }

  /**
   * Replaces the text of one of the user's own messages, or the caption of a file; `preview`
   * as in `sendText` (without one, a preview the message had stays where its link does).
   */
  edit(id: string, text: string, preview?: OutgoingPreview): Promise<void> {
    return this.call("edit", [id, text, preview ?? null]);
  }

  /** Adds the user's reaction to a message, or takes it back if it is there. */
  toggleReaction(id: string, key: string): Promise<void> {
    return this.call("toggleReaction", [id, key]);
  }

  /** A pack emoji chosen in the picker, with its MXC address and name without colons. */
  toggleCustomReaction(id: string, key: string, shortcode: string): Promise<void> {
    return this.call("toggleCustomReaction", [id, key, shortcode]);
  }

  /** A `matrix.to` link to a message, to give to others. */
  permalink(id: string): Promise<string> {
    return this.call("permalink", [id]);
  }

  /** Every version of a message, oldest first: as it was sent, then each correction. */
  editHistory(id: string): Promise<MessageVersion[]> {
    return this.call("editHistory", [id]);
  }

  /** For developer mode: a message's source, as the server sent it and, encrypted, as decrypted. */
  eventSource(id: string): Promise<EventSource> {
    return this.call("eventSource", [id]);
  }

  /** Sends a message on to another room the user is in. */
  forward(id: string, toRoomId: string): Promise<void> {
    return this.call("forward", [id, toRoomId]);
  }

  /**
   * Forwards messages, in the order given, to each of several rooms, side by side, after `words`
   * of the user's own where those say something; `onSent` hears how it went in each as it comes,
   * and it resolves to all of them, in the order of `roomIds`. `onQueued` is called once each has
   * them in its queue (or cannot): until then a file that is being fetched is nowhere but in this
   * page.
   */
  forwardToRooms(ids: string[], roomIds: string[], words: string, onSent: (sent: SentTo) => void, onQueued?: () => void): Promise<SentTo[]> {
    const number = ++lastNumber;
    listeners.set(number, ((sent: SentTo | null) => (sent ? onSent(sent) : onQueued?.())) as (value: never) => void);
    return (ask({ op: "timelineTelling", handle: this.handle, method: "forwardToRooms", args: [ids, roomIds, words], listener: number }) as Promise<SentTo[]>).finally(() =>
      listeners.delete(number),
    );
  }

  /** Tries once more to send a message of one's own that could not be sent. */
  retry(id: string): Promise<void> {
    return this.call("retry", [id]);
  }

  /** Sends a picture of a pack as a sticker. */
  sendSticker(image: PackImage): Promise<void> {
    return this.call("sendSticker", [image.name, image.url, image.body, image.mime, image.width, image.height, image.size]);
  }

  /** Votes in a poll, for the answers with these IDs; with none, takes the vote back. */
  vote(id: string, answers: string[]): Promise<void> {
    return this.call("vote", [id, answers]);
  }

  /** Asks a poll: a question and two to twenty answers; several may be chosen, or who chose what kept hidden until it has ended. */
  sendPoll(question: string, answers: string[], several: boolean, hidden: boolean, replyTo?: string): Promise<void> {
    return this.call("sendPoll", [question, answers, several, hidden, replyTo]);
  }

  /** Changes the user's own poll before anyone votes or the poll ends. */
  editPoll(id: string, question: string, answers: string[], several: boolean, hidden: boolean): Promise<void> {
    return this.call("editPoll", [id, question, answers, several, hidden]);
  }

  /** Ends a poll: no more votes, and everyone sees what was chosen. */
  endPoll(id: string): Promise<void> {
    return this.call("endPoll", [id]);
  }

  /** Sends a place: where the user is (`whereIAm`), or a pin placed on the map; in degrees, with how far off it may be in metres, described in words or not. */
  sendLocation(latitude: number, longitude: number, uncertainty: number | undefined, description: string | undefined, whereIAm: boolean, replyTo?: string): Promise<void> {
    return this.call("sendLocation", [latitude, longitude, uncertainty, description, whereIAm, replyTo]);
  }

  /** Reports a message to those who run the homeserver, with a reason if there is one. */
  report(id: string, reason?: string): Promise<void> {
    return this.call("report", [id, reason]);
  }

  /** Deletes a message for everyone. */
  deleteMessage(id: string): Promise<void> {
    return this.call("deleteMessage", [id]);
  }

  /** Deletes a sent message with a reason visible to the room, if supplied. */
  deleteMessageWithReason(id: string, reason: string): Promise<void> {
    return this.call("deleteMessageWithReason", [id, reason]);
  }

  /**
   * Sends a picture, a video, sound or any other file. `width` and `height` are in pixels
   * and `duration` in milliseconds, each if known. The bytes are handed over to the core:
   * `bytes` is empty afterwards.
   */
  sendFile(file: {
    name: string;
    mime: string;
    bytes: Uint8Array;
    width?: number;
    height?: number;
    duration?: number;
    caption?: string;
    replyTo?: string;
    /** A small version of a picture or a video frame, shown before the file is fetched. */
    thumbnail?: Thumbnail;
    /** Makes sound a voice message: its loudness over time, 0 to 1, about a hundred values. */
    voice?: Float32Array;
  }): Promise<void> {
    const small = file.thumbnail;
    const args = [
      file.name,
      file.mime,
      file.bytes,
      file.width,
      file.height,
      file.duration,
      file.caption,
      small?.mime,
      small?.bytes,
      small?.width,
      small?.height,
      file.voice,
      file.replyTo,
    ];
    const transfer = [file.bytes.buffer, ...(small ? [small.bytes.buffer] : [])];
    return this.call("sendFile", args, transfer);
  }

  /**
   * The event up to which the room was read when it was last left, by its ID, if that is
   * known. It need not be among the items that are loaded.
   */
  async leftAt(): Promise<string | undefined> {
    return (await this.call<string | null | undefined>("leftAt")) ?? undefined;
  }

  /**
   * Loads newer events, in a room that was opened at one of its events; resolves to true
   * once the latest is reached.
   */
  paginateForwards(count = 30): Promise<boolean> {
    return this.call("paginateForwards", [count]);
  }

  /** Loads older events; resolves to true once the start of the room is reached. */
  paginateBackwards(count = 30): Promise<boolean> {
    return this.call("paginateBackwards", [count]);
  }

  markAsRead(): Promise<void> {
    return this.call("markAsRead");
  }

  /**
   * Whether the reader has the end of the conversation before them, the page in front: nothing
   * that comes in then is marked as new.
   */
  watching(watching: boolean): Promise<void> {
    return this.call("watching", [watching]);
  }

  /**
   * Notes that the conversation was read up to the event with this ID and is being left:
   * the line above what is new stands after it when the user comes back.
   */
  markLeftAt(eventId: string): Promise<void> {
    return this.call("markLeftAt", [eventId]);
  }

  /** Stops the updates. Calls that are still running finish; later ones are refused. */
  close(): void {
    listeners.delete(this.handle);
    void ask({ op: "closeTimeline", handle: this.handle });
  }
}

export type { SignInWays };

/** Asks a server how one can sign in there. */
export async function signInWays(homeserver: string): Promise<SignInWays> {
  await loadCore();
  return ask<SignInWays>({ op: "signInWays", homeserver });
}

export class Client {
  private constructor(
    private readonly device: SignedIn,
    { justSignedIn = false }: { justSignedIn?: boolean } = {},
  ) {
    // A session that was signed in at the server's page has tokens that are renewed as
    // they are used: each renewal is what has to be kept from then on.
    listen<string>("subscribeSession", (session) => renew(device.userId, session));
    // (Once for a device, and it says itself when it could not be done.)
    this.call("nameDevice", [deviceName(), justSignedIn]).catch(() => {});
  }

  /**
   * Signs in at the server's own page, in a window of its own: the password is typed
   * there, not here. `show` is given the page's address as soon as it is known; the
   * promise resolves when the user has signed in there and the window has come back.
   * `sso` is for a server that has only the older way of doing this. With `again`, as the
   * device of that account, which signs in again (see `loginAgain`). With `create`, at the
   * page where an account is made, which signs in with it.
   *
   * `signal` ends the waiting, and the promise fails with its reason; it has no hold any more
   * once the window has come back, which `onFinishing` tells.
   */
  static async loginInBrowser(
    homeserver: string,
    { sso, again, create }: { sso: boolean; again?: SignInAgain; create: boolean },
    show: (url: string) => void,
    signal: AbortSignal,
    onFinishing: () => void,
  ): Promise<Client> {
    await loadCore();
    await deleteStaleStores();
    signal.throwIfAborted();
    const home = `${location.origin}/`;
    const attempt = ++lastNumber;
    const channel = new BroadcastChannel("smaltino.oauth");
    let cancel: () => void;
    const cancelled = new Promise<never>((_, reject) => {
      cancel = () => reject(signal.reason);
      signal.addEventListener("abort", cancel, { once: true });
    });
    let answer: string;
    try {
      const url = await Promise.race([
        ask<string>({ op: "beginOauth", attempt, homeserver, comesBackTo: `${home}oauth.html`, home, sso, deviceName: deviceName(), again: again?.session, create }),
        cancelled,
      ]);
      // Any page can send a browser to the page that comes back (a link to it, say), with
      // made-up words: only the answer to this sign-in is taken, and anything else is passed
      // over while the sign-in goes on waiting for its answer. So is the late answer of one
      // that was cancelled.
      const cameBack = new Promise<string>((resolve, reject) => {
        channel.onmessage = (event: MessageEvent<{ url?: string }>) => {
          const url = event.data?.url;
          if (typeof url !== "string") return;
          ask<boolean>({ op: "answersOauth", attempt, cameBackWith: url }).then((matches) => {
            if (matches) resolve(url);
          }, reject);
        };
      });
      show(url);
      answer = await Promise.race([cameBack, cancelled]);
      signal.throwIfAborted();
    } catch (error) {
      await ask({ op: "cancelOauth", attempt });
      throw error;
    } finally {
      signal.removeEventListener("abort", cancel!);
      channel.close();
    }
    onFinishing();
    const device = await ask<SignedIn>({ op: "finishOauth", attempt, cameBackWith: answer });
    keepSignedIn(device);
    return new Client(device, { justSignedIn: !again });
  }

  private call<T = void>(method: string, args: unknown[] = [], transfer: Transferable[] = []): Promise<T> {
    return ask<T>({ op: "client", method, args }, transfer);
  }

  /**
   * Signs in as a new device by a QR code that a device signed in already scans: `onStep`
   * is told each step (the code to show first). Resolves with the client once signed in.
   */
  static async signInWithQr(homeserver: string, onStep: (step: QrStep) => void): Promise<{ controls: QrControls; signedIn: Promise<Client> }> {
    await loadCore();
    await deleteStaleStores();
    const number = ++lastNumber;
    listeners.set(number, onStep as (value: never) => void);
    const signedIn = ask<SignedIn>({ op: "qrSignIn", homeserver, home: `${location.origin}/`, listener: number }).then(
      (device) => {
        listeners.delete(number);
        keepSignedIn(device);
        return new Client(device, { justSignedIn: true });
      },
      (e) => {
        listeners.delete(number);
        throw e;
      },
    );
    return { controls: qrControls, signedIn };
  }

  /** Signs in as a new device and remembers the session in this browser. */
  static async login(homeserver: string, username: string, password: string): Promise<Client> {
    await loadCore();
    await deleteStaleStores();
    const device = await ask<SignedIn>({ op: "login", args: [homeserver, username, password, deviceName()] });
    keepSignedIn(device);
    return new Client(device, { justSignedIn: true });
  }

  /**
   * Signs in again with a password as the device of an account whose server ended its
   * sign-in but kept the device (`sign_in_again`): with the databases it has, and its keys.
   */
  static async loginAgain(again: SignInAgain, password: string): Promise<Client> {
    await loadCore();
    await deleteStaleStores();
    const device = await ask<SignedIn>({ op: "loginAgain", session: again.session, password });
    keep(device.userId, device.session);
    return new Client(device);
  }

  /**
   * Lets go of an account that was to sign in again (`SignInAgain`), and of what its device
   * holds here, as `forget` does. Its databases were not opened in this page load: they go
   * on the next one.
   */
  static async forgetSignInAgain(again: SignInAgain): Promise<void> {
    deleteOnNextLoad(again.storeName);
    await forgetAccount(again.userId);
  }

  /**
   * Lets go of what was kept of an account that could not be brought back (`Unread`), as the
   * user chooses, and of what its device holds here, as `forget` does; where the list of
   * sessions cannot be read, of that list and of every account the service worker has a copy
   * of. Its device stays at the server, which this cannot tell. Its databases were not opened
   * in this page load: they go on the next one.
   */
  static async forgetUnread(unread: Unread): Promise<void> {
    if (!sessionsUnreadable()) {
      if (!unread.userId) return;
      const store = keptStoreOf(unread.userId);
      if (store) deleteOnNextLoad(store);
      await forgetAccount(unread.userId);
      return;
    }
    for (const { userId, store } of await forgetUnreadable()) {
      if (store) deleteOnNextLoad(store);
      forgetOwnList(userId);
      localStorage.removeItem(`smaltino.open-room.${userId}`);
    }
    forgetDrafts();
  }

  /**
   * Resumes the session of the account that is to be shown, if there is one. Not when
   * the page was loaded to sign in to a further account: then there is the form. Where it
   * cannot be resumed, what was kept of it stays as it is, and this throws `NotRestored`.
   */
  static async restore(): Promise<Client | undefined> {
    // (The core holds the stores once it is loaded: the session is read after that, for the
    // service worker may have renewed it until then.)
    await loadCore();
    await deleteStaleStores();
    // (A list of sessions that cannot be read is made anew where it can be, before anything
    // else reads it: the accounts come back as they were.)
    await rebuildUnreadable();
    await forgetKeptWithoutAccounts();
    // (Nor that of an account that is to sign in again: the server refuses it.)
    const saved = adding() || signInAgain() ? undefined : await newestSession();
    if (!saved) return undefined;
    if (!("session" in saved)) throw new NotRestored(saved, new Error("The saved session is incomplete or belongs to another account"));
    const { userId, session } = saved;
    try {
      restoreFailsForTests();
      return new Client(await ask<SignedIn>({ op: "restore", session }));
    } catch (e) {
      throw new NotRestored(notRestored(session, userId), e);
    }
  }

  get userId(): string {
    return this.device.userId;
  }

  get deviceId(): string {
    return this.device.deviceId;
  }

  /** The current session's recent sync status changes, without any error details. */
  diagnosticLog(): Promise<string> {
    return this.call("diagnosticLog");
  }

  startSync(): Promise<void> {
    return this.call("startSync");
  }

  /** Each `on…` method returns a function that stops the updates. */
  /** Those whose profile (and so perhaps their status) changed, where the server sends profiles along with sync. */
  onProfileChanges(listener: (users: string[]) => void): () => void {
    return listen("subscribeProfileChanges", listener);
  }

  /**
   * Lets a new device in by a QR code: shown here for it to scan, or (`code`) scanned from
   * it. `onStep` is told each step; resolves when the new device has its keys.
   */
  linkDevice(onStep: (step: QrStep) => void, code?: Uint8Array): { controls: QrControls; done: Promise<void> } {
    const number = ++lastNumber;
    listeners.set(number, onStep as (value: never) => void);
    const done = ask({ op: "qrGrant", code: code ? [...code] : undefined, listener: number }).finally(() => listeners.delete(number));
    return { controls: qrControls, done };
  }

  /** Upgrades a room to the version the server makes rooms of now; resolves to the new room's ID. Members of a room not anyone may join are invited to the new one. */
  upgradeRoom(roomId: string): Promise<string> {
    return this.call("upgradeRoom", [roomId]);
  }

  /** Goes where a room was moved to by an upgrade, joining it if need be; resolves to its ID. */
  followUpgrade(roomId: string): Promise<string> {
    return this.call("followUpgrade", [roomId]);
  }

  /** Asks to join the room at `address`, with why if `reason` says; resolves to its ID. */
  knock(address: string, reason?: string): Promise<string> {
    return this.call("knock", [address, reason]);
  }

  /** Those asking to join a room, now and whenever that changes. */
  onJoinRequests(roomId: string, listener: (requests: JoinRequest[]) => void): () => void {
    return listen("subscribeJoinRequests", listener, [roomId]);
  }

  /** Lets someone who asked into a room, or refuses them, with why if `reason` says. */
  answerJoinRequest(roomId: string, userId: string, letIn: boolean, reason?: string): Promise<void> {
    return this.call("answerJoinRequest", [roomId, userId, letIn, reason]);
  }

  /** The ID of a room's first event at or after `timestamp` (0 for its very start), or null where nothing was said since. */
  eventAt(roomId: string, timestamp: number): Promise<string | null> {
    return this.call("eventAt", [roomId, timestamp]);
  }

  /** A room's conversation over `period` (all of it where it gives nothing), oldest first; `onProgress` hears how far it has come. */
  exportRoom(roomId: string, period: ExportPeriod, onProgress: (progress: ExportProgress) => void): Promise<ExportedEvent[]> {
    return this.telling("exportRoom", [roomId, period], onProgress);
  }

  /** A room's conversation over `period`, as JSON. */
  exportRoomJson(roomId: string, period: ExportPeriod, onProgress: (progress: ExportProgress) => void): Promise<string> {
    return this.telling("exportRoomJson", [roomId, period], onProgress);
  }

  /** A call of the core that tells `listener` how far it has come, as it goes. */
  private telling<T, P>(method: string, args: unknown[], listener: (value: P) => void): Promise<T> {
    return this.stoppable<T, P>(method, args, listener, false).done;
  }

  /** The same, for a call that can be stopped. */
  private stoppable<T, P>(method: string, args: unknown[], listener: (value: P) => void, stoppable = true): Stoppable<T> {
    const number = ++lastNumber;
    listeners.set(number, listener as (value: never) => void);
    const going = ask({ op: "clientTelling", method, args, listener: number, stoppable }) as Promise<T>;
    return {
      done: going.finally(() => listeners.delete(number)),
      stop: () => ask({ op: "stop", listener: number }) as Promise<boolean>,
    };
  }

  /** "Try again" for a room where sending to several went wrong: what waits there of it (`SentTo.waiting`) is sent once more, in its place. */
  sendAgain(roomId: string, waiting: string[]): Promise<SentTo> {
    return this.call("sendAgain", [roomId, waiting]);
  }

  /** Starts sharing the user's place in a room for `minutes` (live location). */
  startSharingLocation(roomId: string, minutes: number): Promise<void> {
    return this.call("startSharingLocation", [roomId, minutes]);
  }

  /** Tells a room where the user is now, in a share going on there. */
  shareLocationNow(roomId: string, latitude: number, longitude: number, uncertainty?: number): Promise<void> {
    return this.call("shareLocationNow", [roomId, latitude, longitude, uncertainty]);
  }

  /** Stops sharing the user's place in a room. */
  stopSharingLocation(roomId: string): Promise<void> {
    return this.call("stopSharingLocation", [roomId]);
  }

  /** The rooms the user shares their place in now, and until when. */
  sharingLocation(): Promise<LocationShare[]> {
    return this.call("sharingLocation", []);
  }

  /** Someone's status (the user's own too), or null. */
  statusOf(userId: string): Promise<Status | null> {
    return this.call("statusOf", [userId]);
  }

  /** Sets the user's own status, or with null takes it away. */
  setStatus(status: Status | null): Promise<void> {
    return this.call("setStatus", [status]);
  }

  onSyncState(listener: (state: SyncState) => void): () => void {
    return listen("subscribeSyncState", listener);
  }

  /**
   * What the server lets the account do, now and on every change: all it lets any account
   * do, or suspended (it reads, but does not send, react, join, invite, change its profile or
   * upload), or locked (nothing but signing out; the session is kept for after the lock).
   */
  onAccountState(listener: (state: AccountState) => void): () => void {
    return listen("subscribeAccountState", listener);
  }

  /**
   * Whether the app is catching up with the server, now and on every change: it syncs, and
   * has not yet brought what happened while it was away (the page just opened, or back
   * from being offline). Offline is not catching up: `onSyncState` says so.
   */
  onCatchingUp(listener: (catchingUp: boolean) => void): () => void {
    return listen("subscribeCatchingUp", listener);
  }

  /**
   * Resolves once the app has caught up with the server and has put away what came, to
   * whether it has: when to repeat a search whose results say `behind`.
   */
  caughtUp(): Promise<boolean> {
    return this.call("caughtUp");
  }

  /** The bytes of an attachment; `source` is the `source` or `thumbnail` of a media item. */
  media(source: string, fresh = false): Promise<Uint8Array> {
    return this.call("media", [source, fresh]);
  }

  /** The bytes of a small square version of an `mxc://` picture, such as an avatar. */
  avatar(mxcUri: string, size: number): Promise<Uint8Array> {
    return this.call("avatar", [mxcUri, size]);
  }

  /** The user's own name and picture. */
  profile(): Promise<Person> {
    return this.call("profile");
  }

  setDisplayName(name: string): Promise<void> {
    return this.call("setDisplayName", [name]);
  }

  /**
   * Uploads a picture as the user's avatar; resolves to its `mxc://` URI. The bytes are
   * handed over to the core: `bytes` is empty afterwards.
   */
  setAvatar(mime: string, bytes: Uint8Array): Promise<string> {
    return this.call("setAvatar", [mime, bytes], [bytes.buffer]);
  }

  onSecurity(listener: (security: Security) => void): () => void {
    return listen("subscribeSecurity", listener);
  }

  onVerification(listener: (verification: Verification) => void): () => void {
    return listen("subscribeVerification", listener);
  }

  /** Asks the account's other devices to compare emoji with this one. */
  requestVerification(): Promise<void> {
    return this.call("requestVerification");
  }

  /** The account's devices, this one first, now and whenever the list changes. */
  onDevices(listener: (devices: Device[]) => void): () => void {
    return listen("subscribeDevices", listener);
  }

  /** Offers to verify one of the account's other devices, by a code or the emoji. */
  requestVerificationOf(deviceId: string): Promise<void> {
    return this.call("requestVerificationOf", [deviceId]);
  }

  /**
   * Asks another person to verify with this account; they accept in their own app. The request travels in the direct chat with them, started if needed.
   */
  requestVerificationOfPerson(userId: string): Promise<void> {
    return this.call("requestVerificationOfPerson", [userId]);
  }

  /** Signs other devices of the account out, all at once; the server wants the account's password. */
  signOutDevices(deviceIds: string[], password: string): Promise<void> {
    return this.call("signOutDevices", [deviceIds, password]);
  }

  /** Accepts another device's request to verify. */
  acceptVerification(): Promise<void> {
    return this.call("acceptVerification");
  }

  /** With the choice between a code and the emoji on screen: the emoji, on both devices. */
  compareEmojiInstead(): Promise<void> {
    return this.call("compareEmojiInstead");
  }

  /** The other device says it worked, now that it has scanned the code shown here. */
  confirmCodeScanned(): Promise<void> {
    return this.call("confirmCodeScanned");
  }

  /** The other device does not say so: another one may have scanned the code. */
  denyCodeScanned(): Promise<void> {
    return this.call("denyCodeScanned");
  }

  /**
   * Whether this device can scan a code that another one shows. A browser does not: for the
   * tests, which hand a code in (`Comparison`).
   */
  setScansCodes(can: boolean): Promise<void> {
    return this.call("setScansCodes", [can]);
  }

  /** A code scanned to verify with; `false` if it has nothing to do with this. */
  scanVerificationCode(code: Uint8Array): Promise<boolean> {
    return this.call("scanVerificationCode", [code]);
  }

  /** The user says both devices show the same. */
  confirmVerification(): Promise<void> {
    return this.call("confirmVerification");
  }

  /** The user says the devices show different things. */
  rejectVerification(): Promise<void> {
    return this.call("rejectVerification");
  }

  /** Cancels a verification that is going on and clears its outcome. */
  endVerification(): Promise<void> {
    return this.call("endVerification");
  }

  /** Creates a recovery key; it must be shown to the user, who has to keep it. */
  newRecoveryKey(): Promise<string> {
    return this.call("newRecoveryKey");
  }

  /** Verifies this device with the recovery key and unlocks the message history. */
  recover(recoveryKey: string): Promise<void> {
    return this.call("recover", [recoveryKey]);
  }

  /** What signing this device out would cost, for the question asked before it. */
  signOutRisk(): Promise<SignOutRisk> {
    return this.call("signOutRisk");
  }

  /** Whether this is the account's recovery key; it is checked, not used. */
  checkRecoveryKey(recoveryKey: string): Promise<boolean> {
    return this.call("checkRecoveryKey", [recoveryKey]);
  }

  /**
   * Begins giving the account a new identity, when no recovery key and no other device is
   * left to prove the old one with; resolves to what it waits for, if anything.
   */
  resetIdentity(): Promise<IdentityReset> {
    return this.call("resetIdentity");
  }

  /** Finishes a reset of the identity: with the password, or once approved at the server's page. */
  confirmIdentityReset(password?: string): Promise<void> {
    return this.call("confirmIdentityReset", [password ?? null]);
  }

  /** Gives up a reset of the identity that waited. */
  cancelIdentityReset(): Promise<void> {
    return this.call("cancelIdentityReset");
  }

  /** The room list, its first rooms and whether there are more, now and on every change. */
  watchRooms(listener: (list: RoomList) => void, filters?: RoomListFilter[], roomIds?: string[], query = ""): WatchedRooms {
    const { number, started, stop } = filters === undefined
      ? listening("subscribeRooms", listener)
      : listening("subscribeFilteredRooms", listener, [filters, roomIds ?? null, query]);
    const call = (method: string, args: unknown[] = []) =>
      void started
        .then(() => ask({ op: "subscription", listener: number, method, args }))
        .catch((e) => console.warn(`the room list did not take ${method}`, e));
    return {
      find: (text) => call("find", [text]),
      setFilter: (filters, roomIds) => call("setFilter", [filters, roomIds ?? null]),
      showMore: () => call("showMore"),
      stop,
    };
  }

  /**
   * Joins the call of a room, or starts it. The listener hears what happens in it: our
   * own standing, who is in it, the keys media is encrypted with, and its end. Rejects
   * when the call cannot be joined at all. The media is the page's own to see to.
   */
  async joinCall(roomId: string, listener: (update: CallUpdate) => void): Promise<JoinedCall> {
    return this.openCall("joinCall", [roomId], listener);
  }

  /** The encrypted conversation with just this person, for a call to them; where there is none, a new one with `make`, else none. */
  async directCallRoom(userId: string, make: boolean): Promise<string | undefined> {
    return (await this.call<string | null | undefined>("directCallRoom", [userId, make])) ?? undefined;
  }

  /** Calls one person, as `joinCall` joins, but only where the room is (still) an encrypted conversation with just them. */
  joinPersonCall(roomId: string, userId: string, video: boolean, listener: (update: CallUpdate) => void): Promise<JoinedCall> {
    return this.openCall("joinPersonCall", [roomId, userId, video], listener);
  }

  private async openCall(method: "joinCall" | "joinPersonCall", args: (string | boolean)[], listener: (update: CallUpdate) => void): Promise<JoinedCall> {
    const number = ++lastNumber;
    listeners.set(number, listener as (value: unknown) => void);
    try {
      await ask({ op: "subscribe", method, args, listener: number });
    } catch (e) {
      listeners.delete(number);
      throw e;
    }
    const call = <T>(method: string, args: unknown[] = []) => ask<T>({ op: "subscription", listener: number, method, args });
    return {
      ownSfu: () => call<CallSfu>("ownSfu"),
      sfuOf: async (memberId) => (await call<CallSfu | null>("sfuOf", [memberId])) ?? undefined,
      atSfu: (identities) => void call("atSfu", [identities]).catch(() => undefined),
      setHand: (raised) => call("setHand", [raised]),
      react: (emoji) => call("react", [emoji]),
      leave: () => void call("leave").catch(() => undefined),
      close: () => {
        listeners.delete(number);
        void ask({ op: "unsubscribe", listener: number });
      },
    };
  }

  /** Messages and invitations to announce to the user, as they arrive from now on. */
  onAnnouncement(listener: (announcement: Announcement) => void): () => void {
    return listen("subscribeAnnouncements", listener);
  }

  /**
   * The calls the user is being rung for or told of: those that are on now, and again
   * whenever that changes. One that is over is no longer among them.
   */
  onRings(listener: (rings: Ring[]) => void): () => void {
    return listen("subscribeRings", listener);
  }

  /** Each call the user was rung for and did not answer: the one who called gave up, or the ring was over. */
  onMissedCall(listener: (ring: Ring) => void): () => void {
    return listen("subscribeMissedCalls", listener);
  }

  /** Takes the ring of a room away, as when it is answered, without a word to anyone. */
  dismissRing(roomId: string): Promise<void> {
    return this.call("dismissRing", [roomId]);
  }

  /** Declines the ring of a room: the one who called is told, as are the user's other devices. */
  declineRing(roomId: string): Promise<void> {
    return this.call("declineRing", [roomId]);
  }

  /** What the user may add to a room's conversation (write, react), now and whenever its power levels change. */
  onPosting(roomId: string, listener: (posting: Posting) => void): () => void {
    return listen("subscribePosting", listener, [roomId]);
  }

  /** Who is typing in a room, without the user, whenever that changes. */
  onTyping(roomId: string, listener: (people: Person[]) => void): () => void {
    return listen("subscribeTyping", listener, [roomId]);
  }

  /** The people in a room whose identity changed, the user left out, whenever that changes; nobody until then. */
  onIdentityChanges(roomId: string, listener: (changed: IdentityChange[]) => void): () => void {
    return listen("subscribeIdentityChanges", listener, [roomId]);
  }

  /** Takes note of someone's new identity: the warning about it goes. */
  acceptIdentity(userId: string): Promise<void> {
    return this.call("acceptIdentity", [userId]);
  }

  /** Withdraws the verification of someone whose identity changed after it. */
  withdrawVerification(userId: string): Promise<void> {
    return this.call("withdrawVerification", [userId]);
  }

  /** Tells a room that the user is typing, or has stopped. */
  setTyping(roomId: string, typing: boolean): Promise<void> {
    return this.call("setTyping", [roomId, typing]);
  }

  /** A room's name, topic, members and what the user may change, now and on every change. */
  onRoomDetails(roomId: string, listener: (details: RoomDetails) => void): () => void {
    return listen("subscribeRoomDetails", listener, [roomId]);
  }

  /** Gives a room a name, or with an empty one takes its name away. */
  setRoomName(roomId: string, name: string): Promise<void> {
    return this.call("setRoomName", [roomId, name]);
  }

  /** Gives a room a picture. The bytes are handed over to the core. */
  setRoomPicture(roomId: string, mime: string, bytes: Uint8Array): Promise<void> {
    return this.call("setRoomPicture", [roomId, mime, bytes], [bytes.buffer]);
  }

  /** Says what a room is about; an empty topic clears it. */
  setRoomTopic(roomId: string, topic: string): Promise<void> {
    return this.call("setRoomTopic", [roomId, topic]);
  }

  /** Takes someone out of a room, or takes back their invitation to it. */
  removeMember(roomId: string, userId: string): Promise<void> {
    return this.call("removeMember", [roomId, userId]);
  }

  /** Bans someone from a room: out of it, and not able to come back. */
  banMember(roomId: string, userId: string, reason?: string): Promise<void> {
    return this.call("banMember", [roomId, userId, reason]);
  }

  /** Lifts a ban. */
  unbanMember(roomId: string, userId: string): Promise<void> {
    return this.call("unbanMember", [roomId, userId]);
  }

  /**
   * Does what was written in a room if it is a command such as `/invite`, `/topic` or
   * `/join`. With `done` false it is a message, still to be sent.
   */
  runCommand(roomId: string, text: string): Promise<Commanded> {
    return this.call("runCommand", [roomId, text]);
  }

  /**
   * How the user keeps a room: favourite, marked unread, how much they hear of it (`notifying`
   * null while this device does not know yet: asked again when `onHearing` tells of the rules).
   */
  tending(roomId: string): Promise<Tending> {
    return this.call("tending", [roomId]);
  }

  /** Whether the user may delete what others wrote in a room. */
  mayDeleteOthers(roomId: string): Promise<boolean> {
    return this.call("mayDeleteOthers", [roomId]);
  }

  /**
   * The rooms a homeserver lists as public: those that hold `sought` in their name, topic
   * or address, or the first of all. `server` names another homeserver to ask about.
   */
  publicRooms(sought?: string, server?: string): Promise<PublicRoom[]> {
    return this.call("publicRooms", [sought, server]);
  }

  /** Whether the room directory shows rooms marked for adults, kept with the account. */
  adultRoomsShown(): Promise<boolean> {
    return this.call("adultRoomsShown");
  }

  /** Shows rooms marked for adults in the directory, or leaves them out, on every device. */
  setAdultRoomsShown(shown: boolean): Promise<void> {
    return this.call("setAdultRoomsShown", [shown]);
  }

  /** How a room is run, and what of that the user may change, now and on every change. */
  onRoomSettings(roomId: string, listener: (settings: RoomSettings) => void): () => void {
    return listen("subscribeRoomSettings", listener, [roomId]);
  }

  /** How a room is run, and what of that the user may change. */
  roomSettings(roomId: string): Promise<RoomSettings> {
    return this.call("roomSettings", [roomId]);
  }

  /** For developer mode: a room's version, creator, state and account data, as JSON. */
  roomSources(roomId: string): Promise<RoomSources> {
    return this.call("roomSources", [roomId]);
  }

  /** Says who may come into a room. */
  setJoining(roomId: string, joining: Joining): Promise<void> {
    return this.call("setJoining", [roomId, joining]);
  }

  /** Says who may read what was said in a room before; it holds for what is said from now on. */
  setHistory(roomId: string, history: History): Promise<void> {
    return this.call("setHistory", [roomId, history]);
  }

  /** Gives a room an address such as `#pottery:example.org`, or takes it away with none. */
  setAddress(roomId: string, address?: string): Promise<void> {
    return this.call("setAddress", [roomId, address]);
  }

  /** Has the homeserver list a room for anyone to find, or not. */
  setListed(roomId: string, listed: boolean): Promise<void> {
    return this.call("setListed", [roomId, listed]);
  }

  /** Switches encryption on in a room. It cannot be switched off again. */
  encryptRoom(roomId: string): Promise<void> {
    return this.call("encryptRoom", [roomId]);
  }

  /** Says which role it takes to do each thing in a room: what differs from `before`, the roles as they were shown, is written. */
  setLevels(roomId: string, before: Levels, levels: Levels): Promise<void> {
    return this.call("setLevels", [roomId, before, levels]);
  }

  /** Puts what it takes to do each thing in a room back to what it usually takes. Who has which role stays. */
  resetLevels(roomId: string): Promise<void> {
    return this.call("resetLevels", [roomId]);
  }

  /** Gives someone in a room a role: member, moderator or admin. */
  setRole(roomId: string, userId: string, role: Role): Promise<void> {
    return this.call("setRole", [roomId, userId, role]);
  }

  /** What a room keeps pinned, the one pinned last first, and whether the user may change that. */
  pins(roomId: string): Promise<Pins> {
    return this.call("pins", [roomId]);
  }

  /** Tells when to ask for the pins again, initially and when the list of ignored people changes. */
  onPinVisibility(listener: (revision: number) => void): () => void {
    return listen("subscribePinVisibility", listener);
  }

  /**
   * Tells when to ask for a room's pins again for what happened in it: another message is pinned,
   * or one of them was deleted or corrected, however far back it lies.
   */
  onPinChanges(roomId: string, listener: (number: number) => void): () => void {
    return listen("subscribePinChanges", listener, [roomId]);
  }

  /**
   * Has the homeserver wake this device through a push gateway; `account`, a tag of the app's
   * own for this account, comes back with every push through it. (A browser uses `setWebPusher`.)
   */
  setPusher(gateway: string, appId: string, pushkey: string, deviceName: string, language: string, account?: string): Promise<void> {
    return this.call("setPusher", [gateway, appId, pushkey, deviceName, language, account ?? null]);
  }

  /**
   * Has the homeserver wake this browser through a push gateway, with Web Push: for the
   * subscription of the browser's push service at `endpoint`, with its keys `p256dh` (the
   * pusher's key) and `auth`, in base64url. The names of the room and of who wrote are passed
   * on, for the notification; never what was said.
   */
  setWebPusher(
    gateway: string,
    appId: string,
    endpoint: string,
    p256dh: string,
    auth: string,
    deviceName: string,
    language: string,
  ): Promise<void> {
    return this.call("setWebPusher", [gateway, appId, endpoint, p256dh, auth, deviceName, language]);
  }

  /** Whether the homeserver lists this device's pusher, and so would wake it. */
  hasPusher(appId: string, pushkey: string): Promise<boolean> {
    return this.call("hasPusher", [appId, pushkey]);
  }

  /** Stops the homeserver waking this device through that key. */
  removePusher(appId: string, pushkey: string): Promise<void> {
    return this.call("removePusher", [appId, pushkey]);
  }

  /** Pins a message of a room, or takes it off the pinned ones. */
  setPinned(roomId: string, eventId: string, pinned: boolean): Promise<void> {
    return this.call("setPinned", [roomId, eventId, pinned]);
  }

  /**
   * Where a link leads, if it is a link to a person, a room or a message in Matrix
   * (`https://matrix.to/#/…` or `matrix:…`); null for any other link.
   */
  linkTarget(link: string): Promise<LinkTarget | null> {
    return this.call("linkTarget", [link]);
  }

  /** Moving pictures at Giphy for what is sought, or the ones much used there right now. */
  gifSearch(key: string, sought: string): Promise<Gif[]> {
    return this.call("gifSearch", [key, sought]);
  }

  /** The bytes of a picture at Giphy: a small one to choose by, or the one to send. */
  gifBytes(url: string): Promise<Uint8Array> {
    return this.call("gifBytes", [url]);
  }

  /**
   * The packs of pictures that can be sent as stickers in a room: its own, those of other
   * rooms that the user has switched on for everywhere, and one kept with the account.
   */
  imagePacks(roomId: string): Promise<ImagePack[]> {
    return this.call("imagePacks", [roomId]);
  }

  /** The threads of a room, those with the latest answers first. */
  /** What the user tells others: read receipts for everyone, and being seen online. */
  privacy(): Promise<Privacy> {
    return this.call("privacy");
  }

  /** Changes what the user tells others, on every smaltino device of the account. */
  setPrivacy(privacy: Privacy): Promise<void> {
    return this.call("setPrivacy", [privacy]);
  }

  /** How present someone is; null where their server will not say. */
  presenceOf(userId: string): Promise<Presence | null> {
    return this.call("presenceOf", [userId]);
  }

  roomThreads(roomId: string): Promise<RoomThread[]> {
    return this.call("roomThreads", [roomId]);
  }

  /** The packs of emoji of one's own (custom emoji) that can be written in a room, as `:name:`, or reacted with. */
  emoticonPacks(roomId: string): Promise<ImagePack[]> {
    return this.call("emoticonPacks", [roomId]);
  }

  emojiPermissions(roomId: string): Promise<EmojiPermissions> {
    return this.call("emojiPermissions", [roomId]);
  }

  previewEmojiZip(roomId: string, bytes: Uint8Array): Promise<EmojiZipPreview> {
    return this.call("previewEmojiZip", [roomId, bytes]);
  }

  previewEmojiFiles(roomId: string, files: EmojiFile[]): Promise<EmojiZipPreview> {
    return this.call("previewEmojiFiles", [roomId, files]);
  }

  async exportEmojiZip(roomId: string | null, key: string): Promise<Uint8Array> {
    // Another tab can sign out or change accounts while the pictures are loading.
    const current = () => !adding() && !signInAgainOf(this.userId) && keptStoreOf(this.userId) === this.device.storeName
      && accounts().some((account) => account.active && account.userId === this.userId);
    if (!current()) throw new Error("Inactive account");
    const bytes = await this.call<Uint8Array>("exportEmojiZip", [roomId, key]);
    if (!current()) throw new Error("Inactive account");
    return bytes;
  }

  importEmojiZip(roomId: string, packName: string, bytes: Uint8Array, names: string[]): Promise<number> {
    return this.call("importEmojiZip", [roomId, packName, bytes, names]);
  }

  importEmojiFiles(roomId: string, packName: string, files: EmojiFile[], names: string[]): Promise<number> {
    return this.call("importEmojiFiles", [roomId, packName, files, names]);
  }

  /**
   * The packs a room holds itself, each with all its pictures (emoji and stickers alike), for
   * its info, and whether the user may change them.
   */
  roomPacks(roomId: string): Promise<HeldPacks> {
    return this.call("roomPacks", [roomId]);
  }

  /** Makes a pack in a room, with no pictures yet; resolves to its key. */
  makePack(roomId: string, details: PackDetails): Promise<string> {
    return this.call("makePack", [roomId, details]);
  }

  /** Uploads a picture to stand for a pack; resolves to its `mxc://` address, for `PackDetails`. */
  uploadPackPicture(roomId: string, bytes: Uint8Array): Promise<string> {
    return this.call("uploadPackPicture", [roomId, bytes], [bytes.buffer]);
  }

  /** Changes what a pack says of itself, not its pictures. */
  changePack(roomId: string, key: string, details: PackDetails): Promise<void> {
    return this.call("changePack", [roomId, key, details]);
  }

  /** Deletes a pack of a room, for everyone. */
  deletePack(roomId: string, key: string): Promise<void> {
    return this.call("deletePack", [roomId, key]);
  }

  /** The room behind a link with its packs, as far as they can be seen. Joins nothing. */
  packsBehind(link: string): Promise<LinkedPacks> {
    return this.call("packsBehind", [link]);
  }

  /** Has packs of a room the user is in with them in every room, by their keys. */
  addPacks(roomId: string, keys: string[]): Promise<void> {
    return this.call("addPacks", [roomId, keys]);
  }

  /**
   * The name of the server that would be asked for its emoji, by what was typed so far;
   * undefined where that is no server's. Asks nothing.
   */
  emojiServer(typed: string): Promise<string | undefined> {
    return this.call("emojiServer", [typed]);
  }

  /** The emoji of a Mastodon server, asked of it: it sees this browser's network address. */
  serverEmoji(server: string): Promise<ServerEmojiList> {
    return this.call("serverEmoji", [server]);
  }

  /** The picture of one of them. */
  serverEmojiPicture(url: string): Promise<Uint8Array> {
    return this.call("serverEmojiPicture", [url]);
  }

  /**
   * Takes some of them along: into a new pack of a room, or into the user's own (no room).
   * Stopped as long as not all pictures are there, it writes nothing.
   */
  bringServerEmoji(roomId: string | undefined, title: string, server: string, emoji: ServerEmoji[], onProgress: (progress: Bringing) => void): Stoppable<Brought> {
    return this.stoppable("bringServerEmoji", [roomId, title, server, emoji], onProgress);
  }

  /** The sticker pack behind a link of Signal's, asked of it: it sees this browser's network address. */
  signalPack(link: string): Promise<SignalPack> {
    return this.call("signalPack", [link]);
  }

  /** The picture of one of its stickers. */
  signalSticker(link: string, id: number): Promise<Uint8Array> {
    return this.call("signalSticker", [link, id]);
  }

  /** Makes a pack of it: a new one of a room, or in the user's own (no room). Stopped: as `bringServerEmoji`. */
  bringSignalPack(roomId: string | undefined, title: string, link: string, onProgress: (progress: Bringing) => void): Stoppable<Brought> {
    return this.stoppable("bringSignalPack", [roomId, title, link], onProgress);
  }

  /**
   * Uploads a picture into a pack of a room; resolves to the name it got there. The core makes a
   * large one smaller; one that cannot go into a pack fails as `PictureRefused`, in words that
   * name its file.
   */
  addToPack(roomId: string, key: string, picture: PictureForPack, usage: PackUse = "both"): Promise<string> {
    return this.call("addToPack", [roomId, key, picture.name, picture.bytes, usage, picture.file], [picture.bytes.buffer]);
  }

  /** As `addToPack`, beside the pictures that are there: a name that is taken gets a number. Resolves to the name it got. */
  fillPack(roomId: string, key: string, picture: PictureForPack): Promise<string> {
    return this.call("fillPack", [roomId, key, picture.name, picture.bytes, picture.file], [picture.bytes.buffer]);
  }

  /**
   * What goes of a picture in a message, or as someone's or a room's own: all of the picture,
   * and nothing else that its file says (where it was taken, by which camera). Written anew
   * where its file is damaged; what cannot be, or moves, fails as `PictureRefused`, in words
   * that name it by its `name`. (The bytes are not handed over: of a kind that the core does
   * not look after, "other", they are still the page's.)
   */
  pictureForMessage(file: Uint8Array, name: string): Promise<PictureForMessage> {
    return this.call("pictureForMessage", [file, name]);
  }

  /** Uploads a picture, for a pack; resolves to what the pack is to hold of it (`putInOwnPack`). Made smaller or refused as by `addToPack`. */
  uploadForPack(picture: PictureForPack): Promise<PackImage> {
    return this.call("uploadForPack", [picture.name, picture.bytes, picture.file], [picture.bytes.buffer]);
  }

  /**
   * Puts uploaded pictures into the user's own pack, which is kept in a private room of theirs
   * that no list has, and is with them in every room; `attribution` says whom they are owed to.
   */
  putInOwnPack(images: PackImage[], attribution?: string, usage: PackUse = "both"): Promise<void> {
    return this.call("putInOwnPack", [images, attribution, usage]);
  }

  /** Takes a picture out of the user's own pack. */
  removeFromOwnPack(name: string): Promise<void> {
    return this.call("removeFromOwnPack", [name]);
  }

  /** Takes a picture out of a pack of a room. */
  removeFromPack(roomId: string, key: string, name: string): Promise<void> {
    return this.call("removeFromPack", [roomId, key, name]);
  }

  /** Has a pack of a room with the user in every room, or only in its own. */
  setPackEverywhere(roomId: string, key: string, on: boolean): Promise<void> {
    return this.call("setPackEverywhere", [roomId, key, on]);
  }

  /** The rooms of a space, and of the spaces inside it: also those not joined yet. */
  spaceRooms(spaceId: string): Promise<PublicRoom[]> {
    return this.call("spaceRooms", [spaceId]);
  }

  /**
   * What a space holds itself: its rooms and the spaces in it, a part at a time. `more` is
   * what the part before said the next is asked for with; an old one is refused, and the
   * space is then read anew.
   */
  spaceHome(spaceId: string, more?: string): Promise<SpaceHome> {
    return this.call("spaceHome", [spaceId, more]);
  }

  /** Lists a room the user is in already in a space, one of spacesToAddTo. Who may join it stays as it is. */
  addRoomToSpace(spaceId: string, roomId: string): Promise<void> {
    return this.call("addRoomToSpace", [spaceId, roomId]);
  }

  /** Takes a room or a space out of a space, one of spacesToAddTo. Whoever is in it stays in it. */
  removeRoomFromSpace(spaceId: string, roomId: string): Promise<void> {
    return this.call("removeRoomFromSpace", [spaceId, roomId]);
  }

  /** What leaving a space would mean, and what can be left along with it. Nothing is left by asking. */
  spaceLeaving(spaceId: string): Promise<SpaceLeaving> {
    return this.call("spaceLeaving", [spaceId]);
  }

  /** Leaves a space, and with it exactly the rooms given, of those spaceLeaving named. */
  leaveSpace(spaceId: string, roomIds: string[]): Promise<SpaceDeparture> {
    return this.call("leaveSpace", [spaceId, roomIds]);
  }

  /** Joins a room by its address (`#room:server`) or ID, and resolves to its ID. */
  join(address: string): Promise<string> {
    return this.call("join", [address]);
  }

  /** Where the account is managed, for one that signs in at its server's own page; nothing for an account with a password here. */
  accountPage(): Promise<string | undefined> {
    return this.call("accountPage");
  }

  /** The account's email addresses, and whether the server lets them be changed here. */
  emailAddresses(): Promise<EmailAddresses> {
    return this.call("emailAddresses", []);
  }

  /** Has the server mail a code to `address`, to add it to the account; again for the same address, it mails again. */
  sendEmailCode(address: string): Promise<void> {
    return this.call("sendEmailCode", [address]);
  }

  /**
   * Puts `address` on the account, after its mail: with the `code` from it, or, without one,
   * once its link was opened; and the user's `password`.
   */
  addEmail(address: string, code: string | null, password: string): Promise<void> {
    return this.call("addEmail", [address, code, password]);
  }

  /** Takes `address` off the account. */
  removeEmail(address: string): Promise<void> {
    return this.call("removeEmail", [address]);
  }

  /** Gives the account a new password, after the one it has now. */
  changePassword(old: string, password: string): Promise<void> {
    return this.call("changePassword", [old, password]);
  }

  /** Deletes the account for good, after its password; `erase` asks the server to forget what it sent too. */
  deleteAccount(password: string, erase: boolean): Promise<void> {
    return this.call("deleteAccount", [password, erase]);
  }

  /**
   * Reports someone to those who run the homeserver, with why. Resolves to false where the
   * server does not take reports of people (before Matrix 1.14).
   */
  reportPerson(userId: string, reason: string): Promise<boolean> {
    return this.call("reportPerson", [userId, reason]);
  }

  /** Reports a whole room to those who run the homeserver, with why. */
  reportRoom(roomId: string, reason: string): Promise<void> {
    return this.call("reportRoom", [roomId, reason]);
  }

  /** False means the report succeeded but the decline was not confirmed. */
  reportAndDecline(roomId: string, reason: string): Promise<boolean> {
    return this.call("reportAndDecline", [roomId, reason]);
  }

  /** Declines an invitation and ignores who sent it. */
  async declineAndIgnore(roomId: string): Promise<void> {
    await this.call("declineAndIgnore", [roomId]);
    for (const listener of this.ignoreListeners) listener();
  }

  /** What can be told of a room before it is joined, by its address or ID. */
  roomPreview(address: string): Promise<RoomPreview> {
    return this.call("roomPreview", [address]);
  }

  /** What the user hears of across the account. */
  hearing(): Promise<Hearing> {
    return this.call("hearing");
  }

  /** Chooses what is heard of in conversations of two (`oneToOne`) or in groups; resolves to all of it as it now stands. */
  setDefaultHearing(oneToOne: boolean, how: Notifying): Promise<Hearing> {
    return this.call("setDefaultHearing", [oneToOne, how]);
  }

  /** Whether messages to everyone in a room ("@room") are heard of. */
  setRoomMentionsHeard(on: boolean): Promise<Hearing> {
    return this.call("setRoomMentionsHeard", [on]);
  }

  /** Whether invitations are heard of. */
  setInvitationsHeard(on: boolean): Promise<Hearing> {
    return this.call("setInvitationsHeard", [on]);
  }

  /** Adds a word that is heard of wherever it is said. */
  addKeyword(keyword: string): Promise<Hearing> {
    return this.call("addKeyword", [keyword]);
  }

  /** Takes a word out of those that are heard of. */
  removeKeyword(keyword: string): Promise<Hearing> {
    return this.call("removeKeyword", [keyword]);
  }

  /** Slaps someone in a room around a bit with a large trout, as mIRC had it. */
  slap(roomId: string, userId: string): Promise<void> {
    return this.call("slap", [roomId, userId]);
  }

  private readonly ignoreListeners = new Set<() => void>();

  /** A change made here to the people ignored, once the core has finished it. */
  onIgnoreChange(listener: () => void): () => void {
    this.ignoreListeners.add(listener);
    return () => this.ignoreListeners.delete(listener);
  }

  /** Ignores someone in every room, or stops ignoring them. */
  async setIgnored(userId: string, ignored: boolean): Promise<void> {
    await this.call("setIgnored", [userId, ignored]);
    for (const listener of this.ignoreListeners) listener();
  }

  /** The people the user ignores, by name; to be asked again after `setIgnored`. */
  ignoredPeople(): Promise<Person[]> {
    return this.call("ignoredPeople");
  }

  /** Puts a room among the favourites, or takes it out. */
  setFavourite(roomId: string, favourite: boolean): Promise<void> {
    return this.call("setFavourite", [roomId, favourite]);
  }

  /** How the user wants pictures (hiding them from strangers), kept with the account. */
  pictureRules(): Promise<PictureRules> {
    return this.call("pictureRules", []);
  }

  /** When pictures and videos in conversations show by themselves, for every device. */
  setMediaShown(media: ShowMedia): Promise<PictureRules> {
    return this.call("setMediaShown", [media]);
  }

  /** Whether invitations show the pictures of the room and of who invited. */
  setInvitePictures(shown: boolean): Promise<PictureRules> {
    return this.call("setInvitePictures", [shown]);
  }

  /** What the user hears of across the account, now and on every change. */
  onHearing(listener: (hearing: Hearing) => void): () => void {
    return listen("subscribeHearing", listener);
  }

  /** How the user wants pictures, now and on every change. */
  onPictureRules(listener: (rules: PictureRules) => void): () => void {
    return listen("subscribePictureRules", listener);
  }

  /** The user's own lists of conversations, now and on every change, also of what is unread in them. */
  onOwnLists(listener: (lists: OwnList[]) => void): () => void {
    return listen("subscribeOwnLists", listener);
  }

  /** Makes a list with nothing in it yet; its name comes back as it is kept. */
  makeOwnList(name: string): Promise<string> {
    return this.call("makeOwnList", [name]);
  }

  /** Gives a list another name; it comes back as it is kept. */
  renameOwnList(name: string, to: string): Promise<string> {
    return this.call("renameOwnList", [name, to]);
  }

  /** Deletes a list; its conversations stay as they are. */
  deleteOwnList(name: string): Promise<void> {
    return this.call("deleteOwnList", [name]);
  }

  /** Puts the lists in this order. */
  orderOwnLists(names: string[]): Promise<void> {
    return this.call("orderOwnLists", [names]);
  }

  /** Has a list hold `chosen` of the conversations that were `shown` to choose from; the others stay as they are. */
  chooseInOwnList(name: string, shown: string[], chosen: string[]): Promise<void> {
    return this.call("chooseInOwnList", [name, shown, chosen]);
  }

  /** The theme chosen for the account, as this device knows it. */
  themeChoice(): Promise<ThemeChoice> {
    return this.call("themeChoice", []);
  }

  /** Chooses the theme for every device of the account. */
  setThemeChoice(choice: ThemeChoice): Promise<void> {
    return this.call("setThemeChoice", [choice]);
  }

  /** The theme chosen for the account, now and on every change (from any device). */
  onThemeChoice(listener: (choice: ThemeChoice) => void): () => void {
    return listen("subscribeThemeChoice", listener);
  }

  /** The account's picks in order of frequency. Only null permits a local fallback. */
  recentEmoji(): Promise<string[] | null> {
    return this.call("recentEmoji", []);
  }

  /** Tells the account that an emoji was picked, so every device offers it first. */
  emojiPicked(emoji: string): Promise<void> {
    return this.call("emojiPicked", [emoji]);
  }

  /** The rooms the user has left or was banned from, as this device knows them; not those forgotten. */
  leftRooms(): Promise<LeftRoom[]> {
    return this.call("leftRooms", []);
  }

  /** Forgets a room the user is no longer in: the server lets go of it, and it is no longer listed. */
  forgetRoom(roomId: string): Promise<void> {
    return this.call<void>("forgetRoom", [roomId]).then(() => forgetLaidReady(this.userId, roomId));
  }

  /** Puts a room aside as of low priority, last in the list, or takes it back. */
  setLowPriority(roomId: string, low: boolean): Promise<void> {
    return this.call("setLowPriority", [roomId, low]);
  }

  /** Marks a room as unread, or as read. */
  markRoomUnread(roomId: string, unread: boolean): Promise<void> {
    return this.call("markRoomUnread", [roomId, unread]);
  }

  /**
   * Chooses how much of a room the user is told about. Done once this device has the choice back
   * from the server; rejected if it has not come back in time (the server has it, and `onHearing`
   * tells when it comes).
   */
  setNotifying(roomId: string, how: Notifying): Promise<void> {
    return this.call("setNotifying", [roomId, how]);
  }

  /** Removes the room's own choice and returns the inherited notification mode after sync. */
  resetNotifying(roomId: string): Promise<Notifying> {
    return this.call("resetNotifying", [roomId]);
  }

  /**
   * Hears of a muted room again, as the user's general settings have a room of its kind (or
   * every message, where those mute it too), as Element X's "Unmute" does: resolves to how much
   * is heard of it now. Done, as `setNotifying` is, once this device has it back.
   */
  unmuteRoom(roomId: string): Promise<Notifying> {
    return this.call("unmuteRoom", [roomId]);
  }

  /** How someone stands to a room, whether they are in it or not. */
  standing(roomId: string, userId: string): Promise<Standing> {
    return this.call("standing", [roomId, userId]);
  }

  /**
   * The thread a message was said in, by the event ID of the message it hangs under;
   * nothing for what was said in the room itself.
   */
  async threadOf(roomId: string, eventId: string): Promise<string | undefined> {
    return (await this.call<string | null | undefined>("threadOf", [roomId, eventId])) ?? undefined;
  }

  /**
   * Opens a room, or with `thread` (the event ID of a message) the thread under that
   * message: the message itself and the answers given in its thread. `listener` is given
   * all the items each time any of them changed: a new list, in which each item that did not
   * change is the very object it was the time before, so that its row is not drawn again
   * (EventRow is `memo`). It is not called where nothing changed.
   */
  async openTimeline(
    roomId: string,
    listener: (items: TimelineItem[]) => void,
    thread?: string,
    /** The event ID of a message to open the room at: that message and what is around it. */
    at?: string,
  ): Promise<Timeline> {
    const number = ++lastNumber;
    // The core tells what changed (worker.ts), a few items where it used to send them all,
    // seven hundred in a long room, for every message, read receipt and reaction: handing
    // them over and comparing them took 6 ms an update (.lab/diffapi/plan.md). The list is
    // made here.
    let items: TimelineItem[] = [];
    // Whether a change did not fit the list: what comes after it is passed over until the
    // whole list comes again, as asked.
    let astray = false;
    listeners.set(number, (changes: TimelineChange[]) => {
      if (astray) {
        const whole = changes.findLastIndex((change) => change.kind === "reset");
        if (whole < 0) return;
        changes = changes.slice(whole);
        astray = false;
      }
      const now = changed(items, changes);
      if (!now) {
        console.warn("a conversation's list did not fit what changed in it; it is asked for whole");
        astray = true;
        ask({ op: "timeline", handle: number, method: "resend", args: [] }).catch(() => undefined);
        return;
      }
      listener((items = now));
    });
    try {
      await ask({ op: "openTimeline", roomId, listener: number, thread, at });
    } catch (error) {
      listeners.delete(number);
      throw error;
    }
    return new Timeline(number);
  }

  joinRoom(roomId: string): Promise<void> {
    return this.call("joinRoom", [roomId]);
  }

  /**
   * Leaves a room, or declines an invitation to it. What lay ready to be sent there is no
   * longer kept (drafts.ts).
   */
  leaveRoom(roomId: string): Promise<void> {
    return this.call<void>("leaveRoom", [roomId]).then(() => forgetLaidReady(this.userId, roomId));
  }

  /**
   * Folds the invitations in the list away, or opens them again: `RoomList` says so, and has them
   * open again once a new one comes.
   */
  foldInvitations(folded: boolean): Promise<void> {
    return this.call("foldInvitations", [folded]);
  }

  invite(roomId: string, userId: string): Promise<void> {
    return this.call("invite", [roomId, userId]);
  }

  /** A `matrix.to` link to a room, to give to others: by its alias if it has one. */
  roomLink(roomId: string): Promise<string> {
    return this.call("roomLink", [roomId]);
  }

  /**
   * The files sent into a room, latest first: some of them, and `more` to hand back here for
   * older ones. One answer may hold few or none and still have `more`.
   */
  roomFiles(roomId: string, more?: string): Promise<RoomFiles> {
    return this.call("roomFiles", [roomId, more]);
  }

  /**
   * The polls asked in a room, latest first, each with whether it has ended: some of them,
   * and `more` to hand back here for older ones. One answer may hold few or none and still
   * have `more`.
   */
  roomPolls(roomId: string, more?: string): Promise<RoomPolls> {
    return this.call("roomPolls", [roomId, more]);
  }

  /**
   * Creates a room and resolves to its ID. Encrypted unless said otherwise. Inside a space, if
   * one is given (one of spacesToAddTo): its members may join it. A `public` one anyone may
   * join, and the server lists; by `address`, if one is given: the part before the colon,
   * as roomAddress.ts makes it. An address that cannot be had fails with an error named
   * `AddressTaken` or `AddressInvalid`.
   */
  createRoom(options: { name?: string; invite?: string[]; encrypted?: boolean; space?: string; public?: boolean; address?: string }): Promise<string> {
    return this.call("createRoom", [
      options.name,
      options.invite ?? [],
      options.encrypted ?? true,
      options.space,
      options.public ?? false,
      options.address,
    ]);
  }

  /** Creates a space that only those invited may join, and resolves to its ID. */
  createSpace(options: { name: string; invite?: string[] }): Promise<string> {
    return this.call("createSpace", [options.name, options.invite ?? []]);
  }

  /** The spaces the user is in and may put rooms in, by their IDs. */
  spacesToAddTo(): Promise<string[]> {
    return this.call("spacesToAddTo", []);
  }

  /** The direct chat with this person; created, and the person invited, if there is none yet. */
  startDirectChat(userId: string): Promise<string> {
    return this.call("startDirectChat", [userId]);
  }

  /** Looks someone up by full Matrix ID; undefined if there is no such user. */
  async findPerson(userId: string): Promise<Person | undefined> {
    return (await this.call<Person | null>("findPerson", [userId])) ?? undefined;
  }

  /**
   * Finds the messages of a room that say `text` and pass `filter`. An unencrypted room is searched by the
   * homeserver, through all of its history; any other by this device, among the messages it
   * holds. `more` is what an earlier answer gave for the rest of its results.
   */
  searchRoom(roomId: string, text: string, filter: SearchFilter, more?: string): Promise<SearchResults> {
    return this.call("searchRoom", [roomId, text, filter, more]);
  }

  /**
   * What a search can ask beside its words in the room `roomId`, or with none in all
   * conversations: only what the server applies itself, where the server searches.
   */
  searchAbilities(roomId?: string): Promise<SearchAbilities> {
    return this.call("searchAbilities", [roomId]);
  }

  /**
   * Loads older messages from the homeserver, so that a search on this device reaches
   * further back: of the room `roomId`, or with none of every encrypted conversation.
   */
  searchFurtherBack(roomId?: string): Promise<void> {
    return this.call("searchFurtherBack", [roomId]);
  }

  /**
   * Finds the messages that say `text` and pass `filter` in all the conversations of the account, by the same
   * rule room by room: the homeserver is asked about the rooms it can read and no others,
   * and this device searches the rest. `more` is what an earlier answer gave for the rest
   * of the server's results.
   */
  searchAll(text: string, filter: SearchFilter, more?: string): Promise<SearchResults> {
    return this.call("searchAll", [text, filter, more]);
  }

  /** The first link in `text` that a preview could be of, as a preview names it: what the box keys its preview by. */
  async firstLink(text: string): Promise<string | undefined> {
    return (await this.call<string | null>("firstLink", [text])) ?? undefined;
  }

  /** The words of the box with what lies between `start` and `end` hidden, or hidden no more: the formatting bar's "Spoiler". */
  hideSelected(text: string, start: number, end: number): Promise<MarkedText> {
    return this.call("hideSelected", [text, start, end]);
  }

  /**
   * The preview of the first link in `text`, a message of the room `roomId`, if there is one
   * to show. The homeserver fetches the page; about a link from an encrypted room it is
   * asked only with `sealedToo`. The preview's `image` is for `avatar`.
   */
  async linkPreview(roomId: string, text: string, html: string | null, sealedToo: boolean): Promise<LinkPreview | undefined> {
    return (await this.call<LinkPreview | null>("linkPreview", [roomId, text, html, sealedToo])) ?? undefined;
  }

  /**
   * Whether the homeserver makes previews of links, as it says (`m.preview_url`, Matrix 1.20);
   * true where it says nothing of them. Where it makes none, the box neither fetches nor offers one.
   */
  previewsAvailable(): Promise<boolean> {
    return this.call("previewsAvailable");
  }

  /** As `linkPreview`, but the homeserver is asked anew, whatever it answered before: for the user who tries again. */
  async linkPreviewAgain(roomId: string, text: string, html: string | null, sealedToo: boolean): Promise<LinkPreview | undefined> {
    return (await this.call<LinkPreview | null>("linkPreviewAgain", [roomId, text, html, sealedToo])) ?? undefined;
  }

  /** Searches the homeserver's user directory by part of a name or ID. */
  searchPeople(query: string, limit = 8): Promise<Person[]> {
    return this.call("searchPeople", [query, limit]);
  }

  /**
   * Lets go of a session that the server has ended: nothing is told to the server. The
   * device's local databases are deleted on the next page load, as after `logout`. Other
   * accounts of this browser stay as they are.
   */
  async forget(): Promise<void> {
    deleteOnNextLoad(this.device.storeName);
    await forgetAccount(this.device.userId);
  }

  /**
   * Sets this account aside after its server ended its sign-in but kept its device
   * (`sign_in_again`): it is not resumed until the user signs in again as that device
   * (`loginAgain`), and its session and databases are kept for that. The caller should load
   * the page again.
   */
  setAside(): Promise<void> {
    return noteSignInAgain(this.device.userId, this.device.storeName);
  }

  /**
   * Signs out. The device's local databases are still open, so they are deleted on the next
   * page load; the caller should reload the page.
   */
  async logout(): Promise<void> {
    await this.forget();
    try {
      await this.call("logout");
    } catch (error) {
      // The token may already be invalid; the local session is gone either way.
      console.warn("logout on the server failed", error);
    }
  }
}

/** Lets go of all that is kept here of `userId`'s account; the device's databases aside. */
async function forgetAccount(userId: string): Promise<void> {
  await drop(userId);
  // Only this account's drafts where others stay; with the last, all there are.
  forgetDrafts(accounts().length > 0 ? userId : undefined);
  forgetOwnList(userId);
}

export {
  accounts,
  adding,
  type KeptAccount,
  rememberName,
  setAdding,
  signInAgain,
  type SignInAgain,
  switchTo,
  type Unread,
  unreadList,
} from "./accounts";
