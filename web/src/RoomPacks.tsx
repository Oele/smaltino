import { useEffect, useId, useRef, useState } from "react";
import { t } from "./i18n";
import type { Client, HeldPacks, ImagePack } from "./core";
import { ConfirmDialog } from "./Dialog";
import { EmptyState } from "./EmptyState";
import { ErrorText, errorWords } from "./ErrorText";
import { ListRow } from "./ListRow";
import { LoadingRows } from "./Loading";
import { readFile } from "./media";
import { PackDialog, PackFace, packUses } from "./PackDialog";
import { Sticker } from "./PackPicture";
import { SavePack } from "./SavePack";
import { SectionHeader } from "./SectionHeader";

/** How many rows stand in for the packs while they load. */
const PACKS_WAITING = 2;

/**
 * The packs of pictures a room holds (MSC2545), as a room's info: asked of the server as the
 * info opens, since packs do not come with sync. `held` is undefined while that is under way.
 */
export function useRoomPacks(client: Client, roomId: string, asked = 0): { held?: HeldPacks; problem?: string } {
  const [held, setHeld] = useState<HeldPacks>();
  const [problem, setProblem] = useState<string>();
  useEffect(() => {
    let current = true;
    setProblem(undefined);
    client.roomPacks(roomId).then(
      (all) => current && setHeld(all),
      (e) => {
        if (!current) return;
        setProblem(errorWords(e));
        setHeld({ may_change: false, packs: [] });
      },
    );
    return () => {
      current = false;
    };
  }, [client, roomId, asked]);
  return { held, problem };
}

/** The way to a space's packs from its info, with how many it holds: where there are any, or for who may make one. */
export function SpacePacksRow({ client, spaceId, onOpen }: { client: Client; spaceId: string; onOpen: () => void }) {
  const { held } = useRoomPacks(client, spaceId);
  if (!held || (held.packs.length === 0 && !held.may_change)) return null;
  return (
    <ListRow
      title={t("Show the emoji and stickers")}
      headline={t("Emoji and stickers")}
      leading={{ icon: "sticker" }}
      trailing={{ chevron: String(held.packs.length) }}
      onClick={onOpen}
    />
  );
}

/** How many pictures a pack holds, in words. */
export function pictureCount(n: number): string {
  return n === 0 ? t("No pictures yet") : n === 1 ? t("1 picture") : t("{n} pictures", { n });
}

/** What stands under a pack's name: how much is in it, what it is for where that is one thing, and whom it is owed to. */
export function packAbout(pack: ImagePack): string {
  const use = pack.usage === "both" ? undefined : packUses().find(([usage]) => usage === pack.usage)?.[1];
  return [pictureCount(pack.images.length), use, pack.attribution].filter(Boolean).join(" · ");
}

/**
 * The room's packs, on a page of the room's info: each under its name, with its pictures and
 * their names (`:name:`, as they are written), whom they are owed to if the pack says, and
 * the switch that takes the pack along to every room of the user's, as the sticker picker
 * has it. Whoever may change the room's packs makes a new one here, puts pictures in, says
 * what a pack is, and deletes it; taking a picture out stays in the picker. The link to the
 * room is how its packs are given to others (`onShare`). A space's are the same (`space`): they
 * are offered in its rooms as well, and its link is shared from its info.
 */
