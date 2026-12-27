// The call one is in, as the page shows it: a bar with who is there, the microphone and
// the way out. There is one call at a time, kept by Chat for as long as the page is open,
// whatever conversation is looked at; a conversation shows the bar of the call that is
// its own, and the list of rooms that of a call elsewhere.
import { createContext, useContext, useEffect, useRef, type CSSProperties, useState } from "react";
import { createPortal } from "react-dom";
import { Avatar } from "./Avatar";
import { Button } from "./Button";
import type { CallPicture, CallState, PersonCall } from "./call";
import type { CallLeaver } from "./core/generated/CallLeaver";
import type { Client, Person, RoomSummary } from "./core";
import { type MenuPoint, overPage, useMenuMarks, useMenuPlace } from "./ContextMenu";
import { ErrorText } from "./ErrorText";
import { localpart } from "./format";
import { t } from "./i18n";
import { pictureId } from "./hue";
import { Icon, IconButton } from "./Icon";
import { ListRow } from "./ListRow";
import { useSettling } from "./LostVerification";
import { Unfold } from "./Unfold";

/** The call that is going on here, if any, and what can be done about calls. */
export interface Calls {
  state?: CallState;
  /**
   * Joins the call of a room, or starts it; leaves the one that was going on elsewhere. Calling
   * one `person` there takes no other call's place. Whether it was begun.
   */
  join(room: RoomSummary, person?: PersonCall): boolean;
  /** Shows an emoji in the call for a moment, or raises our hand, or lowers it. */
  gesture(what: string | boolean): void;
  mute(muted: boolean): void;
  /** Turns the camera on or off. */
  film(on: boolean): void;
  /** Shows the screen to the others, or stops showing it. */
  share(on: boolean): void;
  /** Plays what the others say, or not: the speaker on or off. */
  listen(on: boolean): void;
  leave(): void;
  /** Takes away what is left to read of a call that is over. */
  dismiss(): void;
  /** Whether the call has the whole page (`CallScreen`), as against a bar over its conversation. */
  screen: boolean;
  showScreen(on: boolean): void;
}

/** Something that can be done about a call in a room: the same in the conversation's bar, under its "More" and in the room's info. */
export interface RoomCallAction {
  icon: "phone" | "call";
  label: string;
  short?: string;
  onSelect: () => boolean;
}

/** The calls a room offers, none while in its call, nor where the room keeps calls to others: joined where one is going on; in a conversation of two begun by voice or by video; else begun. */
export function roomCallActions(calls: Calls, room: RoomSummary, suspended: boolean): RoomCallAction[] {
  if (suspended || !room.may_call || room.is_space || calls.state?.roomId === room.id) return [];
  const join = () => calls.join(room);
  if (room.in_call.length) return [{ icon: "call", label: t("Join the call"), short: t("Join"), onSelect: join }];
  const other = room.call_partner;
  if (!other) {
    return [{ icon: "call", label: t("Start a call"), short: t("Call"), onSelect: join }];
  }
  // A call to one person takes no other call's place. The core looks at the room and at who is
  // in it again before it joins: refused, it is not begun as a call of the room instead.
  if (calls.state && !calls.state.over) return [];
  const start = (video: boolean) => calls.join(room, { userId: other, name: room.name || localpart(other), video });
  return [
    { icon: "phone", label: t("Voice call"), onSelect: () => start(false) },
    { icon: "call", label: t("Video call"), onSelect: () => start(true) },
  ];
}

const nothing = () => undefined;
export const CallsContext = createContext<Calls>({
  join: () => false,
  gesture: nothing,
  mute: nothing,
  film: nothing,
  share: nothing,
  listen: nothing,
  leave: nothing,
  dismiss: nothing,
  screen: false,
  showScreen: nothing,
});

/**
 * That someone left the call, said where nobody else is in it any more: in a call of two,
 * until it ends here a moment later (as on Android and iOS).
 */
function leftWords(left: CallLeaver): string {
  return t("{who} left", { who: left.name ?? localpart(left.user_id) });
}

/**
 * That someone is waited for, if anyone is: the homeserver has not heard from them for a while,
 * and they are in the call still (as on Android and iOS).
 */
function waitWords(state: CallState): string | undefined {
  const names = [...new Set(state.away.map((away) => away.name ?? localpart(away.user_id)))];
  return names.length > 0 ? t("Waiting for {name}…", { name: names.join(", ") }) : undefined;
}

