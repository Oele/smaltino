import { type ReactNode, useEffect, useId, useMemo, useRef, useState } from "react";
import { t } from "./i18n";
import type { Bringing, Brought, Client, ServerEmoji, ServerEmojiList, SignalPack, Stoppable } from "./core";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { folded } from "./emojiNames";
import { EmptyState } from "./EmptyState";
import { ErrorText, errorWords } from "./ErrorText";
import { ListRow } from "./ListRow";
import { LoadingInline } from "./Loading";
import { useMediaUrl } from "./media";
import { NAME_LIMIT } from "./PackDialog";
import { watchPictures, WhenNear } from "./PackPicture";
import { pictureCount } from "./RoomPacks";
import { SectionHeader } from "./SectionHeader";
import { SearchField, TextInput } from "./TextInput";

// Pictures of other services made a pack here: the emoji of a Mastodon server, and a sticker
// pack of Signal's. Such a service sees who asks it (the browser's network address), so each
// window first says whom it will ask, and asks nothing before the button is pressed. Asking,
// and all that is distrusted of the answer, is the core's (`outside.rs`).

type Outside = { client: Client; roomId: string; onAdded: () => void; onClose: () => void };

/** As many as go into packs at once (the core's `TAKEN_AT_MOST`). */
const TAKEN_AT_MOST = 1000;

/** A picture that the core fetches from outside; an empty place until it has come, or where it does not. */
function OutsidePicture({ client, address, load }: { client: Client; address: string; load: () => Promise<Uint8Array> }) {
  const url = useMediaUrl(client, `outside ${address}`, load);
  return url && url !== "failed" ? <img src={url} alt="" /> : <span className="sticker-waiting" aria-hidden="true" />;
}

/**
 * Where the pictures go: with the user in every room, or for everyone in this room, a pack of
 * its own there, with a name; the latter only offered to who may make one (`mayMake`).
 */
function useTarget({ client, roomId }: { client: Client; roomId: string }, suggested: string) {
  const [mayMake, setMayMake] = useState(false);
  const [room, setRoom] = useState(false);
  const [name, setName] = useState<string>();
  const header = useId();
  useEffect(() => {
    let current = true;
    client.emojiPermissions(roomId).then(
      (allowed) => current && setMayMake(allowed.may_import),
      () => undefined,
    );
    return () => {
      current = false;
    };
  }, [client, roomId]);
  const title = (name ?? suggested).trim();
  const fields = (disabled: boolean): ReactNode => (
    <>
      {mayMake && (
        <fieldset className="choices" aria-labelledby={header}>
          <SectionHeader className="outset" id={header} title={t("For whom")} tone="primary" atTop />
          <ListRow
            className="outset"
            density="compact"
            wrap
            disabled={disabled}
            leading={{ radio: { name: "outside-for-whom", checked: !room, onChange: () => setRoom(false) } }}
            headline={t("Me, in every room")}
          />
          <ListRow
            className="outset"
            density="compact"
            wrap
            disabled={disabled}
            leading={{ radio: { name: "outside-for-whom", checked: room, onChange: () => setRoom(true) } }}
            headline={t("Everyone in this room")}
          />
        </fieldset>
      )}
      {mayMake && room && <TextInput label={t("Pack name")} value={name ?? suggested} onChange={setName} limit={NAME_LIMIT} disabled={disabled} />}
      <p className="muted small pack-notice">
        {t("Pack pictures are not encrypted. The server can see them.")} {t("Others made these pictures: add them only if you may use them.")}
      </p>
    </>
  );
  return { fields, title, into: mayMake && room ? roomId : undefined, ready: !room || title !== "" };
}

/** What became of it, where not every picture could be had: said before the window goes. */
function Partly({ title, brought, onAdded }: { title: string; brought: Brought; onAdded: () => void }) {
  return (
    <Dialog title={title} onClose={onAdded}>
      <div className="stack add-emoji-form">
        <p role="status">{t("Added {added}. {left} could not be had or used.", { added: brought.added, left: brought.left_out })}</p>
        <span className="dialog-actions">
          <Button kind="text" onClick={onAdded}>
            {t("Close")}
          </Button>
        </span>
      </div>
    </Dialog>
  );
}

/** One that is under way: whether whoever left it still waits to hear that it was stopped, and whether it failed. */
interface Going {
  stop: () => Promise<boolean>;
  leaving?: boolean;
  failed?: boolean;
}

