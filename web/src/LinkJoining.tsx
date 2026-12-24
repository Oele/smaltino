import { t, tx } from "./i18n";
import { useState } from "react";
import { suspendedWords, useSuspended } from "./account";
import { Button } from "./Button";
import type { Client } from "./core";
import { Dialog } from "./Dialog";
import { ErrorText } from "./ErrorText";
import { JoiningView, useJoin } from "./joins";
import { RoomPreviewCard } from "./RoomPreview";
import { TextInput } from "./TextInput";

/**
 * The question before a room that a link leads to is joined: what the room is, as far as the
 * server can tell, and the way in. A room that lets in only those who ask is asked, with why if
 * the user says. As Android's (MainActivity.kt) and iOS's `LinkJoining`.
 */
export function LinkJoining({
  client,
  address,
  onClose,
  onJoined,
}: {
  client: Client;
  address: string;
  onClose: () => void;
  onJoined: (roomId: string) => void;
}) {
  const suspended = useSuspended();
  const [problem, setProblem] = useState<string>();
  // Whether the room lets in only those who ask; and why the user asks.
  const [asking, setAsking] = useState(false);
  const [reason, setReason] = useState("");
  const { joining, join } = useJoin({ onJoined, onFailed: setProblem });
  return (
    <Dialog title={t("Join this room?")} onClose={onClose}>
      {/* What the room is, before it is joined, as far as the server can tell. */}
      <RoomPreviewCard
        client={client}
        address={address}
        otherwise={<p>{tx("The link leads to {address}, a room you are not in.", { address: <strong>{address}</strong> })}</p>}
        onSeen={(preview) => setAsking(preview?.access === "asking")}
      />
      {asking && !joining && <TextInput label={t("Why you ask (optional)")} value={reason} onChange={setReason} />}
      {/* (Suspended: that, in place of the refusal itself, which says the same.) */}
      {suspended ? <ErrorText text={suspendedWords()} /> : problem && <ErrorText text={problem} assertive />}
      {joining && <JoiningView joining={joining} />}
      {/* A dialog's answers: text, the way out first and the answer last, at its end. (Closing
          does not cancel a join, so it is not called that.) */}
      <span className="dialog-actions">
        <Button kind="text" onClick={onClose}>
          {joining ? t("Close") : t("Cancel")}
        </Button>
        <Button
          kind="text"
          disabled={joining !== undefined || suspended}
          onClick={() => {
            setProblem(undefined);
            // A room that lets in only those who ask is asked; it opens as asked for.
            join(address, () => (asking ? client.knock(address, reason.trim() || undefined) : client.join(address)));
          }}
        >
          {asking ? t("Ask to join") : t("Join")}
        </Button>
      </span>
    </Dialog>
  );
}
