import { t } from "./i18n";
import { type ReactNode, useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { Client, EmojiPermissions, EmojiZipPreview, ImagePack, PackImage, PackUse } from "./core";
import type { EmojiGroup } from "./emoji-data";
import { drawnOnly } from "./emojiDrawn";
import { type EmojiWords, emojiWords, folded } from "./emojiNames";
import { Sticker } from "./PackPicture";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { IconButton } from "./Icon";
import { ListRow } from "./ListRow";
import { SectionHeader } from "./SectionHeader";
import { readFile } from "./media";
import { keepOwnList, ownList } from "./emojiKept";
import { ErrorText } from "./ErrorText";
import { EmptyState } from "./EmptyState";
import { LoadingInline } from "./Loading";
import { SearchField, TextInput } from "./TextInput";

/** One emoji standing for each of Unicode's groups, on the row of buttons that lead to them. */
const SIGNS: Record<string, string> = {
  "Smileys & Emotion": "😀",
  "People & Body": "👋",
  "Animals & Nature": "🐻",
  "Food & Drink": "🍔",
  "Travel & Places": "🚗",
  Activities: "⚽",
  Objects: "💡",
  Symbols: "🔣",
  Flags: "🏁",
  "Picked most often": "🕒",
};

/** What each group is called in the user's language. */
const GROUP_NAMES: Record<string, string> = {
  "Smileys & Emotion": t("Smileys & Emotion"),
  "People & Body": t("People & Body"),
  "Animals & Nature": t("Animals & Nature"),
  "Food & Drink": t("Food & Drink"),
  "Travel & Places": t("Travel & Places"),
  Activities: t("Activities"),
  Objects: t("Objects"),
  Symbols: t("Symbols"),
  Flags: t("Flags"),
  "Picked most often": t("Picked most often"),
};

/** The name of the tab with the emoji picked before. */
const MOST_OFTEN = "Picked most often";

/**
 * The emoji on offer, read and looked over once: what this browser cannot draw is left out
 * (emojiDrawn.ts). Each by its name in the app's language, with what a search finds them by
 * (emojiNames.ts).
 */
let offering: Promise<[EmojiGroup[], EmojiWords]> | undefined;
function offered(): Promise<[EmojiGroup[], EmojiWords]> {
  offering ??= Promise.all([
    import("./emoji-data").then((data) => drawnOnly(data.EMOJI, data.SINCE, getComputedStyle(document.body).fontFamily)),
    emojiWords(),
  ]).then(([groups, known]) => [
    groups.map((group) => ({ ...group, emoji: group.emoji.map(([emoji, name]): [string, string] => [emoji, known.name(emoji) ?? name]) })),
    known,
  ]);
  return offering;
}

/**
 * Tells this browser and the account that `emoji` was picked, from the picker or from the
 * reactions one touch away: it counts once more, here (in the own list of the account
 * `userId`, emojiKept.ts) and on every device. Without a `client` to tell, only here.
 */
export function picked(client: Client | undefined, emoji: string, userId = client?.userId) {
  keepOwnList(userId, [emoji, ...ownList(userId).filter((e) => e !== emoji)]);
  if (!client) return;
  // With the account too, for every device; nothing is lost where that fails. Then this
  // browser's own list is the account's again, in its order (the core's: the most often
  // picked first), so that what opens next starts as it will stay; unless the account
  // signed out meanwhile, and its list went with it.
  client
    .emojiPicked(emoji)
    .catch(() => undefined)
    .then(() => client.recentEmoji())
    .then((kept) => {
      if (kept.length > 0 && ownList(userId).length > 0) keepOwnList(userId, kept);
    })
    .catch(() => undefined);
}

/**
 * The emoji picked, the most often picked first (of those picked as often, the latest), as
 * they were when what offers them opened: they do not shift while one picks. The account's,
 * which every device shares (and Element), once they are read; this browser's own for the
 * account `userId` until then, or where the account has none.
 */
export function usePickedMostOften(client: Client | undefined, userId = client?.userId): string[] {
  const [often, setOften] = useState(() => ownList(userId));
  useEffect(() => {
    let current = true;
    client?.recentEmoji().then(
      (kept) => {
        if (kept.length === 0) return;
        keepOwnList(userId, kept);
        if (current) setOften(kept);
      },
      () => undefined,
    );
    return () => {
      current = false;
    };
  }, [client, userId]);
  return often;
}

/** The reactions one touch away before any emoji was picked, in this order. */
export const USUAL_REACTIONS = ["👍", "❤️", "😂", "🎉", "😮", "😢"];

/**
 * The reactions one touch away, from the emoji picked most often (`usePickedMostOften`):
 * those first, in that order, then the usual ones, six in all and each once. With none
 * picked yet, the usual ones. (The same rule on Android and iOS.)
 */
export function quickReactions(often: string[]): string[] {
  return [...new Set([...often, ...USUAL_REACTIONS])].slice(0, USUAL_REACTIONS.length);
}

const WIDTH = 352;
const HEIGHT = 400;
export const EDGE = 8;

/**
 * The emoji of the room's own (custom emoji, from its packs and those the user takes
 * along), where a picker offers them: what is picked of them goes to `onPick`.
 */
export type CustomEmoji = { client: Client; roomId: string; onPick: (image: PackImage) => void };

/** One observer for a picker's whole list. A large pack should not start hundreds of
 * downloads when the picker opens. Fetch the visible rows and a couple on either side. */
function watchEmoji() {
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

function EmojiPicture({ client, image, watch }: { client: Client; image: PackImage; watch: ReturnType<typeof watchEmoji> }) {
  const [shown, setShown] = useState(typeof IntersectionObserver === "undefined");
  const wait = useCallback((node: HTMLSpanElement | null) => {
    if (node) return watch(node, () => setShown(true));
  }, [watch]);
  return shown ? <Sticker client={client} image={image} /> : <span ref={wait} className="sticker-waiting" aria-hidden="true" />;
}

/**
 * Every emoji there is, to pick one from: all of them in one list that scrolls, group after
 * group under its name, those picked most often first, as WhatsApp has them; the row above has a sign for each group, which goes to it and is
 * marked while that group is looked at. A search in their names shows only what it finds.
 * The list itself is fetched when it is first shown. By itself it is no window: it stands in
 * whatever picker shows it. Those picked most often are the account `userId`'s (that of the
 * room's own emoji, unless said otherwise), and what is picked counts for it.
 */
export function EmojiBody({ onPick, custom, userId = custom?.client.userId }: { onPick: (emoji: string) => void; custom?: CustomEmoji; userId?: string }) {
  const [groups, setGroups] = useState<EmojiGroup[]>();
  // What a search finds each by: its name and the words it is known by, in the app's language and in English.
  const [known, setKnown] = useState<EmojiWords>();
  // The room's own emoji, first, pack by pack, where there are any.
  const [packs, setPacks] = useState<ImagePack[]>([]);
  const client = custom?.client;
  const roomId = custom?.roomId;
  // Asked again once one was added.
  const [added, setAdded] = useState(0);
  const [adding, setAdding] = useState(false);
  useEffect(() => {
    setPacks([]);
    if (!client || !roomId) return;
    let current = true;
    client.emoticonPacks(roomId).then(
      (all) => current && setPacks(all.filter((pack) => pack.images.length > 0)),
      () => undefined,
    );
    return () => {
      current = false;
    };
  }, [client, roomId, added]);
  useEffect(() => {
    let current = true;
    void offered().then(([groups, known]) => {
      if (!current) return;
      setGroups(groups);
      setKnown(known);
    });
    return () => {
      current = false;
    };
  }, []);
  const [sought, setSought] = useState("");
  // Those picked before this picker opened.
  const often = usePickedMostOften(client, userId);
  const names = useMemo(() => new Map(groups?.flatMap((g) => g.emoji)), [groups]);
  const words = useMemo(() => folded(sought).split(/\s+/).filter(Boolean), [sought]);
  const found = useMemo(() => {
    if (words.length === 0 || !groups || !known) return undefined;
    return groups.flatMap((g) => g.emoji).filter(([emoji]) => known.found(emoji, words));
  }, [groups, known, words]);
  const foundOwn = useMemo(
    () => (words.length === 0 ? [] : packs.flatMap((pack) => pack.images).filter((image) => words.every((word) => folded(image.name).includes(word)))),
    [packs, words],
  );
  // The groups in the order they are listed.
  const emojiSections = useMemo<EmojiGroup[]>(
    () => [...(often.length > 0 ? [{ name: MOST_OFTEN, emoji: often.map((e): [string, string] => [e, names.get(e) ?? e]) }] : []), ...(groups ?? [])],
    [groups, often, names],
  );
  // The group at the top of what is shown; or the one gone to, where the list cannot go
  // far enough to bring it to the top (the last ones).
  const [looking, setLooking] = useState(0);
  const goneTo = useRef<number>(undefined);

  const list = useRef<HTMLDivElement>(null);
  const pick = (emoji: string) => {
    picked(client, emoji, userId);
    onPick(emoji);
  };
  const grid = (emoji: [string, string][]) => (
    <div className="emoji-grid">
      {emoji.map(([e, name]) => (
        <button key={e} type="button" title={name} aria-label={name} onClick={() => pick(e)}>
          {e}
        </button>
      ))}
    </div>
  );
  // The room's own, by their names as they are written.
  const watch = useMemo(watchEmoji, []);
  const ownGrid = (images: PackImage[]) =>
    client && (
      <div className="emoji-grid">
        {images.map((image) => (
          <button key={`${image.name} ${image.url}`} type="button" className="custom-emoji" title={`:${image.name}:`} aria-label={`:${image.name}:`} onClick={() => custom?.onPick(image)}>
            <EmojiPicture client={client} image={image} watch={watch} />
          </button>
        ))}
      </div>
    );
  // Everything listed, in order: the room's own packs, then the emoji.
  const sections: { key: string; title: string; sign: ReactNode; body: ReactNode }[] = [
    ...packs.map((pack) => ({
      key: `pack ${pack.room_id ?? ""} ${pack.key}`,
      title: pack.name,
      sign: client && pack.images[0] && <Sticker client={client} image={pack.images[0]} />,
      body: ownGrid(pack.images),
    })),
    ...emojiSections.map((group) => ({
      key: group.name,
      title: GROUP_NAMES[group.name] ?? group.name,
      sign: SIGNS[group.name],
      body: grid(group.emoji),
    })),
  ];
  const follow = () => {
    const box = list.current;
    if (!box) return;
    if (goneTo.current !== undefined && box.scrollTop + box.clientHeight >= box.scrollHeight - 1) return;
    goneTo.current = undefined;
    const top = box.scrollTop + 1;
    const heads = [...box.querySelectorAll<HTMLElement>("section")];
    let at = 0;
    heads.forEach((head, index) => {
      if (head.offsetTop - box.offsetTop <= top) at = index;
    });
    setLooking(at);
  };
  return (
    <>
      <div className="emoji-search">
        <SearchField
          compact
          autoFocus
          value={sought}
          onChange={setSought}
          onKeyDown={(e) => {
            // Enter takes the first one found; it does not send the message being written.
            if (e.key !== "Enter") return;
            e.preventDefault();
            if (foundOwn[0]) custom?.onPick(foundOwn[0]);
            else if (found?.[0]) pick(found[0][0]);
          }}
          placeholder={t("Search emoji")}
        />
        {/* A picture made an emoji of one's own, where the room's own are offered: beside
            the search, taking nothing of the list's height. */}
        {client && roomId && <IconButton icon="plus" label={t("Add emoji")} onClick={() => setAdding(true)} />}
      </div>
      {adding && client && roomId && (
        <AddEmoji
          key={`${client.userId} ${roomId}`}
          client={client}
          roomId={roomId}
          onAdded={() => {
            setAdding(false);
            setAdded((n) => n + 1);
          }}
          onClose={() => setAdding(false)}
        />
      )}
      {!found && groups && (
        <div className="emoji-groups" role="tablist" aria-label={t("Groups of emoji")}>
          {sections.map((section, index) => (
            <button
              key={section.key}
              type="button"
              role="tab"
              aria-selected={index === looking}
              title={section.title}
              aria-label={section.title}
              onClick={() => {
                const box = list.current;
                const head = box?.querySelectorAll<HTMLElement>("section")[index];
                goneTo.current = index;
                if (box && head) box.scrollTo({ top: head.offsetTop - box.offsetTop });
                setLooking(index);
              }}
            >
              {section.sign}
            </button>
          ))}
        </div>
      )}
      <div className="emoji-list" ref={list} onScroll={found ? undefined : follow}>
        {!groups ? (
          <LoadingInline words={t("Fetching the emoji…")} />
        ) : found ? (
          found.length + foundOwn.length > 0 ? (
            <>
              {foundOwn.length > 0 && ownGrid(foundOwn)}
              {grid(found)}
            </>
          ) : (
            <EmptyState text={t("No emoji by that name.")} />
          )
        ) : (
          // Each a group under its heading, of the third level: the picker opens under the
          // room's name (h2), or a panel's (h3). A group, not a landmark of the page: a room's
          // sticker pack has the room's name, as the room's own landmark has (axe, screens.spec.ts).
          sections.map((section) => (
            <section key={section.key} role="group" aria-label={section.title}>
              <h3>{section.title}</h3>
              {section.body}
            </section>
          ))
        )}
      </div>
    </>
  );
}

/** A name for an emoji as it is written between colons: letters, digits, `-` and `_`. */
function emojiName(said: string): string {
  return said
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9_-]+/g, "_")
    .replace(/^_+|_+$/g, "")
    .slice(0, 100);
}

