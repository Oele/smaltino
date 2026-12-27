import { Fragment, type KeyboardEvent, type MouseEvent, type ReactNode, useEffect, useLayoutEffect, useRef, useState, createContext, useContext } from "react";
import { holdPackPicture } from "./PackPicture";
import type { Held } from "./media";
import { createPortal } from "react-dom";
import { Avatar } from "./Avatar";
import type { Client, MessageLink } from "./core";
import { IconButton } from "./Icon";
import { t } from "./i18n";
import { Toasts } from "./Toast";

/**
 * An address in running text: with `http://` or `https://`, or written from `www.` on with a
 * dot after that (followed as `https://`, `withScheme`). As on Android (Formatted.kt) and on
 * iOS (Links.swift).
 */
export const URL_IN_TEXT = /https?:\/\/[^\s<>"']+|(?<![\w.@/:-])www\.[^\s<>"'.]+\.[^\s<>"']+/g;

/** Where an address leads: one written from `www.` on, to `https://` and it. */
export function withScheme(address: string): string {
  return address.startsWith("www.") ? `https://${address}` : address;
}

/** Whether `text` holds an address. */
export function hasAddress(text: string): boolean {
  return new RegExp(URL_IN_TEXT.source).test(text);
}

/** Where an address in running text ends: punctuation after it belongs to the sentence. */
function trimmed(url: string): string {
  let end = url.length;
  while (end > 0 && ".,;:!?'\"".includes(url[end - 1]!)) end -= 1;
  // A closing bracket belongs to the address only if it was opened inside it.
  while (end > 0 && url[end - 1] === ")" && !url.slice(0, end).includes("(")) end -= 1;
  return url.slice(0, end);
}

/** A server as an address of Matrix ends in one: a name (of as many labels as an ID has room for) or an address literal, and a port. */
const SERVER_LABEL = "[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?";
const SERVER = `(?<host>${SERVER_LABEL}(?:\\.${SERVER_LABEL}){0,126}|\\[[a-f0-9:.]+\\])(?::(?<port>\\d{1,5}))?`;
/**
 * A person's or a room's address written out, "@ada:example.org" or "#kiln:example.org", with
 * nothing against it but what words are put between. Web addresses and code between backticks
 * are taken whole first, so that nothing in them is one.
 */
const MATRIX_ID_IN_TEXT = new RegExp(
  `(?:${URL_IN_TEXT.source})|\`\`\`[\\s\\S]*?(?:\`\`\`|$)|\`\`[\\s\\S]*?\`\`|\`[^\`\\n]*\`|` +
    `(?<=^|[\\s([{<"'“‘«,;])(?<id>[@#][a-z0-9._=+/-]+:${SERVER})(?=[.:]*(?:$|[\\s)\\]}>"'”’»,;!?…]))`,
  "gi",
);

/**
 * Whether what stands after the colon is a server's name, told without asking anyone: one with
 * a dot or a port, or an address literal. Not the "30" of "#12:30" or the "print" of "@media:print".
 */
function isServer(host: string, port: string | undefined): boolean {
  if (port !== undefined && Number(port) > 65535) return false;
  if (host.startsWith("[")) return URL.canParse(`https://${host}`);
  if (/^[\d.]+$/.test(host)) return host.split(".").length === 4 && URL.canParse(`https://${host}`);
  return host.includes(".") ? /[a-z]/i.test(host.slice(host.lastIndexOf(".") + 1)) : port !== undefined || host.toLowerCase() === "localhost";
}

