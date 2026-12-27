// A call, as the page has it: the Matrix side is the core's (who is in it, the keys, the
// way into the SFU: crates/smaltino-core/src/calls.rs, which is vermiculatum's work), the
// media is LiveKit's browser client, here.
//
// Media is encrypted end to end where the room is: each device's sound with its own key,
// which the core hands over for every member as it arrives. LiveKit's client keeps the
// keys in a worker of its own, one worker to an SFU.
import {
  BaseKeyProvider,
  ConnectionState,
  createKeyMaterialFromBuffer,
  DisconnectReason,
  Room,
  RoomEvent,
  Track,
} from "livekit-client";
import type { RemoteParticipant, RemoteTrack } from "livekit-client";
// LiveKit's worker for the keys, built into the page by the bundler.
import KeysWorker from "livekit-client/e2ee-worker?worker";
import type { Client, JoinedCall, Person } from "./core";
import { t } from "./i18n";
import { localpart } from "./format";
import type { CallAway } from "./core/generated/CallAway";
import type { CallKey } from "./core/generated/CallKey";
import type { CallLeaver } from "./core/generated/CallLeaver";
import type { CallEmoji } from "./core/generated/CallEmoji";
import type { CallMember } from "./core/generated/CallMember";
import type { CallSfu } from "./core/generated/CallSfu";
import type { CallStatus } from "./core/generated/CallStatus";
import type { CallUpdate } from "./core/generated/CallUpdate";

/** One person who is called, by voice or by video, in the conversation with just them: refused by the core where others are in it by then. */
export interface PersonCall {
  readonly userId: string;
  readonly name: string;
  readonly video: boolean;
}

/** What a call looks like from outside, for whatever shows it. */
export interface CallState {
  roomId: string;
  /** Whoever is called, by name: a conversation just made for it may have none of its own yet. */
  personName?: string;
  /** Our own standing in the call, as the core tells it; "connecting" before it has told. */
  status: CallStatus | "connecting";
  /** Who is in it, longest first: ourselves among them once others can see us. */
  members: CallMember[];
  /** Those of them who are waited for: their homeserver has not heard from them for a while, and they are there still. */
  away: CallAway[];
  /**
   * Who left it last, of those who were in it with us, if anyone has: with nobody else in
   * it, that they left is said, not that they are being called.
   */
  left: CallLeaver | null;
  /**
   * Whoever of them hears and sees nothing of us, longest in it first: their identity changed since
   * the user verified them, and they get no key until that is settled. Said beside the call.
   */
  unheard: Person[];
  /** Who has a hand up, longest up first, and the emoji shown for a moment: by the ids the members go by. */
  hands: string[];
  emoji: CallEmoji[];
  /** An emoji of ours, or our hand, that could not be sent: said until the next one. */
  unsaid?: boolean;
  /** Whether our microphone is kept silent. */
  muted: boolean;
  /** Whether what the others say is played: the speaker on, or off. */
  hearing: boolean;
  /** Whether our camera is on, and whether our screen is shown. */
  camera: boolean;
  screen: boolean;
  /** What there is to see, our own first: each a picture that moves, to put on the page. */
  pictures: CallPicture[];
  /** The members, by the id they go by, whose sound has reached us and could be made out. */
  heard: string[];
  /** Why it is not going as it should, if it is not: said to the user as it is. */
  problem?: string;
  /** It was not begun at all, somebody's changed identity being in the way: `problem` is all there is to say of it. */
  notBegun?: boolean;
  /**
   * Members whose sound and pictures cannot be had, by the id they go by: on an SFU this
   * device may not use (on plain HTTP elsewhere). Each with the core's words for who and why,
   * said beside the call until they leave it or can be reached.
   */
  unreachable: Record<string, string>;
  /** The call is over; nothing more will come of it. */
  over: boolean;
}

/** Something to see in a call: someone's camera, or their screen. */
export interface CallPicture {
  /** Tells it apart from the others, for as long as it lasts. */
  id: string;
  /** Whose it is: the id a member goes by, or "own" for ours. */
  of: string;
  screen: boolean;
  /** Puts it into a video element of the page; what comes back takes it out again. */
  show(element: HTMLVideoElement): () => void;
}