type EmojiRoom = { client: Client; roomId: string; onAdded: () => void; onClose: () => void };

/**
 * A picture made an emoji of one's own: the user's own, with them in every room, or the
 * room's, for everyone in it, where they may change the room's pack; an emoji only, or a
 * sticker as well. Its name is what is written between colons.
 */
function AddEmoji({ client, roomId, onAdded, onClose }: EmojiRoom) {
  const [zip, setZip] = useState(false);
  const [picture, setPicture] = useState<{ mime: string; bytes: Uint8Array; width?: number; height?: number }>();
  const [name, setName] = useState("");
  const [forWhom, setForWhom] = useState<"mine" | "room">("mine");
  const [usage, setUsage] = useState<PackUse>("emoji");
  const forWhomHeader = useId();
  const asHeader = useId();
  const pictureNotice = useId();
  // Undefined while checking, null if the check failed. Only a reply can deny access.
  const [permissions, setPermissions] = useState<EmojiPermissions | null>();
  const [attempt, setAttempt] = useState(0);
  const packKey = permissions?.pack_key;
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  useEffect(() => {
    let current = true;
    setPermissions(undefined);
    client.emojiPermissions(roomId).then(
      (allowed) => current && setPermissions(allowed),
      () => current && setPermissions(null),
    );
    return () => {
      current = false;
    };
  }, [client, roomId, attempt]);
  const written = emojiName(name);
  const pick = async (file: File | undefined) => {
    if (!file) return;
    setProblem(undefined);
    const read = await readFile(file);
    if (!read.mime.startsWith("image/")) return setProblem(t("{name} is not a picture.", { name: file.name }));
    setPicture(read);
    if (!name) setName(emojiName(file.name.replace(/\.[^.]*$/, "")));
  };
  const add = async () => {
    if (!picture || !written) return;
    setBusy(true);
    setProblem(undefined);
    try {
      if (forWhom === "room" && packKey != null) {
        await client.addToPack(roomId, packKey, { name: written, ...picture }, usage);
      } else {
        const size = picture.bytes.byteLength;
        const url = await client.uploadForPack(picture.mime, picture.bytes);
        await client.putInOwnPack(
          [{ name: written, url, body: written, mime: picture.mime, width: picture.width ?? null, height: picture.height ?? null, size }],
          undefined,
          usage,
        );
      }
      onAdded();
    } catch (e) {
      setProblem(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  };
  const mayImport = permissions?.may_import;
  if (zip && mayImport) return <ImportEmojiZip client={client} roomId={roomId} onAdded={onAdded} onClose={onClose} />;
  return (
    <Dialog title={t("Add emoji")} onClose={onClose}>
      <form
        className="stack add-emoji-form"
        onSubmit={(e) => {
          e.preventDefault();
          void add();
        }}
      >
        {/* Said before a picture is chosen, and to a screen reader at the button that sends it too. */}
        <div>
          <label>
            {t("Picture")}
            <input type="file" accept="image/*" aria-describedby={pictureNotice} onChange={(e) => void pick(e.target.files?.[0])} />
          </label>
          <p className="muted small pack-notice" id={pictureNotice}>{t("Pack pictures are not encrypted. The server can see them.")}</p>
        </div>
        <TextInput label={t("Name")} value={name} onChange={setName} supporting={written ? t("Written as {name}", { name: `:${written}:` }) : undefined} />
        {/* Each choice a list row in line with the title, under its header, as on Android. */}
        <fieldset className="choices" aria-labelledby={forWhomHeader}>
          <SectionHeader className="outset" id={forWhomHeader} title={t("For whom")} tone="primary" atTop />
          <ListRow
            className="outset"
            density="compact"
            wrap
            leading={{ radio: { name: "for-whom", checked: forWhom === "mine", onChange: () => setForWhom("mine") } }}
            headline={t("Me, in every room")}
          />
          <ListRow
            className="outset"
            density="compact"
            wrap
            leading={{ radio: { name: "for-whom", checked: forWhom === "room", onChange: () => setForWhom("room") } }}
            disabled={packKey == null}
            headline={t("Everyone in this room")}
          />
        </fieldset>
        <fieldset className="choices" aria-labelledby={asHeader}>
          <SectionHeader className="outset" id={asHeader} title={t("As")} tone="primary" atTop />
          <ListRow
            className="outset"
            density="compact"
            wrap
            leading={{ radio: { name: "use", checked: usage === "emoji", onChange: () => setUsage("emoji") } }}
            headline={t("An emoji")}
          />
          <ListRow
            className="outset"
            density="compact"
            wrap
            leading={{ radio: { name: "use", checked: usage === "both", onChange: () => setUsage("both") } }}
            headline={t("An emoji and a sticker")}
          />
        </fieldset>
        {permissions === undefined && <LoadingInline words={t("Checking emoji permissions…")} />}
        {permissions === null && <ErrorText text={t("Could not check emoji permissions in this room.")} onRetry={() => setAttempt((n) => n + 1)} />}
        {mayImport === false && <p role="status">{t("You need permission to manage this room’s emoji packs to import a ZIP.")}</p>}
        {problem && <ErrorText text={problem} assertive />}
        <span className="dialog-actions">
          {mayImport && (
            <Button kind="text" disabled={busy} onClick={() => setZip(true)}>
              {t("Import ZIP")}
            </Button>
          )}
          <Button kind="text" onClick={onClose}>
            {t("Cancel")}
          </Button>
          <Button kind="text" type="submit" aria-describedby={pictureNotice} disabled={!picture || !written || busy}>
            {t("Add")}
          </Button>
        </span>
      </form>
    </Dialog>
  );
}

/** Only the selected ZIP is read locally. Nothing goes to the room until the preview is accepted. */
function ImportEmojiZip({ client, roomId, onAdded, onClose }: EmojiRoom) {
  const [zip, setZip] = useState<{ bytes: Uint8Array; preview: EmojiZipPreview }>();
  const [name, setName] = useState("");
  const [reading, setReading] = useState(false);
  const [sending, setSending] = useState(false);
  const [problem, setProblem] = useState<string>();
  const input = useRef<HTMLInputElement>(null);
  const title = name.trim();
  const tooLong = [...title].length > 80;
  const ready = !!zip?.preview.images.length && !!title && !tooLong && !reading && !sending && !problem;
  // Avoid rebuilding every data URL on each keystroke in the name field.
  const pictures = useMemo(
    () => zip?.preview.images.map((image) => (
      <li key={image.name}>
        <img alt="" loading="lazy" src={`data:${image.mime};base64,${image.base64}`} />
        <bdi>:{image.name}:</bdi>
      </li>
    )),
    [zip],
  );
  const pick = async (file: File | undefined) => {
    setZip(undefined);
    setProblem(undefined);
    if (!file) return;
    const unreadable = t("Could not read the ZIP. Check the format and size (up to 16 MiB).");
    if (file.size > 16 * 1024 * 1024) return setProblem(unreadable);
    setReading(true);
    try {
      const bytes = new Uint8Array(await file.arrayBuffer());
      const preview = await client.previewEmojiZip(roomId, bytes);
      setName(file.name.replace(/\.zip$/i, "").trim() || t("Emoji"));
      setZip({ bytes, preview });
      if (!preview.images.length) setProblem(t("No usable pictures in this ZIP."));
    } catch {
      setProblem(unreadable);
    } finally {
      setReading(false);
    }
  };
  const add = async () => {
    if (!ready || !zip) return;
    setSending(true);
    try {
      await client.importEmojiZip(roomId, title, zip.bytes, zip.preview.images.map((image) => image.name));
      // The room may have changed while importing. Never close another room's dialog.
      if (input.current) onAdded();
    } catch {
      // Some packs may already have reached the room. A retry needs a fresh preview.
      setZip(undefined);
      if (input.current) input.current.value = "";
      setProblem(t("Could not finish importing. Check the room’s emoji before trying again."));
      setSending(false);
    }
  };
  return (
    <Dialog title={t("Import ZIP")} onClose={onClose} busy={sending}>
      <div className="stack add-emoji-form">
        <label>
          {t("ZIP file")}
          <input
            ref={input}
            type="file"
            accept=".zip,application/zip,application/x-zip-compressed"
            disabled={reading || sending}
            onChange={(e) => void pick(e.target.files?.[0])}
          />
        </label>
        <p>{t("PNG, GIF, JPEG or WebP up to 1 MiB each. ZIP up to 16 MiB.")}</p>
        {reading && <LoadingInline words={t("Reading ZIP…")} />}
        {zip && <p role="status">{t("Ready to import {count} emoji. Skipped {skipped}.", { count: zip.preview.images.length, skipped: zip.preview.skipped })}</p>}
        {zip && zip.preview.images.length > 0 && (
          <>
            <ul className="emoji-zip-preview" aria-label={t("Emoji preview")}>
              {pictures}
            </ul>
            <TextInput label={t("Pack name")} value={name} onChange={setName} error={tooLong ? t("Use up to 80 characters.") : undefined} disabled={sending} />
            <p>{t("These emoji are for everyone in this room. The pictures are not encrypted. The server can see them.")}</p>
          </>
        )}
        {sending && <LoadingInline words={t("Importing emoji…")} />}
        {problem && <ErrorText text={problem} assertive />}
        <span className="dialog-actions">
          <Button kind="text" onClick={onClose} disabled={sending}>
            {t("Cancel")}
          </Button>
          <Button kind="text" onClick={() => void add()} disabled={!ready}>
            {t("Import")}
          </Button>
        </span>
      </div>
    </Dialog>
  );
}

/**
 * The emoji in a window of their own, for a reaction: it stands by the button that opened
 * it, above it where there is room, and goes with a click beside it or Escape.
 */
export function EmojiPicker({
  anchor,
  onPick,
  custom,
  userId,
  onClose,
}: {
  /** Where on the screen the button stands that opened the picker. */
  anchor: DOMRect;
  onPick: (emoji: string) => void;
  custom?: CustomEmoji;
  /** The account whose emoji picked most often are offered; without it, that of `custom`. */
  userId?: string;
  onClose: () => void;
}) {
  useEscape(onClose);
  // Drawn at the top of the page, not where it was asked for: it belongs to no message
  // and to no form, and lies over all of them.
  return createPortal(
    <div className="emoji-backdrop" onClick={(e) => e.target === e.currentTarget && onClose()}>
      <div className="emoji-picker" role="dialog" aria-label={t("Emoji")} style={placed(anchor)}>
        <EmojiBody onPick={onPick} custom={custom} userId={userId ?? custom?.client.userId} />
      </div>
    </div>,
    document.body,
  );
}

/** Escape closes a picker wherever the keys go: in a message box, they go to that box. */
export function useEscape(onClose: () => void) {
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // A modal opened by the picker handles Escape itself, including while importing.
      if (e.key !== "Escape" || document.querySelector(".emoji-picker dialog[open]")) return;
      e.stopPropagation();
      close.current();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);
}

/** Where a picker stands: by the button that opened it, above it where there is room, within the window. */
export function placed(anchor: DOMRect): { left: number; top: number; width: number; height: number } {
  const width = Math.min(WIDTH, window.innerWidth - 2 * EDGE);
  const height = Math.min(HEIGHT, window.innerHeight - 2 * EDGE);
  // From the button's left edge rightwards, or, where the window has no room for that,
  // from its right edge leftwards: a button at the right, as the composer's emoji, opens
  // it over the conversation rather than over what lies beside it.
  const fits = anchor.left + width <= window.innerWidth - EDGE;
  const left = Math.max(EDGE, Math.min(fits ? anchor.left : anchor.right - width, window.innerWidth - width - EDGE));
  const above = anchor.top - height - EDGE;
  const top = above >= EDGE ? above : Math.max(EDGE, Math.min(anchor.bottom + EDGE, window.innerHeight - height - EDGE));
  return { left, top, width, height };
}