/** The people's and rooms' addresses written out in `text`. As on Android (TypedIds.kt) and on iOS (Links.swift). */
function typedIds(text: string): { at: number; id: string }[] {
  if (!text.includes(":") || !/[@#]/.test(text)) return [];
  return [...text.matchAll(MATRIX_ID_IN_TEXT)].flatMap(({ index, groups }) => {
    const { id, host, port } = groups ?? {};
    return id && host && id.length <= 255 && isServer(host, port) ? [{ at: index, id }] : [];
  });
}

/** A stretch of text; with `link`, one that leads there. `typed`: an address of Matrix written out. */
type Piece = { text: string; link?: string; typed?: boolean };

/** Splits text into plain stretches, web addresses, and addresses of people and rooms. */
function pieces(text: string): Piece[] {
  const links: (Piece & { at: number })[] = [];
  for (const match of text.matchAll(URL_IN_TEXT)) {
    const url = trimmed(match[0]);
    if (url) links.push({ at: match.index, text: url, link: withScheme(url) });
  }
  for (const { at, id } of typedIds(text)) links.push({ at, text: id, link: `https://matrix.to/#/${id.replaceAll("/", "%2F")}`, typed: true });
  const found: Piece[] = [];
  let at = 0;
  for (const { at: start, ...link } of links.sort((a, b) => a.at - b.at)) {
    if (start > at) found.push({ text: text.slice(at, start) });
    found.push(link);
    at = start + link.text.length;
  }
  if (at < text.length) found.push({ text: text.slice(at) });
  return found;
}

/** Links leave the app: a new tab, and no handle on this one for the page they open. */
const OUTSIDE = { target: "_blank", rel: "noopener noreferrer" };

/**
 * Marks a link made of a person's address written out: it stays the address as it was
 * written, where a mention is drawn as a pill with the name they go by.
 */
const TYPED = "typed-id";

/**
 * "@room" by itself among words, as the core knows a name written there (`stands_alone`,
 * timeline.rs): a mention of everyone, where the message is one (`names_room`).
 */
const ROOM_IN_TEXT = /(?<![^\s([{"'“‘«¿])@room(?=[,.;:!?)\]}"'’”»…]*(?:\s|$))/;
/** The pill that such a mention is, as a person's. */
const ROOM_PILL = "room-pill";

/** Plain words, with the addresses in them as links; with `namesRoom`, "@room" as a mention. */
function Plain({ text, namesRoom = false }: { text: string; namesRoom?: boolean }): ReactNode {
  return pieces(text).map((piece, index) =>
    piece.link ? (
      <a key={index} href={piece.link} className={piece.typed ? TYPED : undefined} {...OUTSIDE}>
        {piece.text}
      </a>
    ) : namesRoom ? (
      piece.text.split(ROOM_IN_TEXT).map((words, at) => (
        <Fragment key={`${index} ${at}`}>
          {at > 0 && <span className={ROOM_PILL}>@room</span>}
          {words}
        </Fragment>
      ))
    ) : (
      piece.text
    ),
  );
}

/** Makes "@room" in the words under `root` the mention it is, as `Plain` does. */
function markRoom(root: HTMLElement) {
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const texts: Text[] = [];
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (!node.parentElement?.closest(`a, code, pre, .${ROOM_PILL}`)) texts.push(node as Text);
  }
  for (const node of texts) {
    const parts = node.data.split(ROOM_IN_TEXT);
    if (parts.length === 1) continue;
    node.replaceWith(
      ...parts.flatMap((words, at) => {
        if (at === 0) return [words];
        const pill = document.createElement("span");
        pill.className = ROOM_PILL;
        pill.textContent = "@room";
        return [pill, words];
      }),
    );
  }
}

/** Makes every link under `root` open outside, and turns bare addresses in its text into links. */
function prepareLinks(root: HTMLElement) {
  const texts: Text[] = [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (!(node.parentElement?.closest("a, code, pre") ?? false)) texts.push(node as Text);
  }
  for (const node of texts) {
    const parts = pieces(node.data);
    if (!parts.some((part) => part.link)) continue;
    node.replaceWith(
      ...parts.map((part) => {
        if (!part.link) return document.createTextNode(part.text);
        const link = document.createElement("a");
        link.href = part.link;
        if (part.typed) link.className = TYPED;
        link.textContent = part.text;
        return link;
      }),
    );
  }
  for (const link of root.querySelectorAll("a")) Object.assign(link, OUTSIDE);
}

/**
 * Follows a link into Matrix (to a room or a message) inside the app. Given the link's
 * address; absent where links are just links.
 */
export const MatrixLinks = createContext<((href: string) => void) | undefined>(undefined);

/** Someone as a mention shows them: the name they go by in the room, and their picture. */
export type Named = { name: string; avatarUrl?: string | null };

/**
 * The people of the room the messages are in, for mentions of them. `lookup` is empty until
 * `want` was called and the room's members have come; someone who is not in the room is
 * never found.
 */
export const People = createContext<
  { client: Client; me: string; lookup: (userId: string) => Named | undefined; want: () => void } | undefined
>(undefined);

/**
 * What stands in a mention's link: the person's picture and the name they go by now, as in
 * Element, whatever words the writer's app put there (Element X puts the Matrix ID). Until
 * that is known, and for someone not in the room, those words.
 */
function Pill({ userId, written }: { userId: string; written: string }) {
  const people = useContext(People);
  useEffect(() => people?.want(), [people]);
  const person = people?.lookup(userId);
  if (!people || !person) return written;
  return (
    <>
      <Avatar client={people.client} id={userId} url={person.avatarUrl} name={person.name} tiny />
      {person.name}
    </>
  );
}

/** A mention in a message: the link that stands for someone, and the words in it as written. */
type Mentioned = { link: HTMLAnchorElement; userId: string; written: string };

/**
 * The words of a block of code (`<pre>`), to be copied: as its writer wrote them, without
 * the line breaks before and after them (markdown ends every block of code in one). The
 * button that copies it (`CopyCode`) has no words of its own. As on Android (Formatted.kt,
 * `codeOf`) and iOS (Formatted.swift, `codeBlocks`).
 */
export function codeOf(pre: Element): string {
  return (pre.textContent ?? "").replace(/^\n+|\n+$/g, "");
}

/** The blocks of code in a message's formatting, each as `codeOf` has it; none without formatting. */
export function codeBlocksIn(html: string | null | undefined): string[] {
  if (!html?.includes("<pre")) return [];
  // (A document that is only read: nothing in it is loaded or run.)
  return [...new DOMParser().parseFromString(html, "text/html").querySelectorAll("pre")].map(codeOf);
}

/**
 * The button in a block of code's top right corner that copies the block, and nothing
 * else of the message: said with a toast. It stands in room kept for it beside the
 * block's lines (styles.css, `.formatted pre`), so that it covers none of them; a right
 * click or a long press on it is the message's, as anywhere on it.
 */
function CopyCode({ pre }: { pre: Element }) {
  const say = useContext(Toasts);
  return (
    <IconButton
      icon="copy"
      label={t("Copy code")}
      onClick={() =>
        void navigator.clipboard.writeText(codeOf(pre)).then(
          () => say(t("Code copied.")),
          () => say(t("The text could not be copied.")),
        )
      }
    />
  );
}

/**
 * Code among words (`<code>` outside a block of code, and not in a link: that stays a link),
 * marked by `markInlineCode` as something that copies itself. A button beside each piece
 * would not fit in a sentence: the piece itself copies its words, with a click that selects
 * nothing (a drag over it still selects, a double click still picks a word), or Enter or
 * the space bar where it has the keyboard's focus. It is a button by its own words, and
 * says what it does as its description ("Copy code"), which the pointer also shows while
 * it rests on it; each piece is a stop of the Tab key, as a link in the words is. As on
 * Android (Formatted.kt, `INLINE`) and iOS (Formatted.swift, `codeScheme`): a touch copies.
 */
const INLINE_CODE = "code[data-copies]";

/** Marks each piece of code among the words under `root` (see `INLINE_CODE`). */
function markInlineCode(root: HTMLElement) {
  for (const code of root.querySelectorAll<HTMLElement>("code")) {
    // (Whatever the formatting itself said.)
    if (code.closest("pre, a")) {
      delete code.dataset.copies;
      continue;
    }
    code.dataset.copies = "";
    code.tabIndex = 0;
    code.setAttribute("role", "button");
    code.title = t("Copy code");
  }
}

/** Copies a piece of code among words as it was written, and says so with a toast, as `CopyCode` does. */
function copyInlineCode(code: Element, say: (text: string) => void) {
  void navigator.clipboard.writeText(code.textContent ?? "").then(
    () => say(t("Code copied.")),
    () => say(t("The text could not be copied.")),
  );
}

/**
 * What the writer hid (a spoiler) and the reader has not opened yet. It is a button in the
 * words, which a click opens, or Enter or the space bar where it has the keyboard's focus.
 * Its words take the room they need, under a cover as long as they are, and are not there
 * for anything else (styles.css: `visibility: hidden`): not for a screen reader, which hears
 * the button's name in their place, nor for the Tab key, a search in the page or a selection
 * over them. As on Android (Formatted.kt, `COVERED`) and iOS (Formatted.swift, `CoveredKey`).
 */
const COVERED = "[data-mx-spoiler]:not(.shown)";

/** Covers what the writer hid under `root` (see `COVERED`); what was opened stays open. */
function coverHidden(root: HTMLElement) {
  for (const hidden of root.querySelectorAll<HTMLElement>("[data-mx-spoiler]")) {
    // (Something hidden in something hidden is one with it, as on Android and iOS.)
    if (hidden.parentElement?.closest("[data-mx-spoiler]")) {
      hidden.removeAttribute("data-mx-spoiler");
      continue;
    }
    // (The effect may run twice on one page.)
    if (hidden.querySelector(":scope > .hidden-words")) continue;
    const words = document.createElement("span");
    words.className = "hidden-words";
    words.append(...hidden.childNodes);
    hidden.append(words);
    hidden.tabIndex = 0;
    hidden.setAttribute("role", "button");
    hidden.setAttribute("aria-label", t("Show hidden text"));
  }
}

/**
 * Shows what the writer hid: words as any other from now on. Opened by a key or a screen
 * reader (`keys`), it keeps the focus until that moves on, so that reading goes on there.
 */
function openHidden(hidden: HTMLElement, keys: boolean) {
  hidden.classList.add("shown");
  hidden.removeAttribute("role");
  hidden.removeAttribute("aria-label");
  if (!keys) return hidden.removeAttribute("tabindex");
  hidden.tabIndex = -1;
  hidden.addEventListener("blur", () => hidden.removeAttribute("tabindex"), { once: true });
}

/** The parts of a message its writer hid that its reader opened, by their numbers in it (`MessageLink.hidden`), and the formatting (`of`) they are parts of. */
export type Opened = { of: string | null; parts: number[] };

/** Which of the parts hidden under `root` are open. */
function openedIn(root: HTMLElement, html: string | null): Opened {
  const parts = [...root.querySelectorAll("[data-mx-spoiler]")];
  return { of: html, parts: parts.flatMap((hidden, number) => (hidden.classList.contains("shown") ? [number] : [])) };
}

/**
 * The links of a message that its reader can see, each once: of one that hides a part of
 * itself, not those in a part that is not among `opened` (none of its parts once it was
 * corrected, and has other formatting, `html`). Undefined where it hides nothing (the core then
 * names none, `links`). A link that is not in sight is not named anywhere: not in the message's
 * menu, not by a preview of its page, and nobody is asked for one.
 */
export function linksInSight(links: MessageLink[] | null, opened: Opened, html: string | null): string[] | undefined {
  if (!links) return undefined;
  const parts = opened.of === html ? opened.parts : [];
  return [...new Set(links.flatMap((link) => (link.hidden === null || parts.includes(link.hidden) ? [link.url] : [])))];
}

/** The beginnings of links into Matrix rather than to a page: matrix.to's, the project's own (the same), `matrix:`. */
const INTO_MATRIX = ["https://matrix.to/#/", "https://links.smaltino.org/#/", "https://links.smaltino.org#/", "matrix:"];

/** Whether a link leads into Matrix rather than to a page. */
function intoMatrix(href: string | null | undefined): href is string {
  return Boolean(href) && INTO_MATRIX.some((start) => href!.startsWith(start));
}

/** The person a link names, if it is the kind that stands for someone in a message. */
function named(link: HTMLAnchorElement | null): string | undefined {
  const id = link?.getAttribute("href")?.match(/^https:\/\/matrix\.to\/#\/(@[^/?]+)/)?.[1];
  if (!id) return undefined;
  try {
    return decodeURIComponent(id);
  } catch {
    return undefined;
  }
}

/**
 * The words of a message. `html` is formatting that the core has already made safe to put
 * on the page as it is; without it the text is shown as typed. A click on someone's name
 * is handed to `onPerson` instead of following the link, which leads to another site.
 */
export function MessageText({
  text,
  html,
  lead,
  large,
  namesRoom = false,
  onPerson,
  onOpened,
}: {
  text: string;
  html?: string | null;
  lead?: string;
  /** Nothing but emoji (the core says so, `emoji_only`): shown larger than words are. */
  large?: boolean;
  /** Whether it is for everyone in the room (the core says so, `names_room`): "@room" in it is a mention then. */
  namesRoom?: boolean;
  onPerson?: (userId: string) => void;
  /** Called with the hidden parts that are open, when that changes. */
  onOpened?: (opened: Opened) => void;
}) {
  const follow = useContext(MatrixLinks);
  const say = useContext(Toasts);
  const room = useContext(People);
  const me = room?.me;
  const client = room?.client;
  const formatted = useRef<HTMLSpanElement>(null);
  const [mentions, setMentions] = useState<Mentioned[]>([]);
  // Each block of code, and the place in its corner where the button that copies it goes.
  const [blocks, setBlocks] = useState<{ pre: Element; place: HTMLElement }[]>([]);
  useLayoutEffect(() => {
    const root = formatted.current;
    // (Kept as it was when there was nothing and is nothing: no drawing again for that.)
    if (!root) {
      setBlocks((was) => (was.length ? [] : was));
      return setMentions((was) => (was.length ? [] : was));
    }
    prepareLinks(root);
    if (namesRoom) markRoom(root);
    markInlineCode(root);
    coverHidden(root);
    onOpened?.(openedIn(root, html ?? null));
    // (The place is made once for each block: the effect may run twice on one page.)
    const coded = [...root.querySelectorAll("pre")].map((pre) => {
      let place = pre.querySelector<HTMLElement>(":scope > .code-place");
      if (!place) {
        place = document.createElement("span");
        place.className = "code-place";
        pre.prepend(place);
      }
      return { pre, place };
    });
    setBlocks((was) => (was.length || coded.length ? coded : was));
    // Each mention's words are kept on the link (the effect may run twice on one page),
    // and the link is emptied for the pill drawn into it.
    const found: Mentioned[] = [];
    for (const link of root.querySelectorAll<HTMLAnchorElement>(`a[href^="https://matrix.to/#/@"]:not(.${TYPED})`)) {
      const userId = named(link);
      if (!userId) continue;
      const written = link.dataset.written ?? link.textContent ?? "";
      link.dataset.written = written;
      link.textContent = "";
      link.classList.toggle("me", userId === me);
      found.push({ link, userId, written });
    }
    setMentions((was) => (was.length || found.length ? found : was));
    // An emoji of the sender's own: its picture, fetched as any other, as big as the
    // words; its name where it cannot be had. Held for as long as it is shown here.
    const held: Held[] = [];
    if (client) {
      for (const picture of root.querySelectorAll<HTMLImageElement>("img[data-mxc]")) {
        const url = picture.dataset.mxc;
        if (!url) continue;
        const one = holdPackPicture(client, url);
        held.push(one);
        one.url.then(
          (shown) => {
            if (picture.getAttribute("src") !== shown) picture.src = shown;
          },
          () => picture.replaceWith(document.createTextNode(picture.alt)),
        );
      }
    }
    return () => held.forEach((one) => one.release());
    // (`onOpened` is the message's own for as long as it is there.)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [html, namesRoom, me, client]);
  const open = (hidden: HTMLElement, keys: boolean) => {
    openHidden(hidden, keys);
    if (formatted.current) onOpened?.(openedIn(formatted.current, html ?? null));
  };
  const toPerson = (event: MouseEvent<HTMLElement>) => {
    // What was hidden by its writer is shown by a click on it, and not before.
    const hidden = (event.target as HTMLElement).closest<HTMLElement>(COVERED);
    if (hidden) {
      event.preventDefault();
      // (A click that no pointer made, a screen reader's say, counts none.)
      open(hidden, event.detail === 0);
      return;
    }
    // A click on code among words copies it, unless it ends a selection: a drag over the
    // words, or a double click on a word.
    const code = (event.target as HTMLElement).closest(INLINE_CODE);
    if (code) {
      if (event.detail <= 1 && (getSelection()?.isCollapsed ?? true)) copyInlineCode(code, say);
      return;
    }
    const link = (event.target as HTMLElement).closest("a");
    const userId = named(link);
    if (userId && onPerson) {
      event.preventDefault();
      onPerson(userId);
      return;
    }
    // A link to a room or a message (or to someone, where nothing else shows them) is
    // followed here, not in another tab.
    const href = link?.getAttribute("href");
    if (follow && intoMatrix(href)) {
      event.preventDefault();
      follow(href);
    }
  };
  // A press of the mouse on code among words is one on words: Chromium starts no selection in
  // what the keys can focus, so for as long as the button is held the piece is not one of
  // their stops (and the press does not focus it).
  const pressCode = (event: MouseEvent<HTMLElement>) => {
    const code = (event.target as HTMLElement).closest<HTMLElement>(INLINE_CODE);
    if (!code || event.button !== 0) return;
    code.removeAttribute("tabindex");
    addEventListener("mouseup", () => (code.tabIndex = 0), { once: true, capture: true });
  };
  // Code among words that has the keyboard's focus is copied by Enter or the space bar, and
  // what the writer hid is shown by them, as a button is pressed.
  const pressKey = (event: KeyboardEvent<HTMLElement>) => {
    if (event.key !== "Enter" && event.key !== " ") return;
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    const pressed = event.target as HTMLElement;
    if (pressed.matches(COVERED)) {
      event.preventDefault();
      open(pressed, true);
    } else if (pressed.matches(INLINE_CODE)) {
      event.preventDefault();
      copyInlineCode(pressed, say);
    }
  };

  if (html) {
    return (
      <span
        className={lead ? "text formatted emote" : large ? "text formatted emoji-only" : "text formatted"}
        onClick={toPerson}
        onMouseDown={pressCode}
        onKeyDown={pressKey}
      >
        {lead && <em>{lead} </em>}
        <span ref={formatted} dangerouslySetInnerHTML={{ __html: html }} />
        {mentions.map(({ link, userId, written }, index) =>
          createPortal(<Pill userId={userId} written={written} />, link, String(index)),
        )}
        {blocks.map(({ pre, place }, index) => createPortal(<CopyCode pre={pre} />, place, `code ${index}`))}
      </span>
    );
  }
  return (
    <span className={lead ? "text emote" : large ? "text emoji-only" : "text"} onClick={toPerson}>
      {lead && <em>{lead} </em>}
      <Plain text={text} namesRoom={namesRoom} />
    </span>
  );
}
