import { t } from "./i18n";
import { createContext, useContext, useEffect, useState } from "react";
import type { Client, LinkPreview } from "./core";
import { useAvatar } from "./media";
import { hasAddress } from "./MessageText";

// Previews of links: what a page says of itself, under the message that names it.
//
// The homeserver fetches the page, so it learns the link. For a room it can read anyway
// that is nothing new, and such rooms always get previews. For an encrypted room the core
// asks the server only when the user has switched that on, in this browser.

const KEY = "smaltino.previews-sealed";
const CHANGED = "smaltino-previews-changed";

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

/** The room whose messages are being shown, for what is drawn deep inside one. */
export const RoomContext = createContext("");

/**
 * The preview of the first link in a message, once the homeserver has given one: of the
 * first link its formatting (`html`) shows, where it has formatting.
 */
export function LinkCard({ client, text, html }: { client: Client; text: string; html: string | null }) {
  const roomId = useContext(RoomContext);
  const [sealedToo, setSealedToo] = useState(sealedPreviews);
  useEffect(() => {
    const changed = () => setSealedToo(sealedPreviews());
    window.addEventListener(CHANGED, changed);
    return () => window.removeEventListener(CHANGED, changed);
  }, []);
  const [preview, setPreview] = useState<LinkPreview>();
  const linked = roomId !== "" && (hasAddress(text) || (html !== null && /\bhref=/i.test(html)));
  useEffect(() => {
    setPreview(undefined);
    if (!linked) return;
    let current = true;
    client.linkPreview(roomId, text, html, sealedToo).then(
      (found) => current && setPreview(found),
      () => {},
    );
    return () => {
      current = false;
    };
  }, [client, roomId, text, html, sealedToo, linked]);
  const picture = useAvatar(client, preview?.image, 192);
  if (!preview) return null;
  // What the page calls itself, beside where the link really leads: a page can call
  // itself anything.
  const site = preview.site && preview.site.toLowerCase() !== preview.host ? `${preview.site} · ${preview.host}` : preview.host;
  return (
    <a className="link-card" href={preview.url} target="_blank" rel="noreferrer noopener" aria-label={t("Preview: {title}", { title: preview.title ?? site })}>
      {/* The picture's place is there from the start, and the picture comes into it: the
          words beside it do not move when it does. */}
      {preview.image && picture !== "failed" && <span className="link-card-picture">{picture && <img src={picture} alt="" />}</span>}
      <span className="link-card-words">
        <span className="muted">{site}</span>
        {preview.title && <strong>{preview.title}</strong>}
        {preview.description && <span className="link-card-about">{preview.description}</span>}
      </span>
    </a>
  );
}
