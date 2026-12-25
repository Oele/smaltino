import { t } from "./i18n";
import { useEffect, useState } from "react";
import type { Client, Person } from "./core";
import { Avatar } from "./Avatar";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { ErrorText } from "./ErrorText";
import { localpart } from "./format";
import { LoadingInline } from "./Loading";
import { PersonShared, usePersonShare } from "./personShare";

/**
 * Someone a link leads to (`matrix:u/…`, `https://matrix.to/#/@…`), from outside a
 * conversation they are in: who they are, as their server tells, and the way to write to
 * them, in the conversation of two with them (found, or begun). Laid out as the room a link
 * leads to is (RoomPreview.tsx). As on Android (ui/LinkedPerson.kt) and iOS
 * (OutsideLinks.swift).
 */
export function LinkedPerson({
  client,
  userId,
  onClose,
  onOpenRoom,
}: {
  client: Client;
  userId: string;
  onClose: () => void;
  /** Called with the conversation of two, once "Message" has found or begun it. */
  onOpenRoom: (roomId: string) => void;
}) {
  const [found, setFound] = useState<Person | "nobody">();
  useEffect(() => {
    let current = true;
    setFound(undefined);
    client.findPerson(userId).then(
      (person) => current && setFound(person ?? "nobody"),
      () => current && setFound("nobody"),
    );
    return () => {
      current = false;
    };
  }, [client, userId]);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  const person = found === "nobody" ? undefined : found;
  const name = person?.display_name || localpart(userId);
  // (Writing to oneself is not a conversation of two.)
  const writable = person !== undefined && userId !== client.userId;
  const sharing = usePersonShare(client, userId);
  return (
    <Dialog title={name} onClose={onClose}>
      <div className="room-seen linked-person" role="group" aria-label={name}>
        <Avatar client={client} id={userId} url={person?.avatar_url} name={name} />
        <p className="muted small">{userId}</p>
        {sharing && person && (
          <Button kind="text" icon={sharing.icon} disabled={sharing.status === "busy"} onClick={sharing.share}>
            {sharing.label}
          </Button>
        )}
        <PersonShared status={sharing?.status} />
      </div>
      {found === undefined && <LoadingInline />}
      {found === "nobody" && <ErrorText text={t("Nobody has that address.")} />}
      {problem && <ErrorText text={problem} assertive />}
      {/* A dialog's answers: text, the way out first and the answer last, at its end. */}
      <span className="dialog-actions">
        <Button kind="text" onClick={onClose}>
          {t("Close")}
        </Button>
        {writable && (
          <Button
            kind="text"
            disabled={busy}
            onClick={() => {
              setBusy(true);
              setProblem(undefined);
              client.startDirectChat(userId).then(
                (roomId) => {
                  onClose();
                  onOpenRoom(roomId);
                },
                (e) => {
                  setBusy(false);
                  setProblem(e instanceof Error ? e.message : String(e));
                },
              );
            }}
          >
            {t("Message")}
          </Button>
        )}
      </span>
    </Dialog>
  );
}