/**
 * Bringing them, once: what is under way and how far, what went wrong, and what was left out.
 * Whoever leaves the window, whichever way, ends it, and nothing was written then; but not
 * once every picture is there, while the pack itself is `writing`. The core knows first when
 * that begins: where it says that leaving comes too late, the window stays (`leave`) until the
 * pack is there.
 */
function useBringing(onAdded: () => void) {
  const [sending, setSending] = useState(false);
  const [progress, setProgress] = useState<Bringing>();
  const [problem, setProblem] = useState<string>();
  const [brought, setBrought] = useState<Brought>();
  const going = useRef<Going>(undefined);
  const gone = useRef(false);
  useEffect(() => {
    gone.current = false;
    return () => {
      gone.current = true;
      void going.current?.stop();
    };
  }, []);
  const bring = async (what: (onProgress: (progress: Bringing) => void) => Stoppable<Brought>) => {
    if (going.current) return;
    setSending(true);
    setProgress(undefined);
    setProblem(undefined);
    const { done, stop } = what((now) => !gone.current && setProgress(now));
    const mine: Going = { stop };
    going.current = mine;
    try {
      const brought = await done;
      if (gone.current) return;
      if (brought.left_out > 0) setBrought(brought);
      else onAdded();
    } catch (e) {
      mine.failed = true;
      if (!gone.current && !mine.leaving) setProblem(errorWords(e));
    } finally {
      going.current = undefined;
      setSending(false);
    }
  };
  const leave = async (then: () => void) => {
    const now = going.current;
    if (now) {
      now.leaving = true;
      // (One that failed by itself meanwhile has nothing to stay for.)
      if (!(await now.stop()) && !now.failed) return void (now.leaving = false);
    }
    if (!gone.current) then();
  };
  return { sending, progress, writing: sending && progress !== undefined && progress.done === progress.all, problem, brought, bring, leave };
}

/** Asking, and only the answer to the last question counts: going back or closing drops it. */
function useAsking<Answer>() {
  const [answer, setAnswer] = useState<Answer>();
  const [asking, setAsking] = useState(false);
  const [problem, setProblem] = useState<string>();
  const last = useRef(0);
  useEffect(() => () => void last.current++, []);
  const ask = async (what: () => Promise<Answer>) => {
    const mine = ++last.current;
    setAsking(true);
    setProblem(undefined);
    try {
      const told = await what();
      if (last.current === mine) setAnswer(told);
    } catch (e) {
      if (last.current === mine) setProblem(errorWords(e));
    } finally {
      if (last.current === mine) setAsking(false);
    }
  };
  const again = () => {
    last.current++;
    setAnswer(undefined);
    setAsking(false);
    setProblem(undefined);
  };
  /** What went wrong was about the words before these. */
  const typing = (set: (words: string) => void) => (words: string) => {
    set(words);
    setProblem(undefined);
  };
  return { answer, asking, problem, ask, again, typing };
}

/** The emoji of a Mastodon server: asked by its name, looked through, and some or all of them taken along. */
export function ServerEmojiDialog({ client, roomId, onAdded, onClose }: Outside) {
  const [typed, setTyped] = useState("");
  // The server that is meant, as the core reads it: named before it is asked.
  const [server, setServer] = useState<string>();
  useEffect(() => {
    let current = true;
    client.emojiServer(typed).then(
      (name) => current && setServer(name),
      () => current && setServer(undefined),
    );
    return () => {
      current = false;
    };
  }, [client, typed]);
  const { answer, asking, problem, ask, again, typing } = useAsking<ServerEmojiList>();
  if (answer) return <ChooseServerEmoji client={client} roomId={roomId} list={answer} onAgain={again} onAdded={onAdded} onClose={onClose} />;
  return (
    <Dialog title={t("Emoji of a Mastodon server")} onClose={onClose}>
      <form
        className="stack add-emoji-form"
        onSubmit={(e) => {
          e.preventDefault();
          if (server && !asking) void ask(() => client.serverEmoji(typed));
        }}
      >
        <TextInput label={t("Name of the server")} value={typed} onChange={typing(setTyped)} autoFocus autoComplete="off" placeholder="example.social" />
        <p role="note">
          {server
            ? t("{server} sees your network address, and so does the server that keeps its pictures. It is asked once you choose Show emoji.", { server })
            : t("The server you name sees your network address. It is asked once you choose Show emoji.")}
        </p>
        {asking && <LoadingInline words={t("Asking the server…")} />}
        {problem && <ErrorText text={problem} assertive />}
        <span className="dialog-actions">
          <Button kind="text" onClick={onClose}>
            {t("Cancel")}
          </Button>
          <Button kind="text" type="submit" disabled={!server || asking}>
            {t("Show emoji")}
          </Button>
        </span>
      </form>
    </Dialog>
  );
}

