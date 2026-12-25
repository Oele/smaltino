import { t } from "./i18n";
import { createContext, useContext, useEffect, useState } from "react";
import type { BundledPreview, Client, LinkPreview, OutgoingPreview } from "./core";
import { Button } from "./Button";
import { Icon, IconButton } from "./Icon";
import { useAvatar } from "./media";
import { hasAddress } from "./MessageText";
import { MediaAskedContext, useMediaHidden } from "./pictures";

// Previews of links: what a page says of itself, under the message that names it.
//
// The homeserver fetches the page, so it learns the link. For a room it can read anyway
// that is nothing new, and such rooms always get previews. For an encrypted room the core
// asks the server only when the user has switched that on, in this browser.
//
// A message can bring its preview along (MSC4095, the core's bundled.rs): its sender's app
// asked its own server once, and no reader's server is asked. As on Android and iOS, the box
// shows the preview that will go with what is written (`OutgoingCard`), which can be taken
// away; in an encrypted room it is offered, and fetched only when asked for.

const KEY = "smaltino.previews-sealed";
const CHANGED = "smaltino-previews-changed";
/** How long the first link in the box stands still before its preview is asked for. */
const SETTLED = 700;

/** Whether links from encrypted rooms may be shown to the homeserver, for their previews. */
export function sealedPreviews(): boolean {
  try {
    return localStorage.getItem(KEY) === "on";
  } catch {
    return false;
  }
}

export function setSealedPreviews(on: boolean) {
  if (on) localStorage.setItem(KEY, "on");
  else localStorage.removeItem(KEY);
  window.dispatchEvent(new Event(CHANGED));
}

/** Whether links from encrypted rooms may be shown to the homeserver, kept up to date. */
function useSealedPreviews(): boolean {
  const [sealedToo, setSealedToo] = useState(sealedPreviews);
  useEffect(() => {
    const changed = () => setSealedToo(sealedPreviews());
    window.addEventListener(CHANGED, changed);
    return () => window.removeEventListener(CHANGED, changed);
  }, []);
  return sealedToo;
}

/**
 * Whether the account's homeserver makes previews of links, as it says (`m.preview_url`,
 * Matrix 1.20; the core reads it once): undefined until known. Where it makes none, the box
 * neither fetches one nor offers to; a preview that came along with a message still shows.
 */
function usePreviewsAvailable(client: Client): boolean | undefined {
  const [available, setAvailable] = useState<boolean>();
  useEffect(() => {
    let current = true;
    setAvailable(undefined);
    client.previewsAvailable().then(
      (known) => current && setAvailable(known),
      () => current && setAvailable(true),
    );
    return () => {
      current = false;
    };
  }, [client]);
  return available;
}

/** The room whose messages are being shown, for what is drawn deep inside one. */
export const RoomContext = createContext("");

/**
 * The preview of the first link in a message: the one its sender sent along (`bundled`), or
 * else, once the homeserver has given one, of the first link its formatting (`html`) shows,
 * where it has formatting. None where the sender wanted none. `own` is whether the message is
 * the user's: a picture sent along by someone else waits where the account hides pictures,
 * until it is asked for.
 */
export function LinkCard({
  client,
  text,
  html,
  inSight,
  bundled,
  own,
}: {
  client: Client;
  text: string;
  html: string | null;
  /** Of a message that hides a part of itself, the links its reader can see (`linksInSight`): a card is of one of those. */
  inSight?: string[];
  bundled?: BundledPreview;
  own: boolean;
}) {
  const roomId = useContext(RoomContext);
  const sealedToo = useSealedPreviews();
  const [asked, setAsked] = useState<LinkPreview>();
  const seen = (url: string) => !inSight || inSight.includes(url);
  // A link asked about by itself: one the sender pointed at, without a preview; or the first
  // that is in sight.
  const link = bundled?.type === "ask_for" ? (seen(bundled.url) ? bundled.url : undefined) : inSight?.[0];
  const about = link ?? text;
  const formatting = link === undefined ? html : null;
  const linked =
    roomId !== "" &&
    (bundled === undefined || bundled.type === "absent" || bundled.type === "ask_for") &&
    (link !== undefined ||
      (inSight === undefined && bundled?.type !== "ask_for" && (hasAddress(text) || (html !== null && /\bhref=/i.test(html)))));
  useEffect(() => {
    setAsked(undefined);
    if (!linked) return;
    let current = true;
    client.linkPreview(roomId, about, formatting, sealedToo).then(
      (found) => current && setAsked(found),
      () => {},
    );
    return () => {
      current = false;
    };
  }, [client, roomId, about, formatting, sealedToo, linked]);
  const given = bundled?.type === "given" && seen(bundled.preview.url) ? bundled.preview : undefined;
  const hidden = useMediaHidden(roomId, own) && given !== undefined;
  const preview = given ?? (linked ? asked : undefined);
  if (!preview) return null;
  return <PreviewCard client={client} preview={preview} pictureHidden={hidden} />;
}