/** What a member goes by: as the room has them in its call, or, waited for, as the call has them. */
function memberName(state: CallState, people: Person[], userId: string): string {
  return (people.find((p) => p.user_id === userId)?.display_name || state.away.find((away) => away.user_id === userId)?.name) ?? localpart(userId);
}

/** What the bar says of where the call stands. */
function standing(state: CallState, people: Person[], ownId: string): string {
  if (state.over && state.notBegun && state.problem) return state.problem;
  if (state.over) return state.problem ? t("The call ended: {problem}", { problem: state.problem }) : t("You left the call.");
  if (state.status === "connecting" || state.status === "joining") return t("Joining the call…");
  if (state.status === "disconnected") return t("The call lost its connection, and is trying to get it back…");
  if (state.status === "leaving") return t("Leaving the call…");
  const others = state.members.filter((m) => !m.own && m.user_id !== ownId);
  const waiting = waitWords(state);
  // Nobody else is there to talk to for sure: that is all there is to say.
  if (waiting && others.every((m) => state.away.some((away) => away.member_id === m.member_id))) return waiting;
  const names = [...new Set(others.map((m) => memberName(state, people, m.user_id)))];
  if (names.length === 0) return state.left ? leftWords(state.left) : t("You are in the call. Nobody else is yet.");
  const inIt = names.length === 1 ? t("In the call with {name}.", { name: names[0]! }) : t("In the call with {names}.", { names: names.join(", ") });
  return waiting ? `${inIt} ${waiting}` : inIt;
}

function callName(state: CallState, room?: RoomSummary) {
  return state.personName || room?.name || t("Unnamed room");
}

/**
 * What can be said in a call without a sound, behind one button, as on Android and iOS: an
 * emoji for a moment, and a raised hand, which stays up until it is lowered. The button is
 * lit while ours is up.
 */
function GestureButton({ state }: { state: CallState }) {
  const calls = useContext(CallsContext);
  const [at, setAt] = useState<MenuPoint>();
  const own = state.members.find((m) => m.own);
  if (!own || state.status !== "joined") return null;
  const raised = state.hands.includes(own.member_id);
  return (
    <>
      <IconButton
        icon={raised ? "hand" : "react"}
        label={raised ? t("Reactions, your hand is up") : t("Reactions")}
        className={raised ? "raised" : undefined}
        aria-haspopup="menu"
        aria-expanded={at !== undefined}
        onClick={(event) => {
          const box = event.currentTarget.getBoundingClientRect();
          setAt({ x: box.right, y: box.top, above: true, keys: event.detail === 0, from: event.currentTarget });
        }}
      />
      {at && (
        <GestureMenu
          at={at}
          raised={raised}
          onChoose={(what) => {
            setAt(undefined);
            at.from?.focus({ preventScroll: true });
            calls.gesture(what);
          }}
          onClose={() => {
            at.from?.focus({ preventScroll: true });
            setAt(undefined);
          }}
        />
      )}
    </>
  );
}

function GestureMenu({ at, raised, onChoose, onClose }: { at: MenuPoint; raised: boolean; onChoose: (what: string | boolean) => void; onClose: () => void }) {
  const menu = useRef<HTMLDivElement>(null);
  const place = useMenuPlace(menu, at);
  const marks = useMenuMarks(menu, { fromKeys: at.keys === true, ready: place.visibility !== "hidden", onClose });
  const emoji = [
    ["👍", t("Thumbs up")],
    ["🎉", t("Party")],
    ["👏", t("Clapping")],
    ["🥰", t("Love")],
    ["😄", t("Laugh")],
    ["👎", t("Thumbs down")],
  ] as const;
  return createPortal(
    <div className="menu-backdrop" onClick={(event) => event.target === event.currentTarget && onClose()}>
      <div ref={menu} className="menu" role="menu" aria-label={t("Reactions")} style={place} {...marks}>
        <div className="call-emoji" role="none">
          {emoji.map(([key, label]) => (
            <button key={key} type="button" role="menuitem" className="icon-button" aria-label={label} title={label} onClick={() => onChoose(key)}>
              {key}
            </button>
          ))}
        </div>
        <div role="separator" />
        <ListRow
          role="menuitem"
          headline={raised ? t("Lower hand") : t("Raise hand")}
          leading={{ icon: "hand" }}
          density="compact"
          highlight="bleed"
          onClick={() => onChoose(!raised)}
        />
      </div>
    </div>,
    overPage(),
  );
}