function ChooseServerEmoji({ client, roomId, list, onAgain, onAdded, onClose }: Outside & { list: ServerEmojiList; onAgain: () => void }) {
  const title = t("Emoji of {server}", { server: list.server });
  // Those chosen, by the address of their picture: the name need not be only one's.
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  const [sought, setSought] = useState("");
  const target = useTarget({ client, roomId }, list.server);
  const { sending, progress, writing, problem, brought, bring, leave } = useBringing(onAdded);
  const cancel = () => void leave(onClose);
  const watch = useMemo(watchPictures, []);
  const all = useMemo(() => list.groups.flatMap((group) => group.emoji), [list]);
  const shown = useMemo(() => {
    const words = folded(sought).split(/\s+/).filter(Boolean);
    return list.groups
      .map((group) => ({ ...group, emoji: group.emoji.filter((one) => words.every((word) => folded(one.name).includes(word))) }))
      .filter((group) => group.emoji.length > 0);
  }, [list, sought]);
  const inSight = shown.flatMap((group) => group.emoji);
  const wholly = inSight.length > 0 && inSight.every((one) => chosen.has(one.url));
  const choose = (some: ServerEmoji[], on: boolean) =>
    setChosen((before) => {
      const after = new Set(before);
      for (const one of some) if (on) after.add(one.url);
      else after.delete(one.url);
      return after;
    });
  if (brought) return <Partly title={title} brought={brought} onAdded={onAdded} />;
  const tooMany = chosen.size > TAKEN_AT_MOST;
  return (
    <Dialog title={title} onClose={cancel} page="found" back={{ label: t("Another server"), onClick: () => void leave(onAgain) }} busy={writing}>
      <div className="stack add-emoji-form">
        {all.length === 0 ? (
          <EmptyState text={t("This server has no emoji of its own.")} />
        ) : (
          <>
            <SearchField compact value={sought} onChange={setSought} placeholder={t("Search emoji")} />
            <div className="outside-chosen">
              <span role="status">{chosen.size === 0 ? t("None chosen") : t("{n} chosen", { n: chosen.size })}</span>
              <Button kind="text" disabled={sending || inSight.length === 0} onClick={() => choose(inSight, !wholly)}>
                {wholly ? t("Choose none") : t("Choose all")}
              </Button>
            </div>
            {/* (Reached with the keyboard, to be scrolled, where nothing in it is.) */}
            <div className="emoji-list outside-emoji">
              {shown.length === 0 && <EmptyState text={t("No emoji by that name.")} />}
              {shown.map((group) => (
                <section key={group.name ?? ""} role="group" aria-label={group.name ?? t("Other emoji")}>
                  <h3>{group.name ?? t("Other emoji")}</h3>
                  <div className="emoji-grid">
                    {group.emoji.map((one) => (
                      <button
                        key={`${one.name} ${one.url}`}
                        type="button"
                        className="custom-emoji"
                        title={`:${one.name}:`}
                        aria-label={`:${one.name}:`}
                        aria-pressed={chosen.has(one.url)}
                        disabled={sending}
                        onClick={() => choose([one], !chosen.has(one.url))}
                      >
                        <WhenNear watch={watch}>
                          <OutsidePicture client={client} address={one.url} load={() => client.serverEmojiPicture(one.url)} />
                        </WhenNear>
                      </button>
                    ))}
                  </div>
                </section>
              ))}
            </div>
            {list.cut && <p className="muted small pack-notice">{t("The server has more emoji than fit here.")}</p>}
            {target.fields(sending)}
          </>
        )}
        {sending && <LoadingInline words={progress ? t("Importing emoji, {n} of {total}…", { n: progress.done, total: progress.all }) : t("Importing emoji…")} />}
        {tooMany && <ErrorText text={t("Choose at most {most} emoji at a time.", { most: TAKEN_AT_MOST })} />}
        {problem && <ErrorText text={problem} assertive />}
        <span className="dialog-actions">
          <Button kind="text" disabled={writing} onClick={cancel}>
            {t("Cancel")}
          </Button>
          <Button
            kind="text"
            disabled={sending || chosen.size === 0 || tooMany || !target.ready}
            onClick={() =>
              void bring((onProgress) => {
                const taken = new Set(chosen);
                // (One picture under two names goes along once.)
                const emoji = all.filter((one) => taken.delete(one.url));
                return client.bringServerEmoji(target.into, target.title, list.server, emoji, onProgress);
              })
            }
          >
            {t("Add")}
          </Button>
        </span>
      </div>
    </Dialog>
  );
}

