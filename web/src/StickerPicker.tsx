import { t } from "./i18n";
import { useCallback, useEffect, useId, useReducer, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { Client, Gif, ImagePack, PackImage } from "./core";
import { EDGE, EmojiBody, placed, useEscape } from "./EmojiPicker";
import {
  keepStop,
  keptKeyboard,
  keptStop,
  pickerStops,
  popoverStops,
  settle,
  STOPS,
  useNarrow,
  useWindowHeight,
  type PickerStop,
  type PickerStops,
  UNDER_WAY_UP,
} from "./pickerSize";
import { SignalStickersDialog } from "./OutsidePacks";
import { packOrigin, Sticker } from "./PackPicture";
import { SavePack } from "./SavePack";
import { Icon, IconButton } from "./Icon";
import { Button } from "./Button";
import { ConfirmDialog } from "./Dialog";
import { readFile, useMediaUrl } from "./media";
import { ErrorText } from "./ErrorText";
import { EmptyState } from "./EmptyState";
import { LoadingInline } from "./Loading";
import { SearchField } from "./TextInput";

/**
 * The key for Giphy that this build was given, if any: without one there is no search for
 * GIFs. A key kept in this browser goes before it, which is how the tests bring their own.
 */
function giphyKey(): string | undefined {
  let own: string | null = null;
  try {
    own = localStorage.getItem("smaltino.giphy-key");
  } catch {
    // Without storage there is only the build's.
  }
  return own || (import.meta.env.VITE_GIPHY_KEY as string | undefined) || undefined;
}

/** The stickers that come with the app, as their list says them. */
interface Bundled {
  attribution: string;
  size: number;
  images: { file: string; name: string; body: string }[];
}

/** How long after the last key a search is sent: not one for every letter. */
const SEARCH_AFTER_MS = 400;

/** It opens at least as tall as it always stood by the button, where there is room for that. */
const PICKER_HEIGHT = 400;

/** A small moving picture from Giphy, to choose by. */
function Preview({ client, gif }: { client: Client; gif: Gif }) {
  const url = useMediaUrl(client, `gif ${gif.preview_url}`, () => client.gifBytes(gif.preview_url), "image/gif");
  return url && url !== "failed" ? <img src={url} alt="" /> : <span className="sticker-waiting" aria-hidden="true" />;
}

/**
 * GIFs from Giphy: those much used right now, or those found for what is typed. A click
 * fetches one and sends it as a picture, so that whoever reads it asks Giphy for nothing.
 */
function Gifs({ client, giphy, onPicked }: { client: Client; giphy: string; onPicked: (gif: File) => void }) {
  const [sought, setSought] = useState("");
  const [found, setFound] = useState<Gif[]>();
  const [problem, setProblem] = useState<string>();
  const [sending, setSending] = useState<string>();
  const fail = (e: unknown) => setProblem(e instanceof Error ? e.message : String(e));
  useEffect(() => {
    let current = true;
    const wait = setTimeout(
      () => {
        client.gifSearch(giphy, sought).then(
          (gifs) => {
            if (!current) return;
            setProblem(undefined);
            setFound(gifs);
          },
          (e) => current && fail(e),
        );
      },
      sought ? SEARCH_AFTER_MS : 0,
    );
    return () => {
      current = false;
      clearTimeout(wait);
    };
  }, [client, giphy, sought]);
  const send = (gif: Gif) => {
    setSending(gif.id);
    setProblem(undefined);
    client
      .gifBytes(gif.url)
      .then((bytes) => {
        // Named after what it shows, as far as that makes a file name.
        const name = `${gif.title.replace(/[^\p{L}\p{N} _-]/gu, "").trim() || "giphy"}.gif`;
        // Handed over as a file, to be sent like one: with words, or taken back.
        onPicked(new File([bytes as BlobPart], name, { type: "image/gif" }));
      })
      .catch(fail)
      .finally(() => setSending(undefined));
  };
  return (
    <>
      <SearchField compact autoFocus value={sought} onChange={setSought} placeholder={t("Search Giphy")} />
      {problem && <ErrorText text={problem} assertive />}
      <div className="emoji-list" role="tabpanel" aria-label={t("GIFs")}>
        {!found ? (
          !problem && <LoadingInline words={t("Asking Giphy…")} />
        ) : found.length === 0 ? (
          <EmptyState text={t("Giphy has nothing by that name.")} />
        ) : (
          <div className="gif-grid">
            {found.map((gif) => (
              <button
                key={gif.id}
                type="button"
                title={gif.title}
                aria-label={t("Send GIF: {title}", { title: gif.title || t("no description") })}
                aria-busy={sending === gif.id}
                disabled={sending !== undefined}
                style={{ aspectRatio: `${gif.preview_width} / ${gif.preview_height}` }}
                onClick={() => send(gif)}
              >
                <Preview client={client} gif={gif} />
              </button>
            ))}
          </div>
        )}
      </div>
      {/* Giphy asks that its name stands wherever its pictures are offered. */}
      <p className="muted small giphy-mark">{t("Powered by GIPHY")}</p>
    </>
  );
}

export { Sticker } from "./PackPicture";

/** The three things the picker holds, in the order of its tabs. */
type Tab = "emoji" | "gifs" | "stickers";

const LAST_TAB_KEY = "smaltino.picker-tab";

/** The tab the picker was last left on, in this browser. */
function lastTab(): Tab {
  try {
    const kept = localStorage.getItem(LAST_TAB_KEY);
    return kept === "gifs" || kept === "stickers" ? kept : "emoji";
  } catch {
    return "emoji";
  }
}

/**
 * The handle on the picker's top edge, Material's for a sheet: a short thick line in a strip
 * across the picker, which a drag up or down makes taller or lower; let go, the picker comes
 * to rest at the nearest of its heights (pickerSize.ts). For the keys it is a splitter, with
 * the picker's height as its value: the arrows up and down to the next height, Home and End
 * to the lowest and the highest.
 */
function PickerHandle({
  stop,
  stops,
  height,
  onDrag,
  onRest,
}: {
  stop: PickerStop;
  stops: PickerStops;
  height: number;
  onDrag: (to: number) => void;
  onRest: (stop: PickerStop) => void;
}) {
  const step = (by: number) => onRest(STOPS[Math.min(Math.max(STOPS.indexOf(stop) + by, 0), STOPS.length - 1)] ?? stop);
  return (
    <div
      className="picker-handle"
      role="separator"
      aria-orientation="horizontal"
      aria-label={t("Resize")}
      title={t("Resize")}
      aria-valuemin={Math.round(stops.low)}
      aria-valuemax={Math.round(stops.high)}
      aria-valuenow={Math.round(height)}
      tabIndex={0}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.preventDefault();
        const handle = e.currentTarget;
        handle.setPointerCapture(e.pointerId);
        const from = { y: e.clientY, height };
        // How fast it went last, in pixels a millisecond: a flick goes on to the next height.
        let last = { y: e.clientY, time: e.timeStamp };
        let speed = 0;
        let now = height;
        const move = (moved: PointerEvent) => {
          now = Math.min(Math.max(from.height + from.y - moved.clientY, Math.min(stops.low, stops.high)), stops.high);
          if (moved.timeStamp > last.time) speed = (last.y - moved.clientY) / (moved.timeStamp - last.time);
          last = { y: moved.clientY, time: moved.timeStamp };
          onDrag(now);
        };
        const done = (up: PointerEvent) => {
          handle.removeEventListener("pointermove", move);
          handle.removeEventListener("pointerup", done);
          handle.removeEventListener("pointercancel", done);
          // (Held still a moment before it was let go: no flick.)
          onRest(settle(stops, now, up.timeStamp - last.time > 100 ? 0 : speed));
        };
        handle.addEventListener("pointermove", move);
        handle.addEventListener("pointerup", done);
        handle.addEventListener("pointercancel", done);
      }}
      onKeyDown={(e) => {
        const to = { ArrowUp: () => step(1), ArrowDown: () => step(-1), Home: () => onRest("low"), End: () => onRest("high") }[e.key];
        if (!to) return;
        e.preventDefault();
        to();
      }}
    />
  );
}

