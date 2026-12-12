import { t } from "./i18n";
import { useEffect, useRef, useState } from "react";
import type { Client, JoinRequest, RoomSummary } from "./core";
import { Dialog } from "./Dialog";
import { localpart } from "./format";
import { ListRow } from "./ListRow";
import { Unfold } from "./Unfold";
import { Banner } from "./Banner";
import { useListMotion } from "./motion";
import { EmptyState } from "./EmptyState";
import { ErrorText } from "./ErrorText";
import { TextInput } from "./TextInput";

// Knocking: asking to join a room whose rule is that anyone may ask and someone in it lets
// them in; and, in such a room, letting in or refusing who asked. As on Android.

/** In place of a room the user asked to join: what happens next, and the way to withdraw. */
export function AskedToJoin({ client, room, onWithdrawn }: { client: Client; room: RoomSummary; onWithdrawn: () => void }) {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  return (
    <div className="invitation asked">
      <p>{t("You asked to join {room}.", { room: room.name || t("this room") })}</p>
      <p className="muted small">{t("Someone in it will let you in, or not. You will see it here.")}</p>
      {problem && <ErrorText text={problem} assertive />}
      <span className="actions">
        <button
          className="link"
          disabled={busy}
          onClick={() => {
            setBusy(true);
            client.leaveRoom(room.id).then(onWithdrawn, (e) => {
              setProblem(e instanceof Error ? e.message : String(e));
              setBusy(false);
            });
          }}
        >
          {busy ? t("Withdrawing…") : t("Withdraw request")}
        </button>
      </span>
    </div>
  );
}

/**
 * Over a conversation, for those who may invite: how many ask to join, leading to the list
 * of them, each with why they ask, to let in or refuse (with why, if wanted).
 */
export function JoinRequests({ client, roomId }: { client: Client; roomId: string }) {
  const [requests, setRequests] = useState<JoinRequest[]>([]);
  const [mayInvite, setMayInvite] = useState(false);
  const [open, setOpen] = useState(false);
  useEffect(() => {
    setRequests([]);
    return client.onJoinRequests(roomId, setRequests);
  }, [client, roomId]);
  useEffect(() => client.onRoomDetails(roomId, (details) => setMayInvite(details.can_invite)), [client, roomId]);
  useEffect(() => {
    if (requests.length === 0) setOpen(false);
  }, [requests.length]);
  const asking = mayInvite && requests.length > 0;
  return (
    <>
      <Unfold>
        {asking && (
          <Banner
            tone="info"
            text={requests.length === 1 ? t("1 person asks to join") : t("{n} people ask to join", { n: requests.length })}
            icon="people"
            className="join-requests-bar"
            actions={[{ label: t("View"), main: true, onClick: () => setOpen(true) }]}
          />
        )}
      </Unfold>
      {asking && open && <JoinRequestsDialog client={client} roomId={roomId} requests={requests} onClose={() => setOpen(false)} />}
    </>
  );
}

/**
 * Who asks to join, each with why, to let in or refuse: from the bar over the conversation,
 * which closes it as the last is answered; and from the room's info, which keeps it open
 * (`keptWhenEmpty`) and says when nobody asks.
 */
export function JoinRequestsDialog({
  client,
  roomId,
  requests,
  keptWhenEmpty,
  onClose,
}: {
  client: Client;
  roomId: string;
  requests: JoinRequest[];
  keptWhenEmpty?: boolean;
  onClose: () => void;
}) {
  const [busy, setBusy] = useState<string>();
  const [refusing, setRefusing] = useState<string>();
  const [why, setWhy] = useState("");
  const [problem, setProblem] = useState<string>();
  // One let in or refused goes, and those under it move up to their places (motion.ts).
  const listed = useRef<HTMLUListElement>(null);
  useListMotion(listed);
  const answer = (userId: string, letIn: boolean, reason?: string) => {
    setBusy(userId);
    setProblem(undefined);
    client
      .answerJoinRequest(roomId, userId, letIn, reason)
      .then(() => setRefusing(undefined))
      .catch((e) => setProblem(e instanceof Error ? e.message : String(e)))
      .finally(() => setBusy(undefined));
  };
  return (
    <Dialog title={t("Asking to join")} onClose={onClose}>
      {keptWhenEmpty && requests.length === 0 && <EmptyState text={t("Nobody is asking to join right now.")} />}
      {/* Each who asks a row of two lines; why they ask, and the answers, under it in line
          with its words. */}
      <ul className="join-requests outset" aria-label={t("Asking to join")} ref={listed}>
        {requests.map((request) => {
          const name = request.display_name ?? localpart(request.user_id);
          return (
            <li key={request.user_id} data-flip={request.user_id}>
              <ListRow headline={name} supporting={request.user_id} leading={{ avatar: { client, id: request.user_id, url: request.avatar_url, name } }} />
              <div className="list-row-under">
                {request.reason && <span className="join-reason">“{request.reason}”</span>}
                {refusing === request.user_id ? (
                  <form
                    className="refusing"
                    onSubmit={(e) => {
                      e.preventDefault();
                      answer(request.user_id, false, why);
                    }}
                  >
                    <TextInput label={t("Why (optional)")} value={why} onChange={setWhy} autoFocus />
                    <span className="actions">
                      <button type="button" className="link" onClick={() => setRefusing(undefined)}>
                        {t("Cancel")}
                      </button>
                      <button type="submit" className="link danger" disabled={busy !== undefined}>
                        {t("Refuse")}
                      </button>
                    </span>
                  </form>
                ) : (
                  <span className="actions">
                    <button
                      type="button"
                      className="link danger"
                      disabled={busy !== undefined}
                      aria-label={t("Refuse {name}", { name })}
                      onClick={() => {
                        setWhy("");
                        setRefusing(request.user_id);
                      }}
                    >
                      {t("Refuse")}
                    </button>
                    <button className="filled" type="button" disabled={busy !== undefined} aria-label={t("Let {name} in", { name })} onClick={() => answer(request.user_id, true)}>
                      {t("Let in")}
                    </button>
                  </span>
                )}
              </div>
            </li>
          );
        })}
      </ul>
      {problem && <ErrorText text={problem} assertive />}
    </Dialog>
  );
}
