import { t } from "./i18n";
import { type ClipboardEvent, type ReactNode, useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { Client, EmojiFile, EmojiPermissions, EmojiZipPreview, ImagePack, PackImage, PackUse } from "./core";
import type { EmojiGroup } from "./emoji-data";
import { drawnOnly } from "./emojiDrawn";
import { type EmojiWords, emojiWords, folded } from "./emojiNames";
import { packOrigin, Sticker, watchPictures, WhenNear } from "./PackPicture";
import { SavePack } from "./SavePack";
import { Button } from "./Button";
import { ConfirmDialog, Dialog } from "./Dialog";
import { IconButton } from "./Icon";
import { ListRow } from "./ListRow";
import { AddLinkedPacks } from "./LinkedPacks";
import { ServerEmojiDialog } from "./OutsidePacks";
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
      if (kept !== null && ownList(userId).length > 0) keepOwnList(userId, kept);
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
        // An explicit clear on another device also clears this browser's list.
        if (!current || kept === null) return;
        keepOwnList(userId, kept);
        setOften(kept);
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
 * The emoji of the room's own (custom emoji, from its packs, its space's and those the user
 * takes along), where a picker offers them: what is picked of them goes to `onPick`.
 */
export type CustomEmoji = { client: Client; roomId: string; onPick: (image: PackImage) => void };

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
  // One asked about, to take it out of its pack.
  const [leaving, setLeaving] = useState<{ pack: ImagePack; image: PackImage }>();
  const opener = useRef<HTMLButtonElement | null>(null);
  useEffect(() => {
    // The import dialog replaces the one opened by this button.
    if (!adding) opener.current?.focus();
  }, [adding]);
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
    () => {
      if (words.length === 0) return [];
      const all = packs.flatMap((pack) => pack.images).filter((image) => words.every((word) => folded(image.name).includes(word)));
      // (Each once: a space's pack can hold the picture that the room's holds.)
      return [...new Map(all.map((image) => [`${image.name} ${image.url}`, image])).values()];
    },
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
  const watch = useMemo(watchPictures, []);
  // (Of a pack that the user may change here: taken out of it by a long press, a right click or Delete.)
  const ownGrid = (images: PackImage[], pack?: ImagePack) =>
    client && (
      <div className="emoji-grid">
        {images.map((image) => (
          <button
            key={`${image.name} ${image.url}`}
            type="button"
            className="custom-emoji"
            title={`:${image.name}:`}
            aria-label={`:${image.name}:`}
            aria-keyshortcuts={pack && "Delete"}
            onClick={() => custom?.onPick(image)}
            onContextMenu={
              pack &&
              ((event) => {
                event.preventDefault();
                setLeaving({ pack, image });
              })
            }
            onKeyDown={pack && ((event) => event.key === "Delete" && setLeaving({ pack, image }))}
          >
            <WhenNear watch={watch}>
              <Sticker client={client} image={image} />
            </WhenNear>
          </button>
        ))}
      </div>
    );
  // Everything listed, in order: the room's own packs, then the emoji.
  const sections: { key: string; title: string; sign: ReactNode; action?: ReactNode; from?: string; body: ReactNode }[] = [
    ...packs.map((pack) => ({
      key: `pack ${pack.room_id ?? ""} ${pack.key}`,
      title: pack.name,
      sign: client && pack.images[0] && <Sticker client={client} image={pack.images[0]} />,
      action: client && pack.room_id === null && <SavePack key={roomId} client={client} />,
      from: packOrigin(pack),
      body: ownGrid(pack.images, pack.may_change && (pack.room_id === roomId || pack.room_id === null) ? pack : undefined),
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
        {client && roomId && (
          <IconButton
            icon="plus"
            label={t("Add emoji")}
            onClick={(event) => {
              opener.current = event.currentTarget;
              setAdding(true);
            }}
          />
        )}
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
      {leaving && client && roomId && (
        <ConfirmDialog
          title={t("Take this emoji out of the pack?")}
          text={t("If the pack has it as a sticker too, that goes with it. Where it was sent before, it stays.")}
          action={t("Take out")}
          onConfirm={async () => {
            const { pack, image } = leaving;
            await (pack.room_id ? client.removeFromPack(pack.room_id, pack.key, image.name) : client.removeFromOwnPack(image.name));
            setLeaving(undefined);
            setAdded((n) => n + 1);
          }}
          onCancel={() => setLeaving(undefined)}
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
              {section.action ? (
                <div className="sticker-pack"><h3>{section.title}</h3>{section.action}</div>
              ) : <h3>{section.title}</h3>}
              {section.from && <p className="muted small pack-origin">{section.from}</p>}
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
type ImportSource = "zip" | "pictures" | "folder";

/** A directory input gives only files. Check the whole selection before opening even the
 * first picture. Never use a basename as a fallback for a missing relative path. */
function folderPictures(files: FileList) {
  const encoder = new TextEncoder();
  const pictures: { file: File; name: string; order: Uint8Array }[] = [];
  let root: string | undefined;
  const seen = new Set<string>();
  for (const file of files) {
    const path = file.webkitRelativePath;
    const slash = path.indexOf("/");
    if (slash < 1 || !file.name || path.slice(path.lastIndexOf("/") + 1) !== file.name) throw new Error("Missing file path");
    const folder = path.slice(0, slash);
    if (root !== undefined && root !== folder) throw new Error("Mixed folders");
    root = folder;
    if (/[\\:\0\ud800-\udfff]/u.test(path)) continue;
    if (path.split("/").some((part) => !part || part.startsWith(".") || part === "__MACOSX")) continue;
    if ("isSymbolicLink" in file && file.isSymbolicLink) continue;
    if (!/\.(?:png|jpe?g|gif|webp)$/i.test(file.name)) continue;
    const name = path.slice(slash + 1);
    const order = encoder.encode(name);
    if (order.length > 1024) continue;
    if (seen.has(name)) throw new Error("Duplicate file path");
    seen.add(name);
    pictures.push({ file, name, order });
  }
  // The same names get the same suffixes on every device, independently of locale.
  return pictures.sort(({ order: a }, { order: b }) => {
    for (let i = 0; i < Math.min(a.length, b.length); i++) {
      if (a[i] !== b[i]) return a[i]! - b[i]!;
    }
    return a.length - b.length;
  });
}

/**
 * A picture made an emoji of one's own: the user's own, with them in every room, or the
 * room's, for everyone in it, where they may change the room's pack; an emoji only, or a
 * sticker as well. Its name is what is written between colons.
 */
function AddEmoji({ client, roomId, onAdded, onClose }: EmojiRoom) {
  const [source, setSource] = useState<ImportSource>();
  const [elsewhere, setElsewhere] = useState<"link" | "server">();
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
  if (elsewhere === "link") return <AddLinkedPacks client={client} onAdded={onAdded} onClose={onClose} />;
  if (elsewhere === "server") return <ServerEmojiDialog client={client} roomId={roomId} onAdded={onAdded} onClose={onClose} />;
  if (source && mayImport) return <ImportEmoji source={source} client={client} roomId={roomId} onAdded={onAdded} onClose={onClose} />;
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
        {mayImport === false && <p role="status">{t("You need permission to manage this room’s emoji packs to import pictures or a ZIP.")}</p>}
        {problem && <ErrorText text={problem} assertive />}
        <span className="dialog-actions">
          {mayImport && (
            <>
              <Button kind="text" disabled={busy} onClick={() => setSource("zip")}>
                {t("Import ZIP")}
              </Button>
              <Button kind="text" disabled={busy} onClick={() => setSource("pictures")}>
                {t("Import pictures")}
              </Button>
              {"webkitdirectory" in HTMLInputElement.prototype && typeof File !== "undefined" && "webkitRelativePath" in File.prototype && (
                <Button kind="text" disabled={busy} onClick={() => setSource("folder")}>
                  {t("Import folder")}
                </Button>
              )}
            </>
          )}
          {/* Whole packs of another room, for oneself: whoever may not add any here has this too. */}
          <Button kind="text" disabled={busy} onClick={() => setElsewhere("link")}>
            {t("Packs from a link")}
          </Button>
          <Button kind="text" disabled={busy} onClick={() => setElsewhere("server")}>
            {t("From a Mastodon server")}
          </Button>
        </span>
        <span className="dialog-actions">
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

const pictureTypes = new Map([
  ["image/png", "png"], ["image/gif", "gif"], ["image/jpeg", "jpg"], ["image/webp", "webp"],
]);

/** Only files offered by a paste event, or one picture representation per clipboard item
 * after pressing the button. Never request text, HTML or a URL. */
async function clipboardPictures(paste: "event" | "read", files: FileList | null, current: () => boolean) {
  const pictures: { name: string; file: Blob }[] = [];
  let remaining = 16 * 1024 * 1024;
  const include = (file: Blob, type: string) => {
    remaining -= file.size;
    if (remaining < 0 || file.type !== type) throw new Error("Invalid clipboard picture");
    const name = file instanceof File ? file.name : "";
    // The core takes up to 100 characters from the stem and needs a usable shortcode.
    const safe = name.length <= 255 && !/^\.|[\\/:\x00-\x1f\x7f\ud800-\udfff]/u.test(name)
      && name !== "__MACOSX" && /[a-zA-Z0-9-]/.test(name.replace(/\.[^.]*$/, "").trim().slice(0, 100));
    pictures.push({ file, name: safe ? name : `emoji.${pictureTypes.get(type)}` });
  };
  if (paste === "event") {
    if (!files) return [];
    // A paste event's FileList is only available during the event itself.
    if (files.length > 2048) throw new Error("Too many clipboard files");
    for (const file of files) {
      if (pictureTypes.has(file.type)) include(file, file.type);
    }
  } else {
    const items = await navigator.clipboard.read();
    if (items.length > 2048) throw new Error("Too many clipboard items");
    for (const item of items) {
      if (!current()) return [];
      // A clipboard item may offer a still PNG of the same animated GIF.
      const type = item.types.includes("image/gif") ? "image/gif" : item.types.find((type) => pictureTypes.has(type));
      if (type) include(await item.getType(type), type);
    }
  }
  return pictures;
}

/** Preview locally. Keep the bytes and order the user approved until the import finishes. */
function ImportEmoji({ source, client, roomId, onAdded, onClose }: EmojiRoom & { source: ImportSource }) {
  const zip = source === "zip";
  const folder = source === "folder";
  const [manualPaste, setManualPaste] = useState<number>();
  const [selection, setSelection] = useState<{ data: Uint8Array | EmojiFile[]; preview: EmojiZipPreview }>();
  const preview = selection?.preview;
  const [name, setName] = useState("");
  const [reading, setReading] = useState(false);
  const [sending, setSending] = useState(false);
  const confirming = useRef(false);
  const [problem, setProblem] = useState<string>();
  const input = useRef<HTMLInputElement | null>(null);
  const attach = useCallback((field: HTMLInputElement | null) => {
    if (field && folder) field.webkitdirectory = true;
    input.current = field;
  }, [folder]);
  const attempt = useRef(0);
  const limits = useId();
  const warning = useId();
  useEffect(() => {
    // Disabling the file field can drop focus. Leave it alone if the user moved on.
    if (!reading && !sending && document.activeElement === document.body) input.current?.focus();
  }, [reading, sending]);
  const title = name.trim();
  const tooLong = [...title].length > 80;
  const ready = !!preview?.images.length && !!title && !tooLong && !reading && !sending && !problem;
  // Avoid rebuilding every data URL on each keystroke in the name field.
  const pictures = useMemo(
    () => preview?.images.map((image) => (
      <li key={image.name}>
        <img alt="" loading="lazy" src={`data:${image.mime};base64,${image.base64}`} />
        <bdi>:{image.name}:</bdi>
      </li>
    )),
    [preview],
  );
  const pick = async (choice: FileList | null, paste?: "event" | "read") => {
    if (confirming.current) return;
    const id = ++attempt.current;
    const current = () => !!input.current && attempt.current === id;
    setSelection(undefined);
    setProblem(undefined);
    setManualPaste(undefined);
    setReading(false);
    const unreadable = paste
      ? t("Could not paste pictures. Check access and copy up to 16 MiB of pictures.")
      : zip
        ? t("Could not read the ZIP. Check the format and size (up to 16 MiB).")
        : folder
          ? t("Could not read the folder. Check access and select up to 16 MiB of pictures.")
          : t("Could not read the pictures. Check the format and size (up to 16 MiB in total).");
    const empty = paste
      ? t("No usable pictures on the clipboard.")
      : zip
        ? t("No usable pictures in this ZIP.")
        : folder
          ? t("No usable pictures in this folder.")
          : t("No usable pictures selected.");
    try {
      let files: { name: string; file: Blob }[];
      if (paste) {
        if (input.current) input.current.value = "";
        if (paste === "read" && !navigator.clipboard?.read) return setManualPaste(id);
        setReading(true);
        files = await clipboardPictures(paste, choice, current);
        if (!current()) return;
        if (!files.length) setManualPaste(id);
      } else {
        if (!choice?.length) return setProblem(folder ? empty : undefined);
        if (choice.length > (zip ? 1 : 2048)) return setProblem(unreadable);
        files = folder ? folderPictures(choice) : Array.from(choice, (file) => ({ name: file.name, file }));
      }
      if (!files.length) return setProblem(empty);
      // Count even files over 1 MiB against the total before reading any. The core reports skips.
      let remaining = 16 * 1024 * 1024;
      if (files.reduce((sum, { file }) => sum + file.size, 0) > remaining) return setProblem(unreadable);
      setReading(true);
      const read: EmojiFile[] = [];
      for (const { file, name } of files) {
        const size = file.size;
        if (size > remaining) return setProblem(unreadable);
        const bytes = new Uint8Array(await file.arrayBuffer());
        if (!current()) return;
        if (bytes.length !== size) return setProblem(unreadable);
        remaining -= bytes.length;
        read.push({ name, bytes });
      }
      const data = zip ? read[0]!.bytes : read;
      const result = Array.isArray(data)
        ? await client.previewEmojiFiles(roomId, data)
        : await client.previewEmojiZip(roomId, data);
      if (!current()) return;
      setName(zip ? read[0]!.name.replace(/\.zip$/i, "").trim() || t("Emoji") : t("Emoji"));
      setSelection({ data, preview: result });
      if (!result.images.length) {
        if (paste) setManualPaste(id);
        setProblem(empty);
      }
    } catch {
      if (current()) {
        if (paste) setManualPaste(id);
        setProblem(unreadable);
      }
    } finally {
      if (current()) setReading(false);
    }
  };
  const pasted = (event: ClipboardEvent) => {
    event.preventDefault();
    event.stopPropagation();
    // This path is confined to the files in the event, even when it supplies none.
    void pick(event.clipboardData?.files ?? null, "event");
  };
  const add = async () => {
    if (!ready || !selection || confirming.current) return;
    confirming.current = true;
    setSending(true);
    try {
      const { data, preview } = selection;
      const names = preview.images.map((image) => image.name);
      if (Array.isArray(data)) await client.importEmojiFiles(roomId, title, data, names);
      else await client.importEmojiZip(roomId, title, data, names);
      // The room may have changed while importing. Never close another room's dialog.
      if (input.current) onAdded();
    } catch {
      // Some packs may already have reached the room. A retry needs a fresh preview.
      confirming.current = false;
      setSelection(undefined);
      if (input.current) input.current.value = "";
      setProblem(t("Could not finish importing. Check the room’s emoji before trying again."));
      setSending(false);
    }
  };
  return (
    <Dialog title={zip ? t("Import ZIP") : folder ? t("Import folder") : t("Import pictures")} onClose={onClose} busy={sending}>
      <div className="stack add-emoji-form">
        <label>
          {zip ? t("ZIP file") : folder ? t("Choose a folder") : t("Picture files")}
          <input
            ref={attach}
            type="file"
            accept={zip ? ".zip,application/zip,application/x-zip-compressed" : folder ? undefined : "image/png,image/gif,image/jpeg,image/webp"}
            multiple={source === "pictures"}
            data-autofocus={zip ? undefined : true}
            aria-describedby={limits}
            disabled={reading || sending}
            onChange={(e) => void pick(e.target.files)}
          />
        </label>
        <p id={limits}>
          {folder && <>{t("Includes pictures in subfolders.")} </>}
          {zip
            ? t("PNG, GIF, JPEG or WebP up to 1 MiB each. ZIP up to 16 MiB.")
            : t("PNG, GIF, JPEG or WebP up to 1 MiB each. Select up to 16 MiB in total.")}
        </p>
        {source === "pictures" && (
          <Button
            kind="outlined"
            aria-description={t("Paste pictures from the clipboard.")}
            aria-keyshortcuts="Control+V Meta+V"
            disabled={sending || reading}
            onClick={(event) => {
              if (event.isTrusted) void pick(null, "read");
            }}
            onPaste={pasted}
          >
            {t("Paste pictures")}
          </Button>
        )}
        {manualPaste && (
          <TextInput
            key={manualPaste}
            autoFocus
            autoComplete="off"
            label={t("Paste pictures from the clipboard.")}
            placeholder={/Mac|iPhone|iPad/.test(navigator.platform) ? "⌘+V" : "Ctrl+V"}
            value=""
            onChange={() => {}}
            onPaste={pasted}
          />
        )}
        {reading && <LoadingInline words={zip ? t("Reading ZIP…") : t("Reading pictures…")} />}
        {preview && <p role="status">{t("Ready to import {count} emoji. Skipped {skipped}.", { count: preview.images.length, skipped: preview.skipped })}</p>}
        {preview && preview.images.length > 0 && (
          <>
            <ul className="emoji-zip-preview" aria-label={t("Emoji preview")}>
              {pictures}
            </ul>
            <TextInput label={t("Pack name")} value={name} onChange={setName} error={tooLong ? t("Use up to 80 characters.") : undefined} disabled={sending} />
            <p id={warning}>{t("These emoji are for everyone in this room. The pictures are not encrypted. The server can see them.")}</p>
          </>
        )}
        {sending && <LoadingInline words={t("Importing emoji…")} />}
        {problem && <ErrorText text={problem} assertive />}
        <span className="dialog-actions">
          <Button kind="text" onClick={onClose} disabled={sending}>
            {t("Cancel")}
          </Button>
          <Button kind="text" onClick={() => void add()} aria-describedby={preview?.images.length ? warning : undefined} disabled={!ready}>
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