/** The keys of a call, as LiveKit's client wants them: for one identity on the SFU, by index. */
class Keys extends BaseKeyProvider {
  constructor() {
    // A key to a device and a ring of 256, as MatrixRTC has it; nothing is ratcheted.
    super({ sharedKey: false, keyringSize: 256, ratchetWindowSize: 0, failureTolerance: -1 });
  }

  async set(key: CallKey): Promise<void> {
    const material = await createKeyMaterialFromBuffer(new Uint8Array(key.key).buffer);
    // A device goes by one of these on the SFU, depending on how it got its token. Our
    // own key, set last, is the one LiveKit's client goes on to encrypt with.
    for (const identity of key.identities) this.onSetEncryptionKey(material, identity, key.index);
  }
}

/** One connection to an SFU: our own, or that of members on another homeserver. */
interface Connection {
  url: string;
  room: Room;
  keys?: Keys;
  /** Whether it is our own SFU, the one our sound and pictures go to. */
  own: boolean;
  /** Whether it was reached: losing it only counts from then on. */
  up: boolean;
  /** How often LiveKit's library has begun getting it back: what was on its way then is lost. */
  shaken: number;
}

/**
 * Why an SFU may send us away for good that coming back would go against: we left, our own
 * device took our place, someone put us out, the room was done away with.
 */
const STAYS_AWAY = new Set([
  DisconnectReason.CLIENT_INITIATED,
  DisconnectReason.DUPLICATE_IDENTITY,
  DisconnectReason.PARTICIPANT_REMOVED,
  DisconnectReason.ROOM_DELETED,
]);

/** How long to wait before each try at getting a lost SFU back; the last for as long as the call lasts. */
const BACK_AFTER_MS = [1000, 2000, 4000, 8000, 15_000, 30_000];

/**
 * Joins the call of a room and keeps it going until it is left or ends. `onChange` is
 * told the state whenever it changes; the first time before this returns.
 */
export class Call {
  private state: CallState;
  private joined?: JoinedCall;
  private connections: Connection[] = [];
  private allKeys: CallKey[] = [];
  /**
   * What is played of each member, by the track it came in on: whose it is, by the identity
   * it came from on the SFU, and through which SFU.
   */
  private readonly sounds = new Map<string, { element: HTMLMediaElement; stop: () => void; identity: string; room: Room }>();
  /**
   * Each picture of the others, by its id: through which SFU it came, and whose it is, by
   * the identity it came from there.
   */
  private readonly seenThrough = new Map<string, { room: Room; identity: string }>();
  private ended = false;
  /** Whether it was left: what leaving broke off on its way (the SFU being reached) is no problem to tell. */
  private left = false;
  /** Why the call was left, when that is to be said: a ring that was declined. */
  private reason?: string;
  /** Whether the camera was last asked to be on (a try again must not undo a later "off"). */
  private wantsCamera = false;
  private cameraChosen = false;
  /** Whether the microphone was last asked to be heard (a try again must not undo a later mute). */
  private wantsMicrophone = true;
  /** Whom the core was last told the SFUs have. */
  private toldAtSfu?: string;

  constructor(
    private readonly client: Client,
    roomId: string,
    private readonly encrypted: boolean,
    private readonly onChange: (state: CallState) => void,
  ) {
    this.state = { roomId, status: "connecting", members: [], away: [], left: null, unheard: [], hands: [], emoji: [], muted: false, hearing: true, camera: false, screen: false, pictures: [], heard: [], unreachable: {}, over: false };
  }

  private change(more: Partial<CallState>) {
    this.state = { ...this.state, ...more };
    this.onChange(this.state);
  }

  /** Whether it is over: nothing more comes of it. */
  get over(): boolean {
    return this.ended;
  }

