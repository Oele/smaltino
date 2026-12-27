import { useLayoutEffect, useRef, useState } from "react";
import { Button } from "./Button";
import type { Client } from "./core";
import { ErrorText } from "./ErrorText";
import { t } from "./i18n";
import { ListRow } from "./ListRow";

/** Save exactly the pack that was selected. A cancelled request may still finish in the worker. */
export function SavePack({ client, roomId = null, packKey = "" }: { client: Client; roomId?: string | null; packKey?: string }) {
  const pending = useRef<symbol | undefined>(undefined);
  const [state, setState] = useState<"ready" | "saving" | "failed">("ready");
  const [problem, setProblem] = useState("");
  function cancel() {
    pending.current = undefined;
    setState("ready");
  }
  useLayoutEffect(() => {
    cancel();
    window.addEventListener("pagehide", cancel);
    return () => {
      pending.current = undefined;
      window.removeEventListener("pagehide", cancel);
    };
  }, [client, roomId, packKey]);
  async function save() {
    if (pending.current) return;
    const request = Symbol();
    pending.current = request;
    setState("saving");
    try {
      const bytes = await client.exportEmojiZip(roomId, packKey);
      if (pending.current !== request) return;
      const link = document.createElement("a");
      link.download = "emoji.zip";
      const url = URL.createObjectURL(new Blob([bytes as BlobPart], { type: "application/zip" }));
      try {
        link.href = url;
        document.body.append(link);
        link.click();
      } finally {
        link.remove();
        // Let the browser start reading the file before releasing it.
        setTimeout(() => URL.revokeObjectURL(url), 60_000);
      }
      setState("ready");
    } catch (e) {
      if (pending.current !== request) return;
      // (Trying again would end the same way: the core says so.)
      setProblem(e instanceof Error && e.name === "PackTooLarge" ? e.message : t("Could not save this pack. Try again."));
      setState("failed");
    } finally {
      if (pending.current === request) pending.current = undefined;
    }
  }
  const saving = state === "saving";
  const label = saving ? t("Preparing ZIP…") : t("Save as ZIP");
  return (
    <>
      {roomId === null ? (
        <Button kind="text" icon="download" disabled={saving} onClick={save} aria-live="polite">{label}</Button>
      ) : (
        <ListRow leading={{ icon: "download" }} headline={label} disabled={saving} onClick={save} aria-live="polite" />
      )}
      {saving && <Button kind="text" onClick={cancel}>{t("Cancel")}</Button>}
      {state === "failed" && <ErrorText text={problem} assertive />}
    </>
  );
}
