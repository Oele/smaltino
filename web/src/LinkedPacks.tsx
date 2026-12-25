import { useId, useRef, useState } from "react";
import { t } from "./i18n";
import type { Client, ImagePack, LinkedPacks } from "./core";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { ErrorText, errorWords } from "./ErrorText";
import { JoiningView, useJoin } from "./joins";
import { ListRow } from "./ListRow";
import { LoadingInline } from "./Loading";
import { Sticker } from "./PackPicture";
import { packAbout } from "./RoomPacks";
import { RoomSeen } from "./RoomPreview";
import { SectionHeader } from "./SectionHeader";
import { TextInput } from "./TextInput";

/** How many of a pack's pictures are shown to choose by. */
const PICTURES_SHOWN = 8;

/**
 * Packs of another room, by the link to it, to have in every room: the link shows the room and
 * its packs first, and nothing is added or joined before the user says so. Packs can only be
 * had from a room one is in: where the user is not, it is said that adding them joins the
 * room, and what that means; where they are not shown to those outside, joining comes first
 * and the packs are chosen after it.
 */
export function AddLinkedPacks({ client, onAdded, onClose }: { client: Client; onAdded: () => void; onClose: () => void }) {
  const [link, setLink] = useState("");
  const [found, setFound] = useState<LinkedPacks>();
  // The packs not wanted, by key: all of them are taken unless said otherwise.
  const [without, setWithout] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  // (What was looked for last: an answer to an older question is not shown.)
  const looking = useRef(0);
  const header = useId();
  const look = async (by: string) => {
    const mine = ++looking.current;
    setBusy(true);
    setProblem(undefined);
    try {
      const seen = await client.packsBehind(by);
      if (looking.current !== mine) return;
      setWithout([]);
      setFound(seen);
    } catch (e) {
      if (looking.current === mine) setProblem(errorWords(e));
    } finally {
      if (looking.current === mine) setBusy(false);
    }
  };
  const add = async (roomId: string, keys: string[]) => {
    setBusy(true);
    setProblem(undefined);
    try {
      await client.addPacks(roomId, keys);
      onAdded();
    } catch (e) {
      setProblem(errorWords(e));
      setBusy(false);
    }
  };
  const packs = found?.packs ?? undefined;
  const chosen = (packs ?? []).filter((pack) => !pack.everywhere && !without.includes(pack.key)).map((pack) => pack.key);
  const outside = found && !found.room.joined;
  const mayJoin = !!outside && !!found.address && found.room.access !== "invited" && found.room.access !== "asking";
  const { joining, join } = useJoin({
    // Chosen already: added now. Not to be seen from outside: shown now, to choose from.
    onJoined: (roomId) => void (packs ? add(roomId, chosen) : look(link)),
    onFailed: setProblem,
  });
  const waiting = busy || joining !== undefined;
  const again = () => {
    looking.current++;
    setFound(undefined);
    setProblem(undefined);
    setBusy(false);
  };
  if (!found)
    return (
      <Dialog title={t("Add packs from a link")} onClose={onClose}>
        <form
          className="stack add-emoji-form"
          onSubmit={(e) => {
            e.preventDefault();
            if (link.trim() && !waiting) void look(link);
          }}
        >
          <TextInput
            label={t("Link to a room")}
            value={link}
            onChange={setLink}
            autoFocus
            supporting={t("You see the room and its packs first. Nothing is added or joined yet.")}
          />
          {busy && <LoadingInline words={t("Looking the room up…")} />}
          {problem && <ErrorText text={problem} assertive />}
          <span className="dialog-actions">
            <Button kind="text" onClick={onClose}>
              {t("Cancel")}
            </Button>
            <Button kind="text" type="submit" disabled={!link.trim() || waiting}>
              {t("Show packs")}
            </Button>
          </span>
        </form>
      </Dialog>
    );
  return (
    <Dialog title={t("Add packs from a link")} onClose={onClose} page="found" back={{ label: t("Another link"), onClick: again }}>
      <div className="stack add-emoji-form">
        <RoomSeen client={client} seen={found.room} />
        {packs && packs.length === 0 && <p role="status">{t("This room has no emoji or stickers of its own.")}</p>}
        {packs && packs.length > 0 && (
          <fieldset className="choices" aria-labelledby={header}>
            <SectionHeader className="outset" id={header} title={t("Use in every room")} tone="primary" atTop />
            {packs.map((pack) => (
              <LinkedPack
                key={pack.key}
                client={client}
                pack={pack}
                checked={pack.everywhere || !without.includes(pack.key)}
                disabled={pack.everywhere || waiting}
                onChange={(on) => setWithout((all) => (on ? all.filter((key) => key !== pack.key) : [...all, pack.key]))}
              />
            ))}
          </fieldset>
        )}
        {outside && !(packs && packs.length === 0) && (
          <p role="note">
            {!mayJoin
              ? t("Its packs can only be used by people in the room.")
              : packs
                ? t("You are not in this room. Adding its packs joins it first: the people there can see that you are in it.")
                : t("The packs are shown only to people in the room. If you join, the people there can see that you are in it.")}
          </p>
        )}
        {joining && <JoiningView joining={joining} />}
        {problem && <ErrorText text={problem} assertive />}
        <span className="dialog-actions">
          <Button kind="text" onClick={onClose}>
            {joining ? t("Close") : t("Cancel")}
          </Button>
          {!outside && packs && packs.length > 0 && (
            <Button kind="text" disabled={waiting || chosen.length === 0} onClick={() => void add(found.room.id, chosen)}>
              {t("Add")}
            </Button>
          )}
          {mayJoin && !(packs && packs.length === 0) && (
            <Button
              kind="text"
              disabled={waiting || (packs !== undefined && chosen.length === 0)}
              onClick={() => {
                setProblem(undefined);
                join(found.room.name ?? found.address!, () => client.join(found.address!));
              }}
            >
              {packs ? t("Join and add") : t("Join and show packs")}
            </Button>
          )}
        </span>
      </div>
    </Dialog>
  );
}

/** One pack to take along or not, with the first of its pictures to choose by. */
function LinkedPack({ client, pack, checked, disabled, onChange }: { client: Client; pack: ImagePack; checked: boolean; disabled: boolean; onChange: (on: boolean) => void }) {
  return (
    <div className="linked-pack">
      <ListRow
        className="outset"
        wrap
        leading={{ check: { checked, onChange, disabled } }}
        headline={pack.name}
        supporting={pack.everywhere ? t("You have this pack in every room already.") : packAbout(pack)}
      />
      <span className="linked-pack-pictures" aria-hidden="true">
        {pack.images.slice(0, PICTURES_SHOWN).map((image) => (
          <Sticker key={image.name} client={client} image={image} />
        ))}
      </span>
    </div>
  );
}