/**
 * What a page says of itself, as a card: what it calls itself beside where the link really
 * leads (a page can call itself anything, and a preview sent along can say anything), its
 * title and what it says of itself, and its picture. A link to the page, in a message; in the
 * box (`onRemove`), with the way to take it away. A picture that waits (`pictureHidden`) shows
 * when asked for, as others do: it is one of the account's list of pictures asked for, by where
 * it is kept (pictures.ts), so the same picture shows on every card that has it (the same link
 * sent again) and in a message, for as long as the page is open, as on Android and iOS.
 */
function PreviewCard({
  client,
  preview,
  pictureHidden = false,
  onRemove,
}: {
  client: Client;
  preview: LinkPreview;
  pictureHidden?: boolean;
  onRemove?: () => void;
}) {
  const image = preview.image;
  const mediaAsked = useContext(MediaAskedContext);
  const waits = pictureHidden && !!image && !mediaAsked.asked.has(image);
  const picture = useAvatar(client, waits ? undefined : preview.image, 192);
  const site = preview.site && preview.site.toLowerCase() !== preview.host ? `${preview.site} · ${preview.host}` : preview.host;
  const label = t("Preview: {title}", { title: preview.title ?? site });
  const words = (
    <span className="link-card-words">
      <span className="muted">{site}</span>
      {preview.title && <strong>{preview.title}</strong>}
      {preview.description && <span className="link-card-about">{preview.description}</span>}
    </span>
  );
  // The picture's place is there from the start, and the picture comes into it: the words
  // beside it do not move when it does.
  const place = preview.image && picture !== "failed" && <span className="link-card-picture">{picture && <img src={picture} alt="" />}</span>;
  if (onRemove) {
    return (
      <div className="link-card outgoing" role="group" aria-label={label} data-testid="outgoing-preview">
        {place}
        {words}
        <IconButton icon="close" label={t("Remove the preview")} onClick={onRemove} />
      </div>
    );
  }
  if (waits && image) {
    // A link cannot hold a button: the card holds both side by side.
    return (
      <div className="link-card">
        <button type="button" className="link-card-picture link-card-waiting" aria-label={t("Show the picture")} onClick={() => mediaAsked.ask(image)}>
          <Icon name="photo" />
        </button>
        <a className="link-card-link" href={preview.url} target="_blank" rel="noreferrer noopener" aria-label={label}>
          {words}
        </a>
      </div>
    );
  }
  return (
    <a className="link-card" href={preview.url} target="_blank" rel="noreferrer noopener" aria-label={label}>
      {place}
      {words}
    </a>
  );
}

/**
 * The preview that goes with what is written in the box, kept by the first link in it (as
 * the core finds it): what the box shows of it, and what is sent with the message.
 */
export type Outgoing = {
  /** The first link in what is written, once known. */
  link?: string;
  /** Its preview, once fetched. */
  preview?: { link: string; preview: LinkPreview };
  /** The link whose card was taken away: none goes with it. */
  removed?: string;
  /** The link whose preview was asked for, in an encrypted room, or asked for again. */
  asked?: string;
  /** The link whose preview could not be had: not asked for again by itself. */
  failed?: string;
  /** The link whose preview the user asked for again: the homeserver is asked anew. */
  again?: string;
  /** The link a message being changed had: it is not fetched or offered by itself (MSC4095 on edits). */
  original?: string;
};

/** What the box starts with for a message being changed, as that message brought it; nothing for a new one. */
export function outgoingFrom(bundled: BundledPreview | undefined, link: string | undefined): Outgoing {
  if (bundled?.type === "given") return { preview: { link: bundled.preview.url, preview: bundled.preview }, original: link };
  if (bundled?.type === "refused") return { removed: link, original: link };
  return { original: link };
}