  /**
   * Begins: the membership first, then the SFU and the microphone; and the camera, where one
   * `person` is called by video.
   */
  async start(person?: PersonCall): Promise<void> {
    this.change({ personName: person && (person.name.trim() || person.userId) });
    try {
      const listen = (update: CallUpdate) => void this.hear(update);
      const joined = person
        ? await this.client.joinPersonCall(this.state.roomId, person.userId, person.video, listen)
        : await this.client.joinCall(this.state.roomId, listen);
      // Leaving before the worker returned the handle still releases our membership.
      if (this.ended) return joined.close();
      this.joined = joined;
      const sfu = await joined.ownSfu();
      if (this.left || this.ended) return;
      const own = await this.connect(sfu, true);
      if (this.left || this.ended) return void own.room.dispose();
      try {
        await this.beHeard(own);
      } catch (e) {
        // In the call all the same, to listen: said, and to be tried again by unmuting.
        this.wantsMicrophone = false;
        this.change({ muted: true, problem: t("The microphone could not be used: {problem}", { problem: e instanceof Error ? e.message : String(e) }) });
      }
      // A video call begins with the camera on, asked for once there is sound, which need not
      // wait for that answer. What was chosen since goes before it: turned off, it stays off,
      // and one turned on before the SFU was reached goes out now.
      const camera = this.cameraChosen ? this.state.camera : person?.video;
      if (camera && !this.left && !this.ended) await this.film(true);
    } catch (e) {
      // (Left while its SFU was being reached, which LiveKit's library then gives up as
      // "Client initiated disconnect": simply left.)
      this.finish(this.left ? undefined : e instanceof Error ? e.message : String(e), e instanceof Error && e.name === "CallNotBegun");
    }
  }

  /** What the core tells of the call. */
  private async hear(update: CallUpdate) {
    if (this.ended) return;
    switch (update.kind) {
      case "status":
        this.change({ status: update.status });
        break;
      case "members": {
        // Whose each picture is, as the core now tells it: one that came before the core
        // told of its member (as it may well, while the core lets its list settle, or from
        // an SFU that is back before the homeserver) is theirs from now on, by name.
        let late = 0;
        const pictures = this.state.pictures.map((picture) => {
          const seen = this.seenThrough.get(picture.id);
          if (!seen) return picture;
          const of = memberIn(update.members, seen.identity)?.member_id ?? seen.identity;
          if (of === picture.of) return picture;
          if (picture.of === seen.identity) late++;
          return { ...picture, of };
        });
        if (late > 0) console.info(`smaltino-call: ${late} picture(s) named once the core told of their member`);
        this.change({
          members: update.members,
          away: update.away,
          left: update.left,
          unheard: update.unheard,
          heard: this.state.heard.filter((id) => update.members.some((m) => m.member_id === id)),
          pictures,
          unreachable: Object.fromEntries(Object.entries(this.state.unreachable).filter(([id]) => update.members.some((m) => m.member_id === id))),
        });
        // Members of another homeserver publish on an SFU of their own: their sound is
        // fetched there. One this device may not use is said beside the call, by who it is
        // (until the core answers otherwise for them), rather than leave them unheard without
        // a word; what else asking fails with (it could not be asked now) is not.
        for (const member of update.members) {
          if (member.own || !this.joined) continue;
          let sfu: CallSfu | undefined;
          try {
            sfu = await this.joined.sfuOf(member.member_id);
            this.unreached(member.member_id, undefined);
          } catch (e) {
            this.unreached(member.member_id, e instanceof Error && e.name === "MemberNotSecure" ? e.message : undefined);
            continue;
          }
          if (!sfu || this.ended || this.connections.length === 0 || this.connections.some((c) => c.url === sfu.url)) continue;
          await this.connect(sfu, false).catch((e) => console.warn("could not reach the SFU of", member.user_id, e));
        }
        break;
      }
      case "gestures":
        this.change({ hands: update.hands, emoji: update.emoji });
        break;
      case "key":
        this.allKeys.push(update.key);
        await Promise.all(this.connections.map((c) => c.keys?.set(update.key)));
        break;
      case "declined":
        // A ring declined, with nobody else in the call: there is no one to wait for. The
        // one who called is told, and leaves.
        if (this.state.members.every((m) => m.own) && !this.ended) {
          this.reason = t("{name} declined the call.", { name: update.name ?? localpart(update.user_id) });
          this.leave();
        }
        break;
      case "ended":
        this.finish(update.problem ?? this.reason);
        break;
    }
  }

