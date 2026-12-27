import { type ReactNode, useCallback, useState } from "react";
import { t } from "./i18n";
import type { Client, ImagePack, PackImage } from "./core";
import { type Held, holdMedia, useMediaUrl } from "./media";

/**
 * The URL of a picture of a pack (or of an emoji of someone's own), once it has loaded: the
 * whole picture, not a small square cut from it (a sticker, or an emoji of someone's own, has
 * its own shape).
 */
export function usePackPicture(client: Client, url: string, mime?: string | null): string | undefined {
  const source = JSON.stringify({ url });
  const loaded = useMediaUrl(client, source, () => client.media(source), mime ?? undefined);
  return loaded === "failed" ? undefined : loaded;
}

/** As `usePackPicture`, held until it is let go of (media.ts). */
export function holdPackPicture(client: Client, url: string, mime?: string | null): Held {
  const source = JSON.stringify({ url });
  return holdMedia(client, source, () => client.media(source), mime ?? undefined);
}

/** A picture of a pack, as large as a sticker is drawn in the picker. */
export function Sticker({ client, image }: { client: Client; image: PackImage }) {
  const url = usePackPicture(client, image.url, image.mime);
  return url ? <img src={url} alt="" /> : <span className="sticker-waiting" aria-hidden="true" />;
}

/** One observer for a whole list of pictures. A large pack should not start hundreds of
 * downloads when the list opens. Fetch the visible rows and a couple on either side. */
export function watchPictures() {
  const waiting = new WeakMap<Element, () => void>();
  let observer: IntersectionObserver | undefined;
  return (node: Element, show: () => void) => {
    observer ??= new IntersectionObserver(
      (entries) => {
        for (const entry of entries) if (entry.isIntersecting) waiting.get(entry.target)?.();
      },
      { root: node.closest(".emoji-list"), rootMargin: "80px 0px" },
    );
    waiting.set(node, show);
    observer.observe(node);
    return () => {
      observer?.unobserve(node);
      waiting.delete(node);
    };
  };
}

/** A picture of such a list, once its place is near what is seen of the list. */
export function WhenNear({ watch, children }: { watch: ReturnType<typeof watchPictures>; children: ReactNode }) {
  const [near, setNear] = useState(typeof IntersectionObserver === "undefined");
  const wait = useCallback((node: HTMLSpanElement | null) => {
    if (node) return watch(node, () => setNear(true));
  }, [watch]);
  return near ? children : <span ref={wait} className="sticker-waiting" aria-hidden="true" />;
}

/** Where a pack comes from, in words, where that is a space of the room's and not the room or its reader. */
export function packOrigin(pack: ImagePack): string | undefined {
  return pack.space === null ? undefined : t("From the space {name}", { name: pack.space });
}

/** What a reaction is: an emoji, or the picture of an emoji of someone's own. */
export function ReactionKey({ client, reactionKey }: { client: Client; reactionKey: string }) {
  if (!reactionKey.startsWith("mxc://")) return <>{reactionKey}</>;
  return <CustomReaction client={client} url={reactionKey} />;
}

function CustomReaction({ client, url }: { client: Client; url: string }) {
  const shown = usePackPicture(client, url);
  return shown ? <img className="custom-emoji" src={shown} alt="" /> : <span className="custom-emoji" aria-hidden="true" />;
}

/** What a reaction is called, for what reads it out. */
export function reactionName(key: string): string {
  return key.startsWith("mxc://") ? t("Custom emoji") : key;
}
