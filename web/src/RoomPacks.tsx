import { useEffect, useState } from "react";
import { t } from "./i18n";
import type { Client, ImagePack } from "./core";
import { EmptyState } from "./EmptyState";
import { ErrorText } from "./ErrorText";
import { ListRow } from "./ListRow";
import { LoadingRows } from "./Loading";
import { Sticker } from "./PackPicture";
import { SavePack } from "./SavePack";
import { SectionHeader } from "./SectionHeader";

/** How many rows stand in for the packs while they load. */
const PACKS_WAITING = 2;

/**
 * The packs of pictures a room holds (MSC2545), as a room's info: asked of the server as the
 * info opens, since packs do not come with sync. `undefined` while that is under way.
 */
export function useRoomPacks(client: Client, roomId: string, asked = 0): { packs?: ImagePack[]; problem?: string } {
  const [packs, setPacks] = useState<ImagePack[]>();
  const [problem, setProblem] = useState<string>();
  useEffect(() => {
    let current = true;
    setProblem(undefined);
    client.roomPacks(roomId).then(
      (all) => current && setPacks(all),
      (e) => {
        if (!current) return;
        setProblem(e instanceof Error ? e.message : String(e));
        setPacks([]);
      },
    );
    return () => {
      current = false;
    };
  }, [client, roomId, asked]);
  return { packs, problem };
}

/** How many pictures a pack holds, in words. */
export function pictureCount(n: number): string {
  return n === 1 ? t("1 picture") : t("{n} pictures", { n });
}

/**
 * The room's packs, on a page of the room's info: each under its name, with its pictures and
 * their names (`:name:`, as they are written), whom they are owed to if the pack says, and
 * the switch that takes the pack along to every room of the user's, as the sticker picker
 * has it. Adding pictures and taking them out stays in the picker, for whoever may change
 * the room.
 */
export function PacksPage({ client, roomId }: { client: Client; roomId: string }) {
  const [asked, setAsked] = useState(0);
  const { packs, problem } = useRoomPacks(client, roomId, asked);
  const [changing, setChanging] = useState<string>();
  const [changeProblem, setChangeProblem] = useState<string>();
  if (!packs) return <LoadingRows className="outset" count={PACKS_WAITING} words={t("Loading the emoji and stickers…")} />;
  async function takeAlong(pack: ImagePack, on: boolean) {
    // (One change at a time: the list is asked again after each.)
    if (changing !== undefined) return;
    setChanging(pack.key);
    setChangeProblem(undefined);
    try {
      await client.setPackEverywhere(roomId, pack.key, on);
      setAsked((n) => n + 1);
    } catch (e) {
      setChangeProblem(e instanceof Error ? e.message : String(e));
    } finally {
      setChanging(undefined);
    }
  }
  return (
    <>
      {problem && <ErrorText text={problem} onRetry={() => setAsked((n) => n + 1)} />}
      {packs.length === 0 && !problem && <EmptyState size="page" icon="sticker" text={t("This room has no emoji or stickers of its own.")} />}
      {changeProblem && <ErrorText text={changeProblem} assertive />}
      {packs.map((pack) => (
        <section key={pack.key} className="room-pack" aria-label={pack.name}>
          <SectionHeader title={pack.name} level={4} />
          <p className="muted small room-pack-about">{[pictureCount(pack.images.length), pack.attribution].filter(Boolean).join(" · ")}</p>
          <div className="room-info-rows outset">
            <ListRow
              headline={t("Use in every room")}
              leading={{ icon: "sticker" }}
              trailing={{ switch: { on: pack.everywhere, onChange: (on) => void takeAlong(pack, on) } }}
            />
            {pack.room_id === roomId && pack.images.length > 0 && <SavePack client={client} roomId={roomId} packKey={pack.key} />}
          </div>
          <ul className="room-pack-pictures" aria-label={t("Pictures in {name}", { name: pack.name })}>
            {pack.images.map((image) => (
              <li key={image.name} title={image.body}>
                <Sticker client={client} image={image} />
                <span className="room-pack-name">:{image.name}:</span>
              </li>
            ))}
          </ul>
        </section>
      ))}
    </>
  );
}