  /**
   * Notes why a member's sound and pictures cannot be had, in the core's words, or that
   * nothing is to be said of it (`why` undefined): only while they are in the call.
   */
  private unreached(memberId: string, why: string | undefined) {
    if (this.ended || this.state.unreachable[memberId] === why) return;
    const unreachable = { ...this.state.unreachable };
    if (why === undefined) delete unreachable[memberId];
    else if (this.state.members.some((m) => m.member_id === memberId)) unreachable[memberId] = why;
    else return;
    this.change({ unreachable });
  }

  /** Our own SFU, if it is reached: what we say and show goes there. */
  private ownConnection(): Connection | undefined {
    return this.connections.find((c) => c.own);
  }

  private async connect(sfu: { url: string; token: string }, own: boolean): Promise<Connection> {
    const keys = this.encrypted ? new Keys() : undefined;
    const e2ee = keys && { keyProvider: keys, worker: new KeysWorker() };
    let room: Room;
    try {
      room = new Room(e2ee ? { e2ee } : {});
    } catch (e) {
      // If the browser cannot set up encryption, no room took ownership of its worker.
      e2ee?.worker.terminate();
      throw e;
    }
    const connection: Connection = { url: sfu.url, room, keys, own, up: false, shaken: 0 };
    if (own) this.connections.unshift(connection);
    else this.connections.push(connection);
    room.on(RoomEvent.TrackSubscribed, (track, _publication, participant) => this.play(track, participant, room));
    room.on(RoomEvent.TrackUnsubscribed, (track) => this.silence(track.sid ?? ""));
    // A camera that is turned off is not taken away but kept dark: nothing to show then.
    room.on(RoomEvent.TrackMuted, (publication, participant) => {
      if (publication.kind === Track.Kind.Video && participant !== room.localParticipant) this.unsee(publication.trackSid);
    });
    room.on(RoomEvent.TrackUnmuted, (publication, participant) => {
      const track = publication.track;
      if (track && publication.kind === Track.Kind.Video && participant !== room.localParticipant) this.play(track as RemoteTrack, participant as RemoteParticipant, room);
    });
    // LiveKit's library gets a connection back by itself when it can: by resuming it, or by
    // joining again when the SFU says so (a leave with action RECONNECT, as an SFU that was
    // restarted answers). Meanwhile the user is told: also while only the signalling is
    // being got back (a homeserver that relays it restarts), as nothing asked of the call
    // can be done then.
    const reconnecting = () => {
      connection.shaken++;
      if (own && connection.up && !this.ended) this.change({ problem: t("Reconnecting to the call…") });
    };
    room.on(RoomEvent.Reconnecting, reconnecting);
    room.on(RoomEvent.SignalReconnecting, reconnecting);
    room.on(RoomEvent.Reconnected, () => {
      if (own) this.change({ problem: undefined });
    });
    // What it does not get back, or what the SFU sent away for good, is ours to get back.
    room.on(RoomEvent.Disconnected, (reason) => this.lost(connection, reason));
    for (const event of [RoomEvent.ParticipantConnected, RoomEvent.ParticipantDisconnected, RoomEvent.ConnectionStateChanged] as const) {
      room.on(event, () => this.tellAtSfu());
    }
    try {
      if (keys) {
        await room.setE2EEEnabled(true);
        // The keys that came before this connection was there.
        for (const key of this.allKeys) await keys.set(key);
      }
      if (this.left || this.ended) throw new DOMException("Call ended", "AbortError");
      await room.connect(sfu.url, sfu.token);
    } catch (e) {
      this.connections = this.connections.filter((c) => c !== connection);
      void room.dispose();
      throw e;
    }
    connection.up = true;
    this.tellAtSfu();
    return connection;
  }

