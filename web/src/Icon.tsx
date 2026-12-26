import { type ButtonHTMLAttributes, type ReactNode, useState, type Ref } from "react";

// One set of drawings for the buttons that are an action rather than an answer: lines of
// one weight on a 24 by 24 grid, in the colour of the text around them. A button that asks
// for a decision ("Create room", "They match") keeps its words; but for a ring's answers and
// leaving a call, which are drawn as a telephone's are.

const DRAWINGS = {
  back: <path d="m15 18-6-6 6-6" />,
  // (Further, to a page behind a row: the back chevron turned round.)
  onward: <path d="m9 18 6-6-6-6" />,
  down: <path d="m6 9 6 6 6-6" />,
  download: <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M7 10l5 5 5-5M12 15V3" />,
  // The formatting bar's: a letter T, then each mark as it shows.
  format: <path d="M5 6h14M12 6v13M8 19h8" />,
  bold: <path d="M7 5h6a3.5 3.5 0 0 1 0 7H7zM7 12h7a3.5 3.5 0 0 1 0 7H7z" />,
  italic: <path d="M10 5h8M6 19h8M14 5l-4 14" />,
  underline: <path d="M7 4v7a5 5 0 0 0 10 0V4M6 20h12" />,
  strike: <path d="M5 12h14M16 7.5C15.5 6 14 5 12 5c-2.5 0-4 1.3-4 3 0 1.5 1 2.4 3 3M8 16.5c.5 1.5 2 2.5 4 2.5 2.5 0 4-1.3 4-3 0-.8-.3-1.5-1-2" />,
  code: <path d="M9 8l-4 4 4 4M15 8l4 4-4 4" />,
  quote: <path d="M5 5v14M10 8h9M10 12h9M10 16h6" />,
  bullets: <path d="M10 6h10M10 12h10M10 18h10M5 6h.01M5 12h.01M5 18h.01" />,
  numbers: <path d="M10 6h10M10 12h10M10 18h10M4 5l1.5-1v5M4 14.5c0-1 .7-1.5 1.5-1.5S7 13.5 7 14.3c0 1.2-3 2-3 3.7h3" />,
  search: (
    <>
      <circle cx="11" cy="11" r="7" />
      <path d="m20 20-4-4" />
    </>
  ),
  invite: (
    <>
      <circle cx="9" cy="8" r="4" />
      <path d="M2 21v-1a6 6 0 0 1 6-6h2a6 6 0 0 1 6 6v1M19 8v6M16 11h6" />
    </>
  ),
  // A telephone's handset, and the same put down: for answering and joining a call, and
  // for declining one and leaving it.
  phone: <path d="M5 3L8.5 3L10 7.5L8 9.5A12 12 0 0 0 14.5 16L16.5 14L21 15.5L21 19A2 2 0 0 1 19 21A17 17 0 0 1 3 5A2 2 0 0 1 5 3Z" />,
  "hang-up": (
    <path d="M21.73 13.22L19.6 15.34L15.95 13.52L15.95 11.09A10.32 10.32 0 0 0 8.05 11.09L8.05 13.52L4.4 15.34L2.27 13.22A1.72 1.72 0 0 1 2.27 10.78A14.62 14.62 0 0 1 21.73 10.78A1.72 1.72 0 0 1 21.73 13.22Z" />
  ),
  leave: <path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4M16 17l5-5-5-5M21 12H9" />,
  call: (
    <>
      <rect x="2" y="6" width="13" height="12" rx="2" />
      <path d="m15 10 6-3v10l-6-3" />
    </>
  ),
  "camera-off": (
    <>
      <rect x="2" y="6" width="13" height="12" rx="2" />
      <path d="m15 10 6-3v10l-6-3M3 3l18 18" />
    </>
  ),
  screen: (
    <>
      <rect x="3" y="4" width="18" height="12" rx="2" />
      <path d="M8 20h8M12 16v4" />
    </>
  ),
  "sign-out": <path d="M12 3v9M18.4 6.6a9 9 0 1 1-12.8 0" />,
  lock: (
    <>
      <rect x="5" y="11" width="14" height="10" rx="2" />
      <path d="M8 11V7a4 4 0 0 1 8 0v4" />
    </>
  ),
  // The same lock open, its shackle lifted out on one side: a room that is not encrypted.
  "lock-open": (
    <>
      <rect x="5" y="11" width="14" height="10" rx="2" />
      <path d="M8 11V7a4 4 0 0 1 7.9-1" />
    </>
  ),
  // A globe: a room anyone may join.
  public: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M3 12h18M12 3c2.3 2.4 3.5 5.4 3.5 9s-1.2 6.6-3.5 9c-2.3-2.4-3.5-5.4-3.5-9s1.2-6.6 3.5-9Z" />
    </>
  ),
  reply: <path d="m9 14-5-5 5-5M4 9h10a6 6 0 0 1 6 6v4" />,
  arrange: <path d="M4 6h16M7 12h10M10 18h4" />,
  forward: <path d="m15 14 5-5-5-5M20 9H10a6 6 0 0 0-6 6v4" />,
  thread: <path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2ZM8 8h8M8 12h5" />,
  report: <path d="M5 22V4M5 4h13l-2.5 4L18 12H5" />,
  // A bell, and the same struck through: how much is heard of a room, at the head of its info.
  bell: <path d="M6 9a6 6 0 0 1 12 0c0 6 2.5 8 2.5 8h-17S6 15 6 9M10 21h4" />,
  "bell-off": <path d="M8.5 4.1A6 6 0 0 1 18 9c0 2.6.5 4.5 1 5.8M17 17H3.5S6 15 6 9c0-.8.1-1.5.4-2.2M10 21h4M3 3l18 18" />,
  // A clock with the hand turned back: what was said before, shared with whoever is asked
  // in (MSC4268), on a room's info and on such a message.
  history: <path d="M3 12a9 9 0 1 0 2.6-6.4L3 8M3 3v5h5M12 7v5l3 2" />,
  // Handed to others, through what the browser or the device offers for it: a node that
  // branches to two.
  share: (
    <>
      <circle cx="18" cy="5" r="3" />
      <circle cx="6" cy="12" r="3" />
      <circle cx="18" cy="19" r="3" />
      <path d="m8.6 13.5 6.8 4M15.4 6.5l-6.8 4" />
    </>
  ),
  link: <path d="M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7l-1.7 1.7M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7l1.7-1.7" />,
  open: <path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6M15 3h6v6M10 14 21 3" />,
  person: <path d="M20 21v-2a4 4 0 0 0-4-4H8a4 4 0 0 0-4 4v2M12 3a4 4 0 1 0 0 8 4 4 0 0 0 0-8Z" />,
  react: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M8 14.5s1.5 2 4 2 4-2 4-2M9 9.5h.01M15 9.5h.01" />
    </>
  ),
  // A raised hand, in a call.
  hand: <path d="M7 14V6.5a1.5 1.5 0 0 1 3 0V11M10 11V4.5a1.5 1.5 0 0 1 3 0V11M13 11V5.5a1.5 1.5 0 0 1 3 0V11M16 11V8.5a1.5 1.5 0 0 1 3 0V15a7 7 0 0 1-7 7h-.4a7 7 0 0 1-5.4-2.6L3.4 15.9a1.6 1.6 0 0 1 2.4-2.1L7 15" />,
  gif: <path d="M9.2 9.7a3.7 3.7 0 1 0 .5 4.6v-2.1H7.3M13.2 8.4v7.2M16.8 15.6V8.4h4.4M16.8 12h3.4" />,
  sticker: (
    <>
      <path d="M14 3H7a4 4 0 0 0-4 4v10a4 4 0 0 0 4 4h10a4 4 0 0 0 4-4v-7Z" />
      <path d="M14 3v4a3 3 0 0 0 3 3h4M8.5 14.5s1.2 1.5 3.5 1.5 3.5-1.5 3.5-1.5M9 10.5h.01" />
    </>
  ),
  pin: <path d="M12 17v5M9 3h6l-1 6 3 3v2H7v-2l3-3Z" />,
  // An open book (the licences, the community rules).
  book: <path d="M12 7v14M12 7a4 4 0 0 0-4-4H3v15h6a3 3 0 0 1 3 3M12 7a4 4 0 0 1 4-4h5v15h-6a3 3 0 0 0-3 3" />,
  edit: <path d="M13 20h8M16.5 3.6a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z" />,
  more: <path d="M5 12h.01M12 12h.01M19 12h.01" strokeWidth="3" />,
  copy: <path d="M9 9h10a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H9a1 1 0 0 1-1-1V10a1 1 0 0 1 1-1ZM16 9V5a1 1 0 0 0-1-1H5a1 1 0 0 0-1 1v10a1 1 0 0 0 1 1h3" />,
  delete: <path d="M3 6h18M8 6V4a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v2M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6M10 11v6M14 11v6" />,
  close: <path d="M18 6 6 18M6 6l12 12" />,
  // A paper clip, as Material's "attach file" but upright.
  microphone: (
    <>
      <rect x="9" y="2" width="6" height="12" rx="3" />
      <path d="M5 11a7 7 0 0 0 14 0M12 18v4" />
    </>
  ),
  "microphone-off": (
    <>
      <rect x="9" y="2" width="6" height="12" rx="3" />
      <path d="M5 11a7 7 0 0 0 14 0M12 18v4M4 3l16 18" />
    </>
  ),
  send: <path d="M21.5 12 4.5 4.5 8 12l-3.5 7.5ZM8 12h6" />,
  save: <path d="M20 6 9 17l-5-5" />,
  // A poll: three bars of different lengths, as Android draws it.
  poll: <path d="M5 20V12M12 20V4M19 20v-6" />,
  // A camera for photos, as Android draws it.
  photo: <path d="M4 7h3l2-2h6l2 2h3a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V8a1 1 0 0 1 1-1ZM12 16a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z" />,
  // The system's picker of photos and videos (the attach panel's Gallery): a picture in its
  // frame, a sun over a hill, as Android and iOS draw it.
  gallery: (
    <>
      <path d="M5 4h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2ZM21 15l-4.5-4.5L5 20" />
      <circle cx="9" cy="9.5" r="1.75" />
    </>
  ),
  // A sound's play and pause, as Android draws them.
  play: <path d="M7 4v16l13-8Z" />,
  pause: <path d="M8 5v14M16 5v14" />,
  stop: <rect x="6" y="6" width="12" height="12" rx="1" fill="currentColor" />,
  speaker: <path d="M11 5 6 9H2v6h4l5 4ZM15.5 8.5a5 5 0 0 1 0 7M19 5a10 10 0 0 1 0 14" />,
  // A bell struck through: a room the user muted, on its row in the list (as Element X marks one).
  muted: <path d="M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9M10 21a2 2 0 0 0 4 0M3 3l18 18" />,
  // A filter that leaves nothing (the room list's empty page): lines shorter one under another.
  filter: <path d="M4 7h16M7 12h10M10 17h4" />,
  // A window with a pane at its side: how the list beside the conversation shows.
  panel: (
    <>
      <rect x="3" y="4" width="18" height="16" rx="2" />
      <path d="M9 4v16" />
    </>
  ),
  "speaker-off": <path d="M11 5 6 9H2v6h4l5 4ZM22 9l-6 6M16 9l6 6" />,
  // A painter's palette: how the app looks, in the settings.
  palette: <path d="M12 3a9 9 0 0 0 0 18c1.4 0 2.2-1 2.2-2.1 0-1.5-1.2-1.8-1.2-3 0-1 .8-1.7 1.9-1.7H17a4 4 0 0 0 4-4C21 6.2 17 3 12 3ZM7.5 12h.01M9.5 7.8h.01M14.5 7.5h.01" />,
  // A shield: the account vouches for it, or does not.
  verified: (
    <>
      <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10Z" />
      <path d="m9 12 2 2 4-4" />
    </>
  ),
  unverified: (
    <>
      <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10Z" />
      <path d="M12 8v4M12 16h.01" />
    </>
  ),
  // The same shield bare, for who may do what in a room ("Roles & permissions"); and a
  // number sign, for what a room is called by the server (its ID).
  shield: <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10Z" />,
  hash: <path d="M4 9h16M4 15h16M10 3 8 21M16 3l-2 18" />,
  // What can be started from the list's "+": a room, a space (rooms
  // side by side), and joining one.
  minus: <path d="M5 12h14" />,
  place: (
    <>
      <path d="M12 21s-7-6.2-7-12a7 7 0 0 1 14 0c0 5.8-7 12-7 12Z" />
      <circle cx="12" cy="9" r="2.5" />
    </>
  ),
  locate: (
    <>
      <circle cx="12" cy="12" r="7" />
      <circle cx="12" cy="12" r="2" />
      <path d="M12 2v3M12 19v3M2 12h3M19 12h3" />
    </>
  ),
  plus: <path d="M12 5v14M5 12h14" />,
  room: <path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2Z" />,
  space: <path d="M5 4h4a1 1 0 0 1 1 1v4a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1ZM15 4h4a1 1 0 0 1 1 1v4a1 1 0 0 1-1 1h-4a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1ZM5 14h4a1 1 0 0 1 1 1v4a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1v-4a1 1 0 0 1 1-1ZM15 14h4a1 1 0 0 1 1 1v4a1 1 0 0 1-1 1h-4a1 1 0 0 1-1-1v-4a1 1 0 0 1 1-1Z" />,
  join: <path d="M15 3h4a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-4M10 17l5-5-5-5M15 12H3" />,
  // What the room's info panel holds and leads to: the panel
  // itself, the people, the files, the settings.
  info: <path d="M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20ZM12 16v-5M12 8h.01" />,
  help: <path d="M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20ZM9.1 9a3 3 0 0 1 5.8 1c0 2-3 3-3 3M12 17h.01" />,
  mail: <path d="M4 5h16a1 1 0 0 1 1 1v12a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1ZM3.5 6.5 12 13l8.5-6.5" />,
  people: <path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2M9 3a4 4 0 1 0 0 8 4 4 0 0 0 0-8ZM22 21v-2a4 4 0 0 0-3-3.9M16 3.1a4 4 0 0 1 0 7.8" />,
  file: <path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8Zm0 0v5h5M9 13h6M9 17h6" />,
  settings: <path d="M4 6h9M17 6h3M4 12h3M11 12h9M4 18h11M19 18h1M15 4v4M9 10v4M17 16v4" />,
  // What can be done about a room in the list's menu of it, as Android draws them: kept as a
  // favourite (a star), put aside (down the list), marked read (a bubble with a tick) and as
  // not read yet (a bubble with a dot at its corner).
  favourite: <path d="M12 3.2l2.4 6.1 6.5.4-5 4.2 1.6 6.3-5.5-3.5-5.5 3.5 1.6-6.3-5-4.2 6.5-.4Z" />,
  "low-priority": <path d="M4 6h9M4 12h6M4 18h6M18 5v14M14.5 15.5 18 19l3.5-3.5" />,
  read: <path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2ZM8.5 10l2.5 2.5 4.5-4.5" />,
  unread: (
    <>
      <path d="M13 3H5a2 2 0 0 0-2 2v16l4-4h12a2 2 0 0 0 2-2v-5" />
      <circle cx="19" cy="5" r="2.5" />
    </>
  ),
  // What a row of the settings does, as Android draws them: a key, for a password or a
  // recovery key; a device of one's own, to verify with; once more from the start, for a new
  // identity; up, to a newer version of a room; and the keys of a keyboard, for its shortcuts.
  // What a hidden field holds, shown or hidden again (TextInput.tsx): an eye, and the eye struck through.
  eye: (
    <>
      <path d="M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12Z" />
      <circle cx="12" cy="12" r="3" />
    </>
  ),
  "eye-off": <path d="M9.9 5.2A9.6 9.6 0 0 1 12 5c6.4 0 10 7 10 7a17 17 0 0 1-2.4 3.3M14.1 14.1a3 3 0 0 1-4.2-4.2M17.5 17.5A10 10 0 0 1 12 19c-6.4 0-10-7-10-7a17 17 0 0 1 4.5-5.5M2 2l20 20" />,
  key: (
    <>
      <circle cx="7.5" cy="15.5" r="4.5" />
      <path d="M10.7 12.3 21 2M17 6l3 3M14.5 8.5l2 2" />
    </>
  ),
  device: <path d="M8 2h8a2 2 0 0 1 2 2v16a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2ZM11 18h2" />,
  again: <path d="M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5" />,
  upgrade: <path d="M12 19V5M5 12l7-7 7 7" />,
  keyboard: <path d="M4 6h16a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2ZM6 10h.01M10 10h.01M14 10h.01M18 10h.01M8 14h8" />,
  // A banner's (Banner.tsx): no connection, and something wrong. As Android's Drawing.Offline and
  // Drawing.Warning.
  offline: <path d="M5 12.6a10 10 0 0 1 3.3-2.1M2 8.8a15 15 0 0 1 4.3-2.7M10.7 5.1A15 15 0 0 1 22 8.8M16.7 10.9A10 10 0 0 1 19 12.6M8.5 16.4a5 5 0 0 1 7 0M12 20h.01M2 2l20 20" />,
  warning: <path d="M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0ZM12 9v4M12 17h.01" />,
  // One of a few to choose, in a menu, as Material draws its radio button: a ring, and a dot
  // in it for the one chosen (ListRow.tsx).
  "radio-off": <circle cx="12" cy="12" r="9" />,
  "radio-on": (
    <>
      <circle cx="12" cy="12" r="9" />
      <circle cx="12" cy="12" r="5" fill="currentColor" stroke="none" />
    </>
  ),
} satisfies Record<string, ReactNode>;