/** Who has a hand up, and the emoji shown just now, each with whose it is. */
function Gestures({ state, nameOf }: { state: CallState; nameOf: (memberId: string) => string }) {
  const said = [
    ...state.hands.map((of) => ({ of, emoji: "✋", words: t("{name} raised a hand", { name: nameOf(of) }) })),
    ...state.emoji.map(({ member_id: of, emoji }) => ({ of, emoji, words: t("{name} reacted with {emoji}", { name: nameOf(of), emoji }) })),
  ];
  return (
    // (There from the start, empty: a reader of the screen tells what comes into it.)
    <div className="call-gestures" role="status" aria-label={t("Reactions")}>
      <ul>
        {said.map(({ of, emoji, words }) => (
          <li key={`${of} ${words}`}>
            <span role="img" aria-label={words}>
              {emoji}
            </span>
            <bdi aria-hidden="true">{nameOf(of)}</bdi>
          </li>
        ))}
      </ul>
    </div>
  );
}

/**
 * The bar of the call that is going on. `room` is the room it is in, as far as the list
 * knows it; `elsewhere` says the bar stands outside that room, and then names it.
 */
export function CallBar({
  ownId,
  room,
  elsewhere,
  onOpen,
  inScreen,
}: {
  ownId: string;
  room?: RoomSummary;
  elsewhere?: boolean;
  onOpen?: () => void;
  /** On the call's own screen, where the way out is back to the conversation. */
  inScreen?: boolean;
}) {
  const calls = useContext(CallsContext);
  const state = calls.state;
  // Over a conversation or the list it comes and goes as the other bars do; on the call's
  // own screen it is simply there.
  if (!state) return inScreen ? null : <Unfold>{null}</Unfold>;
  const told = standing(state, room?.in_call ?? [], ownId);
  // Whose sound has come through: said for who cannot hear whether it has.
  const heard = !state.over && state.heard.length > 0;
  const bar = (
    <p className={state.over && state.problem ? "call-bar in-call-bar error" : "call-bar in-call-bar"} role="status" data-heard={heard ? "true" : undefined}>
      <Icon name="call" />
      {/* As on Android: the words lead somewhere themselves, to the call's room from
          elsewhere, and to the call's own screen from its room. */}
      {(() => {
        const words = (
          <>
            {elsewhere && (state.personName || room) && `${callName(state, room)}: `}
            {told}
            {!state.over && state.problem && ` ${state.problem}`}
            {!state.over && state.unsaid && ` ${t("Could not send the reaction.")}`}
          </>
        );
        const go = elsewhere ? onOpen : !inScreen && !state.over ? () => calls.showScreen(true) : undefined;
        return go ? (
          <button type="button" className="call-told" title={elsewhere ? t("Open") : t("Show the call")} onClick={go}>
            {words}
          </button>
        ) : (
          <span className="call-told">{words}</span>
        );
      })()}
      {state.over ? (
        <IconButton icon="close" label={t("Close")} onClick={calls.dismiss} />
      ) : (
        <>
          <IconButton
            icon={state.muted ? "microphone-off" : "microphone"}
            label={state.muted ? t("Unmute the microphone") : t("Mute the microphone")}
            aria-pressed={state.muted}
            onClick={() => calls.mute(!state.muted)}
          />
          {/* The camera, the sound and the screen are on the call's own screen, as on Android;
              in a conversation's bar only the microphone, the way to the call, and leaving. */}
          {inScreen && (
            <>
              <IconButton
                icon={state.camera ? "call" : "camera-off"}
                label={state.camera ? t("Turn the camera off") : t("Turn the camera on")}
                aria-pressed={state.camera}
                className="lit"
                onClick={() => calls.film(!state.camera)}
              />
              <IconButton
                icon={state.hearing ? "speaker" : "speaker-off"}
                label={state.hearing ? t("Turn the sound off") : t("Turn the sound on")}
                aria-pressed={!state.hearing}
                onClick={() => calls.listen(!state.hearing)}
              />
              {/* Not where a browser cannot show its screen, as on most phones. */}
              {"getDisplayMedia" in (navigator.mediaDevices ?? {}) && (
                <IconButton
                  icon="screen"
                  label={state.screen ? t("Stop showing your screen") : t("Show your screen")}
                  aria-pressed={state.screen}
                  className="lit"
                  onClick={() => calls.share(!state.screen)}
                />
              )}
              <GestureButton state={state} />
              <IconButton icon="thread" label={t("Back to the conversation")} onClick={() => calls.showScreen(false)} />
            </>
          )}
          {!inScreen && !elsewhere && <IconButton icon="open" label={t("Show the call")} onClick={() => calls.showScreen(true)} />}
          {/* The handset put down, as on iOS. */}
          <IconButton icon="hang-up" label={t("Leave the call")} className="hang-up" onClick={calls.leave} />
        </>
      )}
    </p>
  );
  return inScreen ? bar : <Unfold>{bar}</Unfold>;
}