  /**
   * Tells the core whom the SFUs have besides us, or that we cannot know while a connection to
   * one is being got back: someone whose homeserver loses them for a while is waited for as
   * long as they are there, rather than taken to have left.
   */
  private tellAtSfu() {
    if (!this.joined || this.left || this.ended) return;
    const reached = this.connections.filter((c) => c.up);
    const known = reached.some((c) => c.own) && reached.every((c) => c.room.state === ConnectionState.Connected);
    const there = known ? reached.flatMap((c) => [...c.room.remoteParticipants.keys()]).sort() : undefined;
    const told = JSON.stringify(there ?? null);
    if (told === this.toldAtSfu) return;
    this.toldAtSfu = told;
    this.joined.atSfu(there);
  }

  /**
   * An SFU has let go of us for good, as far as LiveKit's library goes: it gave up getting
   * the connection back (after some 45 seconds), or the SFU sent us away (a leave with action
   * DISCONNECT, as a LiveKit that shuts down sends everyone). Unless the reason says to stay
   * away, we try on ourselves, with a new token, for as long as the call lasts.
   */
  private lost(connection: Connection, reason?: DisconnectReason) {
    if (this.ended || !connection.up || !this.connections.includes(connection)) return;
    this.connections = this.connections.filter((c) => c !== connection);
    this.tellAtSfu();
    // Any new attempt below gets a new room and its own encryption worker.
    void connection.room.dispose();
    // What came through it is gone.
    for (const [id, sound] of [...this.sounds]) if (sound.room === connection.room) this.silence(id);
    for (const [id, seen] of [...this.seenThrough]) if (seen.room === connection.room) this.unsee(id);
    if (connection.own) {
      this.unsee("own camera");
      this.unsee("own screen");
    }
    if (reason !== undefined && STAYS_AWAY.has(reason)) {
      if (connection.own) this.change({ problem: t("The connection to the call was lost.") });
      return;
    }
    void this.getBack(connection);
  }

  private async getBack(lost: Connection) {
    // A screen is shown again only when the user asks: the browser wants to ask them first.
    if (lost.own) this.change({ problem: t("Reconnecting to the call…"), screen: false });
    for (let attempt = 0; ; attempt++) {
      await new Promise((done) => setTimeout(done, BACK_AFTER_MS[Math.min(attempt, BACK_AFTER_MS.length - 1)]));
      if (this.left || this.ended || !this.joined) return;
      try {
        if (lost.own) {
          // (A token does not last: the core asks for a new one.)
          const own = await this.connect(await this.joined.ownSfu(), true);
          // Left while it was being reached: let go of it again.
          if (this.ended) return this.hangUp();
          // What went out before goes out again.
          if (this.wantsMicrophone) {
            await this.beHeard(own).catch(() => {
              this.wantsMicrophone = false;
              this.change({ muted: true });
            });
          }
          if (this.state.camera) await this.publish("camera", true);
          this.change({ problem: undefined });
        } else {
          // Only while a member who is still in the call is reached through it.
          for (const member of this.state.members) {
            if (member.own || this.ended || this.connections.some((c) => c.url === lost.url)) continue;
            const sfu = await this.joined.sfuOf(member.member_id).catch(() => undefined);
            if (sfu?.url === lost.url) await this.connect(sfu, false);
          }
        }
        return;
      } catch (e) {
        console.warn("could not get the SFU of the call back yet:", e);
      }
    }
  }

