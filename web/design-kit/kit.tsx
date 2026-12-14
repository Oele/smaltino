// The design kit: the web app's own components, as one script for the design system and the
// design canvas, where a mock-up is built from them instead of from drawings of them
// (scripts/build-design-kit.sh builds it into the design system's components/bundle.js and
// bundle.css; their props are documented in its components/index.d.ts). Nothing here draws a
// row, a header or a picture itself: ListRow, SectionHeader, RoomRow, Avatar and Icon are
// src/'s, unchanged. What they ask of the app is stood in for: its client by a name
// (`KIT_CLIENT`), its translations, pictures and picture rules by stubs/ (English; a picture
// only as a plain disc of a colour; everything shown). No network, no core.
//
// Two thin wrappers, for a page that has no client and no core's view models: RoomRow takes
// a room's name, what was said last and how much waits, and makes the view model the app's
// RoomRow takes from that; Avatar takes a name and a hue. SmaltinoRoot is the app's page
// around them: its styles (bundle.css) hold inside it only, and it is light or dark as the
// page it is on says, or as it is told.
import { type CSSProperties, type ReactNode, useEffect, useState } from "react";
import { Avatar as AppAvatar } from "../src/Avatar";
import type { Client, Person, RoomSummary } from "../src/core";
import { hueOf } from "../src/hue";
import { RoomRow as AppRoomRow } from "../src/RoomRow";
import { pictureOf } from "./stubs/media";

export { Icon, IconButton } from "../src/Icon";
export { ListRow } from "../src/ListRow";
export { SectionHeader } from "../src/SectionHeader";
export { Banner } from "../src/Banner";
export { Button } from "../src/Button";
export { Segmented, Chip, ChipSet, Select } from "../src/Choices";
export { TextInput, SearchField } from "../src/TextInput";

/** Who the kit is signed in as: no one, but the components ask (a call's line leaves the user out). */
const KIT_CLIENT = { userId: "@you" } as unknown as Client;

type Theme = "light" | "dark" | "black";

/** The page's theme as the design system's or canvas's page sets it on <html>, followed as it changes. */
function usePageTheme(): Theme | undefined {
  const read = () => themeOf(document.documentElement.getAttribute("data-theme"));
  const [theme, setTheme] = useState(read);
  useEffect(() => {
    const watch = new MutationObserver(() => setTheme(read()));
    watch.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    return () => watch.disconnect();
  }, []);
  return theme;
}

function themeOf(value: unknown): Theme | undefined {
  return value === "light" || value === "dark" || value === "black" ? value : undefined;
}

/**
 * The app's page, around the kit's components: its tokens, colours, type and the rules of
 * styles.css hold inside it (bundle.css scopes them to it). `theme`: light, dark or black;
 * without one, as the page says (<html data-theme>), else as the device is set.
 */
export function SmaltinoRoot({ theme, className, style, children }: { theme?: Theme; className?: string; style?: CSSProperties; children?: ReactNode }) {
  const page = usePageTheme();
  const chosen = themeOf(theme) ?? page;
  return (
    <div
      className={className ? `smaltino-kit ${className}` : "smaltino-kit"}
      data-theme={chosen === "black" ? "dark" : chosen}
      data-black={chosen === "black" ? "" : undefined}
      style={style}
    >
      {children}
    </div>
  );
}

/** A Matrix ID for `name` whose colour (hue.ts) is `hue`, one to six; without one, the name's own. */
function idFor(name: string, hue: unknown): string {
  const wanted = Number(hue);
  if (!(Number.isInteger(wanted) && wanted >= 1 && wanted <= 6)) return `!${name}`;
  for (let n = 0; ; n += 1) {
    const id = `!${name}-${n}`;
    if (hueOf(id) === `hue-${wanted}`) return id;
  }
}

/** (A canvas hands what is written on an element as words: "2", "true".) */
function count(value: unknown): number {
  const n = Number(value);
  return Number.isFinite(n) && n > 0 ? Math.floor(n) : 0;
}

function yes(value: unknown): boolean {
  return value === true || value === "true" || value === "";
}

/** Today at `time` ("06:29"), as a moment: the app says it as a time of day. */
function today(time: string | undefined): number {
  const at = /^(\d{1,2}):(\d{2})$/.exec(time ?? "");
  const moment = new Date();
  if (at) moment.setHours(Number(at[1]), Number(at[2]), 0, 0);
  return moment.getTime();
}

function person(name: string): Person {
  return { user_id: `@${name.toLowerCase().replace(/[^a-z0-9]+/g, ".")}`, display_name: name, avatar_url: null };
}

export interface RoomRowProps {
  /** The room's name. */
  name: string;
  /** Its colour, one to six (hue.ts), when it has no picture; else the name decides. */
  hue?: number | string;
  /** A picture that is a plain disc of this CSS colour, instead of the letter. */
  picture?: string;
  /** What was said last, and by whom; `own`: by the user ("You: …"). */
  said?: string;
  sender?: string;
  own?: boolean | string;
  /** When it was said, today: "06:29". */
  time?: string;
  /** How much waits to be read; `mentions`: how much of it names the user (the badge in error). */
  unread?: number | string;
  mentions?: number | string;
  /** An invitation, from this person: the row says so, its name in weight 600. */
  invitedBy?: string;
  /** Who is in a call in it, by name: a call's mark beside the badge. */
  inCall?: string[] | string;
  /** The one that is open: lit as chosen. */
  current?: boolean | string;
  onSelect?: () => void;
}

/** A room in the list: the app's RoomRow, given a room made of these words. */
export function RoomRow({ name, hue, picture, said, sender, own, time, unread, mentions, invitedBy, inCall, current, onSelect }: RoomRowProps) {
  const waiting = count(unread);
  const callers = typeof inCall === "string" ? inCall.split(",").map((n) => n.trim()).filter(Boolean) : (inCall ?? []);
  const room: RoomSummary = {
    id: idFor(name, hue),
    name,
    avatar_url: picture ? pictureOf(picture) : null,
    topic: null,
    membership: invitedBy ? "invited" : "joined",
    is_direct: false,
    direct_with: null,
    replaced_by: null,
    replaces: null,
    is_encrypted: false,
    unread_messages: waiting,
    unread_notifications: waiting,
    unread_mentions: count(mentions),
    marked_unread: false,
    is_favourite: false,
    is_low_priority: false,
    is_public: false,
    is_space: false,
    member_count: 2,
    inviter: invitedBy ? person(invitedBy) : null,
    in_call: callers.map(person),
    latest: said === undefined || invitedBy ? null : { sender: sender ?? "", is_own: yes(own), text: said, timestamp: today(time), is_failed: false },
    is_muted: false,
    group_notifications: false,
  };
  return <AppRoomRow client={KIT_CLIENT} room={room} current={yes(current)} onSelect={onSelect ?? (() => {})} />;
}

/** Someone's or a room's picture: the app's Avatar, its letter in the colour `hue` (one to six), or a plain disc of `picture`. */
export function Avatar({ name, hue, picture, small, tiny }: { name: string; hue?: number | string; picture?: string; small?: boolean | string; tiny?: boolean | string }) {
  return <AppAvatar client={KIT_CLIENT} id={idFor(name, hue)} url={picture ? pictureOf(picture) : null} name={name} small={yes(small)} tiny={yes(tiny)} />;
}