export type IconName = keyof typeof DRAWINGS;

/** The drawing alone: beside words, or where something else names it. */
export function Icon({ name }: { name: IconName }) {
  return (
    <svg className="icon" viewBox="0 0 24 24" aria-hidden="true">
      {DRAWINGS[name]}
    </svg>
  );
}

/**
 * A drawing that becomes another in the same place: the new one grows and fades in as the
 * one before shrinks and fades out (styles.css, at the motion token "short"). The button it is
 * in stays the same button, and keeps the keyboard's focus.
 */
function SwappedIcon({ name }: { name: IconName }) {
  const [shown, setShown] = useState<{ now: IconName; was?: IconName }>({ now: name });
  if (shown.now !== name) setShown({ now: name, was: shown.now });
  return (
    <span className="swapped">
      {shown.was && (
        <span key={`was ${shown.was}`} className="going">
          <Icon name={shown.was} />
        </span>
      )}
      <span key={shown.now} className={shown.was ? "coming" : undefined}>
        <Icon name={shown.now} />
      </span>
    </span>
  );
}

/**
 * A button that is a drawing. `label` is what it does: read out by a screen reader, and
 * shown when the pointer rests on it. With `swap`, a drawing that changes changes over
 * rather than at once (the composer's microphone that becomes the way to send). `filled` in
 * its class is the composer's main drawing (send, record, save) and a voice message's play.
 */
export function IconButton({
  icon,
  label,
  className,
  swap,
  ...button
}: { icon: IconName; label: string; swap?: boolean; ref?: Ref<HTMLButtonElement> } & ButtonHTMLAttributes<HTMLButtonElement>) {
  const classes = ["icon-button", className].filter(Boolean).join(" ");
  return (
    <button type="button" {...button} className={classes} aria-label={label} title={label}>
      {swap ? <SwappedIcon name={icon} /> : <Icon name={icon} />}
    </button>
  );
}