  /** Plays what a member says, and notes once it could be made out: sound, not silence. */
  private play(track: RemoteTrack, participant: RemoteParticipant, room: Room) {
    if (track.kind === Track.Kind.Video) {
      const identity = participant.identity;
      const id = track.sid ?? `${identity} ${track.source}`;
      this.seenThrough.set(id, { room, identity });
      // Whose it is is asked again whenever the core tells of the members (see hear): it may
      // well come before the core has told of them.
      const of = this.memberOf(identity)?.member_id;
      if (!of) console.info("smaltino-call: a picture of someone the core has not told of yet");
      this.see({ id, of: of ?? identity, screen: track.source === Track.Source.ScreenShare, show: showing(track) });
      return;
    }
    if (track.kind !== Track.Kind.Audio) return;
    const element = track.attach();
    element.dataset.call = this.state.roomId;
    // (What is heard is told by the sound itself, below, whether it is played or not.)
    element.muted = !this.state.hearing;
    document.body.append(element);
    const identity = participant.identity;
    // Told by what the browser itself counts of the track, after decrypting and decoding:
    // a frame that could not be decrypted never reaches the decoder, which only fills the
    // gap (concealed samples). Heard is samples that were decoded, and not silent. (A
    // WebAudio analyser of the track read silence in a headless Chromium at times, while
    // the very same sound was decoded and played; and it took an audio context per track.)
    // Whose it is is asked each time: the sound may well come before the core has told of
    // the member, or while they are away from its list for a moment (as a homeserver that
    // restarts may have them). Heard then is heard once the core tells of them.
    let before: Received | undefined;
    let untold = false;
    const listening = setInterval(() => {
      const known = this.memberOf(identity)?.member_id;
      if (known && this.state.heard.includes(known)) return;
      void received(track).then((now) => {
        const sounded = Boolean(now && before && heardBetween(before, now));
        before = now ?? before;
        if (!sounded || this.ended) return;
        const of = this.memberOf(identity)?.member_id;
        if (!of) {
          if (!untold) console.info("smaltino-call: sound of someone the core has not told of yet");
          untold = true;
          return;
        }
        if (untold) console.info("smaltino-call: heard once the core told of them");
        untold = false;
        if (!this.state.heard.includes(of)) this.change({ heard: [...this.state.heard, of] });
      });
    }, 500);
    this.sounds.set(track.sid ?? identity, {
      identity,
      room,
      element,
      stop: () => {
        clearInterval(listening);
        track.detach(element);
        element.remove();
      },
    });
  }

  private silence(sid: string) {
    const gone = this.sounds.get(sid);
    gone?.stop();
    this.sounds.delete(sid);
    this.seenThrough.delete(sid);
    this.unsee(sid);
    // Heard is what is heard now: once nothing of a member comes in, they are heard again
    // only when their sound comes back, as after a connection that was lost.
    const of = gone && this.memberOf(gone.identity)?.member_id;
    if (of && ![...this.sounds.values()].some((s) => this.memberOf(s.identity)?.member_id === of) && this.state.heard.includes(of)) {
      this.change({ heard: this.state.heard.filter((id) => id !== of) });
    }
  }

  /** The member that goes by an identity on the SFU: the core knows which it may have there. */
  private memberOf(identity: string) {
    return memberIn(this.state.members, identity);
  }

  private see(picture: CallPicture) {
    this.change({ pictures: [...this.state.pictures.filter((p) => p.id !== picture.id), picture].sort((a, b) => Number(b.of === "own") - Number(a.of === "own")) });
  }

  private unsee(id: string) {
    if (this.state.pictures.some((p) => p.id === id)) this.change({ pictures: this.state.pictures.filter((p) => p.id !== id) });
  }

  /** Shows an emoji in the call for a moment, or raises our hand, or lowers it. (What is seen of it, the core tells.) */
  async gesture(what: string | boolean): Promise<void> {
    if (!this.joined || this.left || this.ended) return;
    this.change({ unsaid: false });
    try {
      await (typeof what === "string" ? this.joined.react(what) : this.joined.setHand(what));
    } catch (e) {
      console.warn("smaltino-call: a gesture was not sent:", e);
      if (!this.left && !this.ended) this.change({ unsaid: true });
    }
  }

  /** Turns our camera on or off. */
  async film(on: boolean): Promise<void> {
    this.cameraChosen = true;
    await this.publish("camera", on);
  }

  /** Shows our screen, or a window of it, to the others; or stops showing it. */
  async share(on: boolean): Promise<void> {
    await this.publish("screen", on);
  }