export function PacksPage({ client, roomId, space = false, onShare }: { client: Client; roomId: string; space?: boolean; onShare?: () => void }) {
  const [asked, setAsked] = useState(0);
  const { held, problem } = useRoomPacks(client, roomId, asked);
  const again = () => setAsked((n) => n + 1);
  // The pack being changed, by its key: one change at a time, the list is asked again after each.
  const [changing, setChanging] = useState<string>();
  const [changeProblem, setChangeProblem] = useState<string>();
  const [open, setOpen] = useState<{ what: "new" } | { what: "edit" | "delete"; pack: ImagePack }>();
  const adding = useRef<HTMLInputElement>(null);
  const addingTo = useRef<string | undefined>(undefined);
  const notice = useId();
  if (!held) return <LoadingRows className="outset" count={PACKS_WAITING} words={t("Loading the emoji and stickers…")} />;
  const { packs, may_change: mayChange } = held;
  async function change(key: string, what: () => Promise<unknown>) {
    if (changing !== undefined) return;
    setChanging(key);
    setChangeProblem(undefined);
    try {
      await what();
    } catch (e) {
      setChangeProblem(errorWords(e));
    } finally {
      setChanging(undefined);
      again();
    }
  }
  const add = (key: string, files: File[]) =>
    change(key, async () => {
      for (const file of files) {
        const read = await readFile(file);
        if (!read.mime.startsWith("image/")) throw new Error(t("{name} is not a picture.", { name: file.name }));
        // Named after the file, without what follows its last dot.
        const name = file.name.replace(/\.[^.]*$/, "") || file.name;
        await client.fillPack(roomId, key, { name, mime: read.mime, bytes: read.bytes, width: read.width, height: read.height });
      }
    });
  return (
    <>
      {problem && <ErrorText text={problem} onRetry={again} />}
      {packs.length === 0 && !problem && <EmptyState size="page" icon="sticker" text={space ? t("This space has no emoji or stickers of its own.") : t("This room has no emoji or stickers of its own.")} />}
      {space && <p className="muted small pack-notice">{t("The rooms made in this space offer its packs too, to those who are in the space.")}</p>}
      {changeProblem && <ErrorText text={changeProblem} assertive />}
      <div className="room-info-rows outset">
        {mayChange && <ListRow headline={t("New pack")} leading={{ icon: "plus" }} onClick={() => setOpen({ what: "new" })} />}
        {onShare && packs.some((pack) => pack.images.length > 0) && (
          <ListRow headline={t("Share these packs")} supporting={t("Give others the link to this room.")} wrap leading={{ icon: "share" }} onClick={onShare} />
        )}
      </div>
      {mayChange && packs.length > 0 && <p className="muted small pack-notice" id={notice}>{t("Pack pictures are not encrypted. The server can see them.")}</p>}
      {packs.map((pack) => (
        <section key={pack.key} className="room-pack" aria-label={pack.name}>
          <div className="room-pack-head">
            {pack.picture && <PackFace client={client} url={pack.picture} />}
            <div>
              <SectionHeader title={pack.name} level={4} />
              <p className="muted small room-pack-about">{packAbout(pack)}</p>
            </div>
          </div>
          <div className="room-info-rows outset">
            {pack.images.length > 0 && (
              <ListRow
                headline={t("Use in every room")}
                leading={{ icon: "sticker" }}
                trailing={{ switch: { on: pack.everywhere, onChange: (on) => void change(pack.key, () => client.setPackEverywhere(roomId, pack.key, on)) } }}
              />
            )}
            {pack.room_id === roomId && pack.images.length > 0 && <SavePack client={client} roomId={roomId} packKey={pack.key} />}
            {pack.may_change && (
              <>
                <ListRow
                  headline={t("Add pictures")}
                  title={t("Add pictures to {name}", { name: pack.name })}
                  leading={{ icon: "gallery" }}
                  disabled={changing !== undefined}
                  onClick={() => {
                    addingTo.current = pack.key;
                    adding.current?.click();
                  }}
                />
                <ListRow
                  headline={t("Edit pack")}
                  title={t("Edit {name}", { name: pack.name })}
                  leading={{ icon: "edit" }}
                  disabled={changing !== undefined}
                  onClick={() => setOpen({ what: "edit", pack })}
                />
              </>
            )}
          </div>
          {pack.images.length > 0 && (
            <ul className="room-pack-pictures" aria-label={t("Pictures in {name}", { name: pack.name })}>
              {pack.images.map((image) => (
                <li key={image.name} title={image.body}>
                  <Sticker client={client} image={image} />
                  <span className="room-pack-name">:{image.name}:</span>
                </li>
              ))}
            </ul>
          )}
        </section>
      ))}
      <input
        ref={adding}
        type="file"
        accept="image/*"
        multiple
        hidden
        aria-label={t("Pictures to add to the pack")}
        aria-describedby={notice}
        onChange={(e) => {
          const files = [...(e.target.files ?? [])];
          e.target.value = "";
          if (addingTo.current !== undefined && files.length > 0) void add(addingTo.current, files);
        }}
      />
      {open && open.what !== "delete" && (
        <PackDialog
          client={client}
          roomId={roomId}
          pack={open.what === "edit" ? open.pack : undefined}
          onDelete={open.what === "edit" ? () => setOpen({ what: "delete", pack: open.pack }) : undefined}
          onDone={() => {
            setOpen(undefined);
            again();
          }}
          onClose={() => setOpen(undefined)}
        />
      )}
      {open?.what === "delete" && (
        <ConfirmDialog
          title={t("Delete {name}?", { name: open.pack.name })}
          text={
            space
              ? t("The pack goes for everyone in this space and its rooms. Messages sent with its pictures keep them.")
              : t("The pack goes for everyone in this room. Messages sent with its pictures keep them.")
          }
          action={t("Delete")}
          onConfirm={async () => {
            await client.deletePack(roomId, open.pack.key);
            setOpen(undefined);
            again();
          }}
          onCancel={() => setOpen(undefined)}
        />
      )}
    </>
  );
}