/** One picture of a call, in a video element of the page. */
function Picture({ picture, name, own }: { picture: CallPicture; name: string; own?: boolean }) {
  const video = useRef<HTMLVideoElement>(null);
  // (By what is shown, not by the picture: whose it is may be told later, and the moving
  // picture is then the same.)
  const { show } = picture;
  useEffect(() => (video.current ? show(video.current) : undefined), [show]);
  // The shape of what is shown, its width to its height: known once the first of it has
  // come, and another when a phone is turned. The picture on the page takes that shape,
  // so that nothing is cut off and nothing black stands beside it (styles.css).
  const [shape, setShape] = useState<number>();
  useEffect(() => {
    const element = video.current;
    if (!element) return;
    const measure = () => {
      if (element.videoWidth > 0 && element.videoHeight > 0) setShape(element.videoWidth / element.videoHeight);
    };
    measure();
    element.addEventListener("loadedmetadata", measure);
    element.addEventListener("resize", measure);
    return () => {
      element.removeEventListener("loadedmetadata", measure);
      element.removeEventListener("resize", measure);
    };
  }, [show]);
  const what = picture.screen ? t("Screen of {name}", { name }) : t("Camera of {name}", { name });
  return (
    <figure
      className={["call-picture", picture.screen ? "screen" : "", own ? "own" : ""].join(" ").trim()}
      style={shape ? ({ "--shape": shape } as CSSProperties) : undefined}
    >
      {/* Our own is not played back to us as sound: there is none in it, and it is muted to be sure. */}
      <video ref={video} autoPlay playsInline muted aria-label={what} />
      <figcaption>{name}</figcaption>
    </figure>
  );
}

/**
 * What there is to see in the call that is going on: cameras and screens, side by side,
 * above the conversation it is in. Nothing when nobody shows anything.
 */
export function CallStage({ ownId, room }: { ownId: string; room: RoomSummary }) {
  const { state } = useContext(CallsContext);
  if (!state || state.over || state.pictures.length === 0) return null;
  const nameOf = (of: string) => {
    if (of === "own") return t("You");
    const member = state.members.find((m) => m.member_id === of);
    if (!member) return t("Someone");
    return memberName(state, room.in_call, member.user_id);
  };
  return (
    <div className="call-stage" role="group" aria-label={t("What is shown in the call")} data-own={ownId}>
      {state.pictures.map((picture) => (
        <Picture key={picture.id} picture={picture} name={nameOf(picture.of)} />
      ))}
    </div>
  );
}

/** That whoever is `unheard` hears and sees nothing of us, and why: the first by name, the others counted (as on Android and iOS). */
function unheardWords(unheard: Person[]): string {
  const name = unheard[0]!.display_name ?? localpart(unheard[0]!.user_id);
  if (unheard.length === 1) return t("{name} can't hear or see you: their identity changed.", { name });
  if (unheard.length === 2) return t("{name} and 1 other can't hear or see you: their identity changed.", { name });
  return t("{name} and {n} others can't hear or see you: their identity changed.", { name, n: unheard.length - 1 });
}

/**
 * That, for as long as it is so, among what is said over the top of the call; with the two ways to
 * settle it that the notice in the conversation has (RoomView.tsx), for the one who is named: the
 * next is named then. Once it is settled they hear and see us at once.
 */