  /**
   * Our own SFU, once LiveKit's library is not busy getting the connection to it back: what
   * is asked of it meanwhile (a camera turned on) can come to nothing, without a word. None
   * while we are getting it back ourselves.
   */
  private async settledOwn(): Promise<Connection | undefined> {
    const own = this.ownConnection();
    const state = own?.room.state;
    if (own && (state === ConnectionState.Reconnecting || state === ConnectionState.SignalReconnecting)) {
      await new Promise<void>((done) => {
        const go = () => {
          own.room.off(RoomEvent.Reconnected, go).off(RoomEvent.Disconnected, go);
          done();
        };
        own.room.on(RoomEvent.Reconnected, go).on(RoomEvent.Disconnected, go);
      });
    }
    return this.ownConnection();
  }

  private async publish(what: "camera" | "screen", on: boolean, tries = 0): Promise<void> {
    const own = await this.settledOwn();
    if (this.left || this.ended) return;
    // Being got back: the camera goes out as it is wanted once it is (see getBack).
    if (!own) {
      if (what === "camera" && !this.ended) this.change({ camera: on });
      return;
    }
    const me = own.room.localParticipant;
    const id = `own ${what}`;
    // A camera on its way to the SFU when the connection goes is dropped by LiveKit's
    // library (the publication is cancelled, or the same is waited for in vain): once the
    // connection is back, it is turned on again. Its library may notice the loss only
    // after the camera was asked for, as when a homeserver that relays the signalling
    // restarts within a second. (Not a screen: the browser would ask anew which one.)
    if (what === "camera" && tries === 0) this.wantsCamera = on;
    const shaken = own.shaken;
    const again = () => what === "camera" && on && this.wantsCamera && own.shaken !== shaken && tries < 3 && !this.ended;
    try {
      const published = what === "camera" ? await me.setCameraEnabled(on) : await me.setScreenShareEnabled(on);
      // The permission dialog can outlive the call.
      if (this.left || this.ended) {
        published?.track?.stop();
        return;
      }
      const track = on ? published?.track : undefined;
      if (!track && again()) return this.publish(what, on, tries + 1);
      if (track) {
        this.see({ id, of: "own", screen: what === "screen", show: showing(track) });
        // Shown from the browser's own bar ("Stop sharing"): it is over here too.
        track.on("ended", () => {
          this.unsee(id);
          this.change(what === "camera" ? { camera: false } : { screen: false });
        });
      } else {
        this.unsee(id);
      }
      this.change(what === "camera" ? { camera: Boolean(track), problem: undefined } : { screen: Boolean(track), problem: undefined });
    } catch (e) {
      if (this.left || this.ended) return;
      if (again()) return this.publish(what, on, tries + 1);
      this.unsee(id);
      const problem = e instanceof Error ? e.message : String(e);
      this.change(
        what === "camera"
          ? { camera: false, problem: t("The camera could not be used: {problem}", { problem }) }
          : { screen: false, problem: t("The screen could not be shown: {problem}", { problem }) },
      );
    }
  }

  /** Plays what the others say, or not: the speaker on or off. */
  listen(on: boolean): void {
    for (const sound of this.sounds.values()) sound.element.muted = !on;
    this.change({ hearing: on });
  }

  /** Keeps the microphone silent, or lets it be heard again. */
  async mute(muted: boolean): Promise<void> {
    this.wantsMicrophone = !muted;
    const own = await this.settledOwn();
    // Being got back: the microphone goes out as it is wanted once it is (see getBack).
    if (!own) {
      if (!this.ended) this.change({ muted });
      return;
    }
    try {
      if (muted) await own.room.localParticipant.setMicrophoneEnabled(false);
      else await this.beHeard(own);
      // (What was asked for since says so itself.)
      if (this.wantsMicrophone === !muted) this.change({ muted, problem: undefined });
    } catch (e) {
      this.wantsMicrophone = false;
      this.change({ muted: true, problem: t("The microphone could not be used: {problem}", { problem: e instanceof Error ? e.message : String(e) }) });
    }
  }