/**
 * What goes into a message besides its words, in one picker with a tab for each: emoji,
 * which go where the caret stands and for which the picker stays; GIFs from Giphy, where
 * this build may ask it; and stickers, from the packs of this room, those of the space it
 * belongs to and those the user has with them everywhere. Who may change the room adds
 * pictures to its pack and takes them out; anyone has a pack of a room with them in every
 * room, or not. It stands by the button that opened it and goes with a click beside it or
 * Escape; on a narrow window it stands under the box instead, in the keyboard's place, as in
 * the apps, and goes with Escape or the button. Its handle makes it taller or lower
 * (pickerSize.ts).
 */
export function Picker({
  client,
  roomId,
  anchor,
  dock,
  onlyEmoji,
  onEmoji,
  onSticker,
  onGif,
  onClose,
}: {
  client: Client;
  roomId: string;
  /** Where words only can go, as in a correction: no GIFs and no stickers. */
  onlyEmoji: boolean;
  onEmoji: (emoji: string) => void;
  /** A sticker or a GIF was chosen: it is the caller's to lay ready and send. */
  onSticker: (image: PackImage) => void;
  onGif: (gif: File) => void;
  /** Where on the screen the button stands that opened the picker. */
  anchor: DOMRect;
  /**
   * Where it stands on a narrow window: a place right under the box (the box before it),
   * at the foot of the conversation, which it is measured against.
   */
  dock?: HTMLElement | null;
  onClose: () => void;
}) {
  const giphy = giphyKey();
  const tabs: [Tab, "react" | "gif" | "sticker", string][] = onlyEmoji
    ? []
    : [["emoji", "react", t("Emoji")], ...(giphy ? ([["gifs", "gif", t("GIFs")]] as [Tab, "gif", string][]) : []), ["stickers", "sticker", t("Stickers")]];
  // It opens on the tab that was used last, if that one is on offer here.
  const [tab, setTabNow] = useState<Tab>(() => {
    const last = lastTab();
    return tabs.some(([which]) => which === last) ? last : "emoji";
  });
  const setTab = (which: Tab) => {
    setTabNow(which);
    try {
      localStorage.setItem(LAST_TAB_KEY, which);
    } catch {
      // Without storage it opens on the emoji, which is all that is lost.
    }
  };
  const [packs, setPacks] = useState<ImagePack[]>();
  const [problem, setProblem] = useState<string>();
  const [busy, setBusy] = useState(false);
  // A sticker to be taken out of its pack, once that is made sure of (as on Android).
  const [removing, setRemoving] = useState<{ pack: ImagePack; image: PackImage }>();
  const [fromSignal, setFromSignal] = useState(false);
  const fail = (e: unknown) => setProblem(e instanceof Error ? e.message : String(e));
  const load = useCallback(() => client.imagePacks(roomId).then(setPacks), [client, roomId]);
  // (Read again with each way back to the stickers: an emoji taken out may have been one too.)
  const atStickers = tab === "stickers";
  useEffect(() => {
    load().catch(fail);
  }, [load, atStickers]);

  useEscape(onClose);

  // How tall it stands: at one of its three heights, which is kept, or where it is being
  // dragged to. Measured against the conversation it stands in, and the window, as they are.
  const narrow = useNarrow();
  const windowHeight = useWindowHeight();
  const docked = narrow && !!dock;
  const [stop, setStop] = useState<PickerStop>(keptStop);
  const [dragged, setDragged] = useState<number>();
  // (The conversation under the room's bar, down to the window's foot, with the box at its foot;
  // under the box, measured from the top of its messages that nothing covers: under the bars
  // over them, and under the way up to what is new, which floats over their top, and the space
  // under that; with the padding they keep under the latest, for who is typing. As iOS's
  // PickerRoom, from under the pin and the way up, and Android's.)
  const frame = dock?.parentElement;
  const conversation = frame?.getBoundingClientRect();
  const box = dock?.previousElementSibling?.getBoundingClientRect();
  const view = frame?.querySelector<HTMLElement>(":scope > .conversation-frame > .messages");
  const wayUp = view?.querySelector(":scope > .jump-unread button")?.getBoundingClientRect();
  const top = Math.max(view?.getBoundingClientRect().top ?? conversation?.top ?? 0, wayUp ? wayUp.bottom + UNDER_WAY_UP : 0);
  const padding = view ? parseFloat(getComputedStyle(view).paddingBottom) || 0 : 0;
  // The way up comes and goes as the messages are read: measured anew as it does.
  const [, remeasure] = useReducer((n: number) => n + 1, 0);
  useEffect(() => {
    const watched = dock?.parentElement?.querySelector(":scope > .conversation-frame > .messages");
    if (!watched) return;
    const watching = new MutationObserver(remeasure);
    watching.observe(watched, { childList: true });
    return () => watching.disconnect();
  }, [dock]);
  const stops = docked
    ? pickerStops(windowHeight, conversation ? Math.max(conversation.bottom - top, 0) : 0, box?.height ?? 0, keptKeyboard(), padding, PICKER_HEIGHT)
    : popoverStops(windowHeight, anchor.top - EDGE - Math.max(conversation?.top ?? 0, 0) - EDGE, PICKER_HEIGHT);
  const height = Math.min(Math.max(dragged ?? stops[stop], 0), stops.high);
  const rest = (at: PickerStop) => {
    setDragged(undefined);
    setStop(at);
    keepStop(at);
  };
  // By the button: above it, from its left edge (or its right, where there is no room).
  const place = placed(anchor);
  const style = docked ? { height } : { left: place.left, width: place.width, top: anchor.top - EDGE - height, height };

  // One thing at a time, and the packs are read again after each change.
  const change = (what: () => Promise<unknown>) => {
    setBusy(true);
    setProblem(undefined);
    what()
      .then(load)
      .catch(fail)
      .finally(() => setBusy(false));
  };
  const adding = useRef<HTMLInputElement>(null);
  const addingTo = useRef<ImagePack | undefined>(undefined);
  const pictureNotice = useId();
  const canEdit = (pack: ImagePack) => pack.may_change && (pack.room_id === roomId || pack.room_id === null);
  const add = (files: File[]) => {
    const pack = addingTo.current;
    if (!pack || files.length === 0) return;
    const into = pack.room_id;
    change(async () => {
      const own: PackImage[] = [];
      for (const file of files) {
        const read = await readFile(file);
        if (!read.mime.startsWith("image/")) throw new Error(t("{name} is not a picture.", { name: file.name }));
        // Named after the file, without what follows its last dot.
        const name = file.name.replace(/\.[^.]*$/, "") || file.name;
        if (into) {
          await client.addToPack(into, pack.key, { name, mime: read.mime, bytes: read.bytes, width: read.width, height: read.height });
        } else {
          // One's own pack is changed as a whole: the pictures first, then all at once.
          const size = read.bytes.byteLength;
          const url = await client.uploadForPack(read.mime, read.bytes);
          own.push({ name, url, body: name, mime: read.mime, width: read.width ?? null, height: read.height ?? null, size });
        }
      }
      if (own.length > 0) await client.putInOwnPack(own);
    });
  };
  // The stickers that come with the app, put into one's own pack: fetched from where
  // the app itself is served, and uploaded once.
  const [bundling, setBundling] = useState<string>();
  const addBundled = () =>
    change(async () => {
      const base = `${import.meta.env.BASE_URL}bundled/stickers/openmoji/`;
      const listed = (await (await fetch(`${base}index.json`)).json()) as Bundled;
      const images: PackImage[] = [];
      try {
        for (const [n, image] of listed.images.entries()) {
          setBundling(`${n + 1} of ${listed.images.length}`);
          const bytes = new Uint8Array(await (await fetch(base + image.file)).arrayBuffer());
          const size = bytes.byteLength;
          const url = await client.uploadForPack("image/png", bytes);
          images.push({ name: image.name, url, body: image.body, mime: "image/png", width: listed.size, height: listed.size, size });
        }
        await client.putInOwnPack(images, listed.attribution);
      } finally {
        setBundling(undefined);
      }
    });

  const asking = removing && (
    <ConfirmDialog
      title={t("Take this sticker out of the pack?")}
      text={t("Where it was sent before, it stays.")}
      action={t("Take out")}
      onConfirm={async () => {
        const { pack, image } = removing;
        await (pack.room_id ? client.removeFromPack(roomId, pack.key, image.name) : client.removeFromOwnPack(image.name));
        await load();
        setRemoving(undefined);
      }}
      onCancel={() => setRemoving(undefined)}
    />
  );
  const picker = (
    <div
      className={["emoji-picker", "sticker-picker", docked && "docked", dragged !== undefined && "dragged"].filter(Boolean).join(" ")}
      role="dialog"
      aria-label={t("Emoji, GIFs and stickers")}
      style={style}
    >
      <PickerHandle stop={stop} stops={stops} height={height} onDrag={setDragged} onRest={rest} />
      {fromSignal && (
        <SignalStickersDialog
          client={client}
          roomId={roomId}
          onAdded={() => {
            setFromSignal(false);
            change(async () => undefined);
          }}
          onClose={() => setFromSignal(false)}
        />
      )}
      {tabs.length > 0 && (
        <div className="picker-tabs" role="tablist" aria-label={t("Emoji, GIFs and stickers")}>
          {tabs.map(([which, icon, name]) => (
            <button key={which} type="button" role="tab" aria-selected={tab === which} aria-label={name} title={name} onClick={() => setTab(which)}>
              <Icon name={icon} />
            </button>
          ))}
        </div>
      )}
      {tab === "emoji" && <EmojiBody onPick={onEmoji} custom={{ client, roomId, onPick: (image) => onEmoji(`:${image.name}:`) }} />}
      {giphy && tab === "gifs" && <Gifs
          client={client}
          giphy={giphy}
          onPicked={(gif) => {
            onGif(gif);
            onClose();
          }}
        />}
      {tab === "stickers" && problem && <ErrorText text={problem} assertive />}
      <div className="emoji-list" hidden={tab !== "stickers"}>
        {/* Once, before the packs that pictures can be added to: what is chosen goes up at once. */}
        {packs?.some(canEdit) && (
          <p className="muted small pack-notice" id={pictureNotice}>{t("Pack pictures are not encrypted. The server can see them.")}</p>
        )}
        {packs && (
          <button type="button" className="link" disabled={busy} onClick={() => setFromSignal(true)}>
            {t("Stickers from Signal")}
          </button>
        )}
        {!packs ? (
          <LoadingInline words={t("Fetching the stickers…")} />
        ) : packs.length === 0 ? (
          <EmptyState
            text={t("There are no stickers here yet, and this room is not yours to add any to. Make a room of your own (the + under the list, then New room): there this button offers “+ Add”, and “Use in every room” takes what you add along to all your rooms.")}
          />
        ) : (
          packs.map((pack) => (
            // (A group under a third-level heading, as the emoji's are, EmojiPicker.tsx: a
            // room's pack has the room's name, which the room's landmark has already.)
            <section key={`${pack.room_id ?? ""} ${pack.key}`} role="group" aria-label={pack.name}>
              <div className="sticker-pack">
                <h3>{pack.name}</h3>
                {tab === "stickers" && pack.room_id === null && pack.images.length > 0 && <SavePack key={roomId} client={client} />}
                {pack.room_id === null && !pack.images.some((i) => i.name.startsWith("openmoji_")) && (
                  <button type="button" className="link" disabled={busy} aria-describedby={pictureNotice} title={t("36 stickers from OpenMoji, put into your own pack.")} onClick={addBundled}>
                    {bundling ? t("Adding {bundling}…", { bundling }) : t("Add the OpenMoji stickers")}
                  </button>
                )}
                {pack.room_id && pack.images.length > 0 && (
                  // (Once it is, a tick drawn before the words.)
                  <Button
                    kind="text"
                    icon={pack.everywhere ? "save" : undefined}
                    aria-pressed={pack.everywhere}
                    disabled={busy}
                    title={pack.everywhere ? t("You have this pack in every room. Click to keep it to its own room.") : t("Have this pack with you in every room.")}
                    onClick={() => change(() => client.setPackEverywhere(pack.room_id!, pack.key, !pack.everywhere))}
                  >
                    {pack.everywhere ? t("In every room") : t("Use in every room")}
                  </Button>
                )}
              </div>
              {packOrigin(pack) && <p className="muted small pack-origin">{packOrigin(pack)}</p>}
              <div className="sticker-grid">
                {pack.images.map((image) => (
                  <span key={image.name} className="sticker-cell">
                    <button
                      type="button"
                      title={image.body}
                      aria-label={t("Send sticker: {name}", { name: image.body })}
                      onClick={() => {
                        onSticker(image);
                        onClose();
                      }}
                    >
                      <Sticker client={client} image={image} />
                    </button>
                    {canEdit(pack) && (
                      <IconButton
                        icon="close"
                        label={t("Take out of the pack: {name}", { name: image.body })}
                        className="sticker-remove"
                        disabled={busy}
                        onClick={() => setRemoving({ pack, image })}
                      />
                    )}
                  </span>
                ))}
                {canEdit(pack) && (
                  <button
                    type="button"
                    className="sticker-add"
                    aria-describedby={pictureNotice}
                    disabled={busy}
                    title={
                      pack.room_id
                        ? t("Add pictures to this room's stickers. They are not encrypted: the server can see them.")
                        : t("Add pictures to your own stickers, which are with you in every room. They are not encrypted: the server can see them.")
                    }
                    onClick={() => {
                      addingTo.current = pack;
                      adding.current?.click();
                    }}
                  >
                    {/* A plus drawn over the word. */}
                    {busy ? (
                      "…"
                    ) : (
                      <>
                        <Icon name="plus" />
                        <span>{t("Add")}</span>
                      </>
                    )}
                  </button>
                )}
              </div>
              {pack.attribution && <p className="muted small sticker-owed">{pack.attribution}</p>}
            </section>
          ))
        )}
      </div>
      <input
        ref={adding}
        type="file"
        accept="image/*"
        multiple
        hidden
        aria-label={t("Pictures to add as stickers")}
        onChange={(e) => {
          add([...(e.target.files ?? [])]);
          e.target.value = "";
        }}
      />
    </div>
  );
  // Under the box, in the flow of the page: the conversation over it is that much lower.
  // By the button, over everything else, where a click beside it closes it.
  if (docked && dock) {
    return createPortal(
      <>
        {asking}
        {picker}
      </>,
      dock,
    );
  }
  return createPortal(
    <div className="emoji-backdrop" onClick={(e) => e.target === e.currentTarget && onClose()}>
      {asking}
      {picker}
    </div>,
    document.body,
  );
}