function CallUnheard({ client, unheard }: { client: Client; unheard: Person[] }) {
  const { busy, problem, settle } = useSettling();
  const userId = unheard[0]!.user_id;
  return (
    <li className="call-unheard">
      <p>{unheardWords(unheard)}</p>
      {problem && <ErrorText text={problem} assertive />}
      <div className="call-notice-actions">
        <Button kind="text" disabled={busy} onClick={() => settle(client.withdrawVerification(userId))}>
          {t("Withdraw verification")}
        </Button>
        {/* (What follows is in a dialog of its own, over the call.) */}
        <Button kind="text" disabled={busy} onClick={() => settle(client.requestVerificationOfPerson(userId))}>
          {t("Verify again")}
        </Button>
      </div>
    </li>
  );
}

/**
 * The call with the whole page, as a phone shows one: the others large (their camera, or
 * who they are while they show nothing), our own camera small in a corner, and the bar of
 * the call below. Opened when a call is started or answered; the bar's way back leads to
 * the conversation, where the call goes on in its bar.
 */
export function CallScreen({ client, ownId, room }: { client: Client; ownId: string; room?: RoomSummary }) {
  const calls = useContext(CallsContext);
  const { state } = calls;
  if (!state || !calls.screen) return null;
  const nameOf = (of: string) => {
    const member = state.members.find((m) => m.member_id === of);
    if (!member) return t("Someone");
    return memberName(state, room?.in_call ?? [], member.user_id);
  };
  const theirs = state.pictures.filter((p) => p.of !== "own");
  const ours = state.pictures.find((p) => p.of === "own" && !p.screen);
  const others = state.members.filter((m) => !m.own && m.user_id !== ownId);
  // Who is shown while nobody shows a picture: the other one of a conversation of two, else
  // the room; and with nobody else there, that they are being called, while nobody has been
  // yet; once someone was, who left last, until the call ends.
  const name = callName(state, room);
  const two = (room?.member_count ?? 0) <= 2;
  const alone = !state.over && others.length === 0;
  // Or that the other is waited for, who may be back any moment.
  const awaited = !state.over && others.every((m) => state.away.some((away) => away.member_id === m.member_id)) ? waitWords(state) : undefined;
  // Who cannot be heard or seen, and why (on an SFU this device may not use), in the core's
  // words: over the top of the call, as on Android and iOS, in the order they are in it, a
  // person's devices once.
  const unreachable = state.over ? [] : [...new Set(state.members.flatMap((m) => state.unreachable[m.member_id] ?? []))];
  // And who cannot hear or see us, their identity having changed since they were verified.
  const unheard = state.over ? [] : state.unheard;
  return createPortal(
    <section className="call-screen" aria-label={t("The call")}>
      <div className="call-view">
        <div className="call-over">
          {/* (There from the start, empty, as the gestures under it; and a list inside it, which a list that is a status itself no longer is.) */}
          <div className="call-notices" role="status">
            {(unreachable.length > 0 || unheard.length > 0) && (
              <ul>
                {unreachable.map((why) => (
                  <li key={why}>{why}</li>
                ))}
                {unheard.length > 0 && <CallUnheard key={unheard[0]!.user_id} client={client} unheard={unheard} />}
              </ul>
            )}
          </div>
          {!state.over && <Gestures state={state} nameOf={(of) => (state.members.some((m) => m.own && m.member_id === of) ? t("You") : nameOf(of))} />}
        </div>
        {theirs.length === 0 && (
          <div className="call-face">
            <Avatar client={client} id={room ? pictureId(room) : state.roomId} url={room?.avatar_url} name={name} />
            <h2>{name}</h2>
            {awaited && <p>{awaited}</p>}
            {alone && (
              <p>{state.left ? leftWords(state.left) : two ? t("Calling {name}…", { name }) : t("Waiting for the others…")}</p>
            )}
          </div>
        )}
        {state.pictures.length > 0 && (
          <div
            className={theirs.length > 0 ? "call-stage" : "call-stage alone"}
            role="group"
            aria-label={t("What is shown in the call")}
            data-own={ownId}
            style={{ "--n": Math.max(1, theirs.length) } as CSSProperties}
          >
            {theirs.map((picture) => (
              <Picture key={picture.id} picture={picture} name={nameOf(picture.of)} />
            ))}
            {ours && <Picture key={ours.id} picture={ours} name={t("You")} own />}
          </div>
        )}
      </div>
      <CallBar ownId={ownId} room={room} inScreen />
    </section>,
    overPage(),
  );
}