  /**
   * Lets our microphone be heard through our own SFU, for as long as that is wanted. A
   * publication on its way to the SFU when the connection goes is dropped by LiveKit's
   * library ("Cancelled publication by calling unpublish"), as the camera's is, and the
   * library publishes again only what was published already: such a microphone is asked
   * for again once the connection is back. (On 2026-12-11 a homeserver restarted for a
   * deploy right as a call was joined: the microphone stayed off for the rest of the call
   * while the camera went out, and the page took it for muted.) Where the connection is
   * given up instead, it goes out on the new one (see getBack). Throws when the microphone
   * could not be used.
   */
  private async beHeard(own: Connection, tries = 0): Promise<void> {
    const shaken = own.shaken;
    // Whether the connection went, or began to, while it was on its way.
    const cut = () => own.shaken !== shaken || !this.connections.includes(own);
    try {
      const published = await own.room.localParticipant.setMicrophoneEnabled(true);
      if (published?.track || !cut()) return;
    } catch (e) {
      if (!cut() || tries >= 3) throw e;
    }
    if (tries >= 3 || !this.wantsMicrophone || this.ended) return;
    if ((await this.settledOwn()) !== own || !this.wantsMicrophone || this.ended) return;
    console.info("smaltino-call: the microphone was cut off on its way to the SFU: asked for again");
    return this.beHeard(own, tries + 1);
  }

  /** Leaves the call. */
  leave(): void {
    this.left = true;
    if (this.joined && !this.ended) this.joined.leave();
    else this.finish();
    // Nothing more is said or heard from this moment, whatever the homeserver takes.
    this.hangUp();
  }

  private hangUp() {
    for (const sound of this.sounds.values()) sound.stop();
    this.sounds.clear();
    const rooms = this.connections.map((c) => c.room);
    this.connections = [];
    // These rooms are retired. Disposing them also releases their encryption workers.
    for (const room of rooms) void room.dispose();
    this.seenThrough.clear();
    if (this.state.pictures.length > 0 || this.state.camera || this.state.screen) this.change({ pictures: [], camera: false, screen: false });
  }

  private finish(problem?: string, notBegun = false) {
    if (this.ended) return;
    this.ended = true;
    this.hangUp();
    this.joined?.close();
    this.change({ status: "left", over: true, problem: problem ?? this.reason, notBegun: notBegun && problem !== undefined });
  }
}

/** Of these members, the one that goes by an identity on the SFU, if any: never ourselves. */
function memberIn(members: CallMember[], identity: string): CallMember | undefined {
  return members.find((m) => !m.own && m.identities.includes(identity));
}

/** What the browser counts of a track it receives, from the start: in samples, and in energy over seconds. */
interface Received {
  samples: number;
  concealed: number;
  energy: number;
  seconds: number;
}

async function received(track: RemoteTrack): Promise<Received | undefined> {
  const report = await track.getRTCStatsReport().catch(() => undefined);
  let found: Received | undefined;
  report?.forEach((stats: Record<string, unknown>) => {
    if (stats.type !== "inbound-rtp" || stats.kind !== "audio") return;
    found = {
      samples: Number(stats.totalSamplesReceived ?? 0),
      concealed: Number(stats.concealedSamples ?? 0),
      energy: Number(stats.totalAudioEnergy ?? 0),
      seconds: Number(stats.totalSamplesDuration ?? 0),
    };
  });
  return found;
}

/**
 * Whether sound came through between two counts: most of what was played was decoded
 * rather than made up to fill a gap, and it was louder than silence (a root mean square
 * above 0.01, of 1 at full scale).
 */
function heardBetween(before: Received, now: Received): boolean {
  const samples = now.samples - before.samples;
  const decoded = samples - (now.concealed - before.concealed);
  const seconds = now.seconds - before.seconds;
  if (samples <= 0 || seconds <= 0) return false;
  return decoded > samples / 2 && (now.energy - before.energy) / seconds > 0.01 ** 2;
}

/** How a track of pictures gets into a video element, and out of it again. */
function showing(track: { attach(element: HTMLMediaElement): HTMLMediaElement; detach(element: HTMLMediaElement): HTMLMediaElement }) {
  return (element: HTMLVideoElement) => {
    track.attach(element);
    return () => void track.detach(element);
  };
}
