import { useEffect, useId, useRef, useState } from "react";
import { t } from "./i18n";
import type { Client, ImagePack, PackUse } from "./core";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { ErrorText, errorWords } from "./ErrorText";
import { ListRow } from "./ListRow";
import { readForPack } from "./media";
import { usePackPicture } from "./PackPicture";
import { SectionHeader } from "./SectionHeader";
import { TextInput } from "./TextInput";

/** As long as the core lets them be (stickers/manage.rs). */
export const NAME_LIMIT = 80;
const CREDIT_LIMIT = 200;

/** What a pack can be for, in the order of the choice, by the word for it. */
export function packUses(): [PackUse, string][] {
  return [
    ["both", t("Emoji and stickers")],
    ["emoji", t("Emoji")],
    ["sticker", t("Stickers")],
  ];
}

/** The picture that stands for a pack: one it has at the server. */
export function PackFace({ client, url }: { client: Client; url: string }) {
  const shown = usePackPicture(client, url);
  return shown ? <img className="pack-face" src={shown} alt="" /> : <span className="pack-face" aria-hidden="true" />;
}

/**
 * A new pack of a room, or what one says of itself: its name, its picture, whom it is owed to
 * and what it is for. Only for who may change the room's packs. The pictures in it are not
 * changed here; from here it can be deleted, which is asked about first (`onDelete`).
 */
export function PackDialog({
  client,
  roomId,
  pack,
  onDone,
  onDelete,
  onClose,
}: {
  client: Client;
  roomId: string;
  /** The pack to change; a new one without it. */
  pack?: ImagePack;
  onDone: () => void;
  onDelete?: () => void;
  onClose: () => void;
}) {
  const [name, setName] = useState(pack?.name ?? "");
  const [credit, setCredit] = useState(pack?.attribution ?? "");
  const [usage, setUsage] = useState<PackUse>(pack?.usage ?? "both");
  // The picture it has, or one chosen now, which goes up when it is saved.
  const [kept, setKept] = useState(pack?.picture ?? undefined);
  const [chosen, setChosen] = useState<{ bytes: Uint8Array; url: string }>();
  useEffect(() => () => void (chosen && URL.revokeObjectURL(chosen.url)), [chosen]);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  const file = useRef<HTMLInputElement>(null);
  const useHeader = useId();
  const notice = useId();
  const pick = async (picked: File | undefined) => {
    if (!picked) return;
    setProblem(undefined);
    if (!picked.type.startsWith("image/")) return setProblem(t("{name} is not a picture.", { name: picked.name }));
    const bytes = await readForPack(picked);
    // (No kind: a photo may be a JPEG by now. The browser sees which it is.)
    setChosen({ bytes, url: URL.createObjectURL(new Blob([bytes as BlobPart])) });
  };
  const save = async () => {
    if (!name.trim() || busy) return;
    setBusy(true);
    setProblem(undefined);
    try {
      // (A copy goes to the core's worker: what was chosen is still here if this fails.)
      const picture = chosen ? await client.uploadPackPicture(roomId, chosen.bytes.slice()) : (kept ?? null);
      const details = { name, attribution: credit.trim() || null, usage, picture };
      if (pack) await client.changePack(roomId, pack.key, details);
      else await client.makePack(roomId, details);
      onDone();
    } catch (e) {
      setProblem(errorWords(e));
      setBusy(false);
    }
  };
  return (
    <Dialog title={pack ? t("Edit pack") : t("New pack")} onClose={onClose} busy={busy}>
      <form
        className="stack add-emoji-form"
        onSubmit={(e) => {
          e.preventDefault();
          void save();
        }}
      >
        <TextInput label={t("Name")} value={name} onChange={setName} limit={NAME_LIMIT} autoFocus={!pack} />
        <div>
          <label>
            {t("Picture (optional)")}
            <input ref={file} type="file" accept="image/png,image/jpeg,image/gif,image/webp" aria-describedby={notice} onChange={(e) => void pick(e.target.files?.[0])} />
          </label>
          <p className="muted small pack-notice" id={notice}>{t("Pack pictures are not encrypted. The server can see them.")}</p>
          {(chosen || kept) && (
            <span className="pack-face-row">
              {chosen ? <img className="pack-face" src={chosen.url} alt="" /> : kept && <PackFace client={client} url={kept} />}
              <Button
                kind="text"
                disabled={busy}
                onClick={() => {
                  setChosen(undefined);
                  setKept(undefined);
                  if (file.current) file.current.value = "";
                }}
              >
                {t("Remove picture")}
              </Button>
            </span>
          )}
        </div>
        <TextInput label={t("Credit (optional)")} value={credit} onChange={setCredit} limit={CREDIT_LIMIT} supporting={t("Who made the pictures, or where they are from.")} />
        <fieldset className="choices" aria-labelledby={useHeader}>
          <SectionHeader className="outset" id={useHeader} title={t("What it is for")} tone="primary" atTop />
          {packUses().map(([use, word]) => (
            <ListRow
              key={use}
              className="outset"
              density="compact"
              wrap
              leading={{ radio: { name: "pack-use", checked: usage === use, onChange: () => setUsage(use) } }}
              headline={word}
            />
          ))}
        </fieldset>
        {problem && <ErrorText text={problem} assertive />}
        {pack && onDelete && (
          <span className="dialog-actions">
            <Button kind="text" danger disabled={busy} onClick={onDelete}>
              {t("Delete pack")}
            </Button>
          </span>
        )}
        <span className="dialog-actions">
          <Button kind="text" disabled={busy} onClick={onClose}>
            {t("Cancel")}
          </Button>
          <Button kind="text" type="submit" disabled={!name.trim() || busy}>
            {pack ? t("Save") : t("Make")}
          </Button>
        </span>
      </form>
    </Dialog>
  );
}