/** What is sent with the message for what the box shows: the card, none wanted, or nothing said. */
export function outgoingChoice(outgoing: Outgoing): OutgoingPreview | undefined {
  const { link, preview, removed } = outgoing;
  if (!link) return undefined;
  if (removed === link) return { type: "removed", url: link };
  if (preview?.link === link) return { type: "bundle", preview: preview.preview };
  return undefined;
}

/**
 * Keeps `outgoing` up to date with what is written (`text`): the first link in it, and its
 * preview, fetched from the homeserver once the link has stood still for a moment, by itself
 * where the server may learn it (a room it can read, or the user's word for encrypted ones),
 * else once asked for. Not for a link a message being changed had already, nor where the
 * server makes no previews.
 */
export function useOutgoing(
  client: Client,
  roomId: string,
  text: string,
  encrypted: boolean,
  outgoing: Outgoing,
  setOutgoing: (change: (was: Outgoing) => Outgoing) => void,
) {
  const sealedToo = useSealedPreviews();
  const available = usePreviewsAvailable(client);
  const { link, preview, removed, asked, original, failed, again } = outgoing;
  // Found anew also when the box was emptied of it while the words stayed the same (after an
  // edit is sent, what was written before it is back, and may be the very same words).
  const unknown = link === undefined;
  useEffect(() => {
    const settle = (found: string | undefined) => setOutgoing((was) => (was.link === found ? was : { ...was, link: found }));
    if (!hasAddress(text)) {
      settle(undefined);
      return;
    }
    let current = true;
    const wait = window.setTimeout(() => {
      void client.firstLink(text).then((found) => current && settle(found));
    }, SETTLED);
    return () => {
      current = false;
      window.clearTimeout(wait);
    };
  }, [client, text, unknown, setOutgoing]);
  const wanted =
    available === true &&
    link !== undefined &&
    removed !== link &&
    failed !== link &&
    preview?.link !== link &&
    (asked === link || (link !== original && (!encrypted || sealedToo)));
  useEffect(() => {
    if (!wanted || !link) return;
    let current = true;
    // None to be had is said as a failure is: the user may try again.
    const fail = () => current && setOutgoing((was) => (was.link === link ? { ...was, failed: link } : was));
    const ask = again === link ? client.linkPreviewAgain.bind(client) : client.linkPreview.bind(client);
    ask(roomId, link, null, asked === link || sealedToo).then(
      (found) => (found ? current && setOutgoing((was) => (was.link === link ? { ...was, preview: { link, preview: found } } : was)) : fail()),
      fail,
    );
    return () => {
      current = false;
    };
  }, [client, roomId, link, wanted, asked, again, sealedToo, setOutgoing]);
}

/**
 * Above the box: the preview that goes with what is written, or in an encrypted room the
 * offer of one; where none could be had, that, with the way to try again. Where the server
 * makes no previews, only the one a message being changed came with.
 */
export function OutgoingCard({
  client,
  encrypted,
  outgoing,
  setOutgoing,
}: {
  client: Client;
  encrypted: boolean;
  outgoing: Outgoing;
  setOutgoing: (change: (was: Outgoing) => Outgoing) => void;
}) {
  const sealedToo = useSealedPreviews();
  const available = usePreviewsAvailable(client);
  const { link, preview, removed, asked, original, failed } = outgoing;
  if (!link || removed === link) return null;
  if (preview?.link === link) {
    return <PreviewCard client={client} preview={preview.preview} onRemove={() => setOutgoing((was) => ({ ...was, removed: link }))} />;
  }
  if (available !== true) return null;
  if (failed === link) {
    return (
      <div className="preview-offer" data-testid="preview-failed">
        <span className="muted">{t("Could not get a preview.")}</span>
        <Button kind="text" onClick={() => setOutgoing((was) => ({ ...was, failed: undefined, asked: link, again: link }))}>
          {t("Try again")}
        </Button>
      </div>
    );
  }
  if (!encrypted || sealedToo || asked === link || link === original) return null;
  return (
    <div className="preview-offer">
      <Button kind="text" icon="link" data-testid="add-preview" onClick={() => setOutgoing((was) => ({ ...was, asked: link }))}>
        {t("Add a preview")}
      </Button>
      <span className="muted">{t("Your homeserver fetches it, and so learns this link.")}</span>
    </div>
  );
}