/** A sticker pack of Signal's, by the link that shares it: shown first, and made a pack here once that is wanted. */
export function SignalStickersDialog({ client, roomId, onAdded, onClose }: Outside) {
  const [link, setLink] = useState("");
  const { answer, asking, problem, ask, again, typing } = useAsking<{ pack: SignalPack; from: string }>();
  if (answer) return <TakeSignalPack client={client} roomId={roomId} pack={answer.pack} link={answer.from} onAgain={again} onAdded={onAdded} onClose={onClose} />;
  return (
    <Dialog title={t("Stickers from Signal")} onClose={onClose}>
      <form
        className="stack add-emoji-form"
        onSubmit={(e) => {
          e.preventDefault();
          // (With the link it was asked by: the field may say another by the time it comes.)
          if (link.trim() && !asking) void ask(async () => ({ pack: await client.signalPack(link), from: link }));
        }}
      >
        <TextInput label={t("Link to a sticker pack")} value={link} onChange={typing(setLink)} autoFocus autoComplete="off" placeholder="https://signal.art/addstickers/#pack_id=…" />
        <p role="note">{t("Signal's server sees your network address and which sticker pack it is. It is asked once you choose Show stickers.")}</p>
        {asking && <LoadingInline words={t("Asking the server…")} />}
        {problem && <ErrorText text={problem} assertive />}
        <span className="dialog-actions">
          <Button kind="text" onClick={onClose}>
            {t("Cancel")}
          </Button>
          <Button kind="text" type="submit" disabled={!link.trim() || asking}>
            {t("Show stickers")}
          </Button>
        </span>
      </form>
    </Dialog>
  );
}

function TakeSignalPack({ client, roomId, pack, link, onAgain, onAdded, onClose }: Outside & { pack: SignalPack; link: string; onAgain: () => void }) {
  const name = pack.title ?? t("Stickers");
  const target = useTarget({ client, roomId }, name);
  const { sending, progress, writing, problem, brought, bring, leave } = useBringing(onAdded);
  const cancel = () => void leave(onClose);
  const watch = useMemo(watchPictures, []);
  const title = t("Stickers from Signal");
  if (brought) return <Partly title={title} brought={brought} onAdded={onAdded} />;
  return (
    <Dialog title={title} onClose={cancel} page="found" back={{ label: t("Another link"), onClick: () => void leave(onAgain) }} busy={writing}>
      <div className="stack add-emoji-form">
        <div>
          <SectionHeader className="outset" title={name} level={3} atTop />
          <p className="muted small room-pack-about">{[pictureCount(pack.stickers.length), pack.author].filter(Boolean).join(" · ")}</p>
        </div>
        <div className="emoji-list outside-emoji" role="group" aria-label={t("Pictures in {name}", { name })} tabIndex={0}>
          <ul className="sticker-grid outside-stickers">
            {pack.stickers.map((sticker) => (
              <li key={sticker.id} aria-label={sticker.emoji ?? t("Sticker")}>
                <WhenNear watch={watch}>
                  <OutsidePicture client={client} address={`${link.trim()} ${sticker.id}`} load={() => client.signalSticker(link, sticker.id)} />
                </WhenNear>
              </li>
            ))}
          </ul>
        </div>
        {target.fields(sending)}
        {sending && <LoadingInline words={progress ? t("Importing stickers, {n} of {total}…", { n: progress.done, total: progress.all }) : t("Importing stickers…")} />}
        {problem && <ErrorText text={problem} assertive />}
        <span className="dialog-actions">
          <Button kind="text" disabled={writing} onClick={cancel}>
            {t("Cancel")}
          </Button>
          <Button kind="text" disabled={sending || !target.ready} onClick={() => void bring((onProgress) => client.bringSignalPack(target.into, target.title, link, onProgress))}>
            {t("Add")}
          </Button>
        </span>
      </div>
    </Dialog>
  );
}
