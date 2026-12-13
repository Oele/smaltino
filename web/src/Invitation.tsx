import { t } from "./i18n";
import { createContext, type ReactNode, useContext, useEffect, useId, useState } from "react";
import { suspendedWords, useSuspended } from "./account";
import { Avatar } from "./Avatar";
import { Button } from "./Button";
import type { Client, RoomList, RoomPreview, RoomSummary } from "./core";
import { ConfirmDialog } from "./Dialog";
import { ErrorText } from "./ErrorText";
import { localpart } from "./format";
import { TextInput } from "./TextInput";
import { ListRow } from "./ListRow";
import { PictureRulesContext } from "./pictures";

// An invitation, answered where it stands: in its row of the list, and in the view a touch on
// that row opens, which shows what the room is first. As Element X has both, and as on Android
// and iOS. The answers are the same in both places: "Decline", "Accept" (the main one, last),
// "Decline and report" and, where it is known who invited, "Decline and ignore". The last
// two ask once more. Reporting the room never implies ignoring its inviter.

/** The name the one who invited goes by, where it is known who did. */
function inviterName(room: RoomSummary): string | undefined {
  return room.inviter ? (room.inviter.display_name ?? localpart(room.inviter.user_id)) : undefined;
}

/**
 * Answering an invitation: what is being done, what went wrong, and doing it. `onAccepted` and
 * `onDeclined` are told once it is done.
 */
function useAnswer(client: Client, room: RoomSummary, onAccepted: () => void, onDeclined: () => void) {
  const [busy, setBusy] = useState<"join" | "decline">();
  const [problem, setProblem] = useState<string>();
  const fail = (e: unknown) => {
    setProblem(e instanceof Error ? e.message : String(e));
    setBusy(undefined);
  };
  return {
    busy,
    problem,
    accept: () => {
      setBusy("join");
      setProblem(undefined);
      client.joinRoom(room.id).then(onAccepted, fail);
    },
    decline: () => {
      setBusy("decline");
      setProblem(undefined);
      client.leaveRoom(room.id).then(onDeclined, fail);
    },
    ignore: () => client.declineAndIgnore(room.id).then(onDeclined),
  };
}

/** Declining and ignoring who sent it, asked once more: in the row and in the view alike. */
function IgnoreDialog({ who, onConfirm, onCancel }: { who: string; onConfirm: () => Promise<unknown>; onCancel: () => void }) {
  return (
    <ConfirmDialog
      title={t("Decline and ignore {name}?", { name: who })}
      text={t("Nothing they write is shown to you any more, in any room, and they cannot invite you again. They are not told.")}
      action={t("Decline and ignore")}
      onConfirm={onConfirm}
      onCancel={onCancel}
    />
  );
}

// The row and the opened invitation can both be on screen. Even if one disappears
// during the request, keep the other from reporting twice. Keep no copy of the reason.
type ReportState = "sending" | "reported";
const Reports = createContext<{
  rooms: ReadonlyMap<string, ReportState>;
  mark: (id: string, state?: ReportState) => void;
}>({ rooms: new Map(), mark: () => {} });

export function InvitationReports({ list, children }: { list?: RoomList; children: ReactNode }) {
  const [rooms, setRooms] = useState<ReadonlyMap<string, ReportState>>(() => new Map());
  useEffect(() => {
    if (!list || !rooms.size) return;
    const remaining = new Map(rooms);
    for (const [id, state] of rooms) {
      if (state === "sending") continue;
      const room = list.rooms.find((r) => r.id === id);
      if (room ? room.membership !== "invited" : !list.has_more) remaining.delete(id);
    }
    if (remaining.size !== rooms.size) setRooms(remaining);
  }, [list, rooms]);
  const mark = (id: string, state?: ReportState) => setRooms((before) => {
    const next = new Map(before);
    if (state) next.set(id, state);
    else next.delete(id);
    return next;
  });
  return <Reports.Provider value={{ rooms, mark }}>{children}</Reports.Provider>;
}

/** Each question owns its reason. Changing rooms or cancelling discards it. */
function ReportInvitation({ client, room, disabled, inList, onDeclined }: {
  client: Client;
  room: RoomSummary;
  disabled: boolean;
  inList?: boolean;
  onDeclined: () => void;
}) {
  const { rooms, mark } = useContext(Reports);
  const [why, setWhy] = useState<string>();
  const sending = rooms.get(room.id) === "sending";
  if (room.membership !== "invited" || room.replaced_by) return null;
  if (rooms.get(room.id) === "reported") {
    return <ErrorText text={t("The room was reported. The invitation may still be open.")} assertive />;
  }
  const name = room.name || t("Unnamed room");
  return (
    <>
      <Button
        kind="text"
        danger
        disabled={disabled || sending}
        aria-label={inList ? t("Decline and report: {name}", { name }) : undefined}
        onClick={() => setWhy("")}
      >
        {t("Decline and report")}
      </Button>
      {why !== undefined && (
        <ConfirmDialog
          title={t("Decline and report {name}?", { name })}
          text={t("It is reported to those who run your server. Nobody in it is told.")}
          action={t("Decline and report")}
          busyAction={t("Declining…")}
          lockWhileBusy
          onConfirm={async () => {
            mark(room.id, "sending");
            try {
              const declined = await client.reportAndDecline(room.id, why.trim());
              setWhy(undefined);
              mark(room.id, declined ? undefined : "reported");
              if (declined) onDeclined();
            } catch (e) {
              mark(room.id);
              throw e;
            }
          }}
          onCancel={() => setWhy(undefined)}
        >
          <TextInput label={t("Reason (optional)")} value={why} onChange={setWhy} limit={300} disabled={sending} />
        </ConfirmDialog>
      )}
    </>
  );
}

/**
 * Each answer under a row names the room to a screen reader. Keep Decline and Accept together
 * at the end, with the longer choices under them where the list is narrow.
 */
export function InvitationAnswers({ client, room, onAccepted, onDeclined }: {
  client: Client;
  room: RoomSummary;
  onAccepted: () => void;
  onDeclined: () => void;
}) {
  const suspended = useSuspended();
  const [ignoring, setIgnoring] = useState(false);
  const answer = useAnswer(client, room, onAccepted, onDeclined);
  const who = inviterName(room);
  const name = room.name || t("Unnamed room");
  return (
    <div className="list-row-under invitation-answers">
      <div className="actions">
        <ReportInvitation key={room.inviter?.user_id} client={client} room={room} disabled={answer.busy !== undefined} onDeclined={onDeclined} inList />
        {who && (
          <Button kind="text" danger disabled={answer.busy !== undefined} aria-label={t("Decline and ignore: {name}", { name })} onClick={() => setIgnoring(true)}>
            {t("Decline and ignore")}
          </Button>
        )}
        <span className="answers">
          <Button kind="text" disabled={answer.busy !== undefined} aria-label={t("Decline: {name}", { name })} onClick={answer.decline}>
            {answer.busy === "decline" ? t("Declining…") : t("Decline")}
          </Button>
          <Button kind="filled" disabled={answer.busy !== undefined || suspended} aria-label={t("Accept: {name}", { name })} onClick={answer.accept}>
            {answer.busy === "join" ? t("Joining…") : t("Accept")}
          </Button>
        </span>
      </div>
      {/* (Suspended: that, in place of the refusal itself, which says the same.) */}
      {suspended ? <ErrorText text={suspendedWords()} /> : answer.problem && <ErrorText text={answer.problem} assertive />}
      {ignoring && who && <IgnoreDialog who={who} onConfirm={answer.ignore} onCancel={() => setIgnoring(false)} />}
    </div>
  );
}

/**
 * An invitation opened: what the room is, as Element X shows it before it is answered (its
 * picture and name, how many are in it and what it is about, as the server's summary of it
 * tells, else as the invitation does), who invited (their picture, name and Matrix ID, which a
 * look-alike name cannot borrow), and the answers. Joined, the room list says so and the
 * conversation takes this view's place; declined, `onDeclined`.
 */
export function Invitation({ client, room, onDeclined }: { client: Client; room: RoomSummary; onDeclined: () => void }) {
  const pictureRules = useContext(PictureRulesContext);
  const suspended = useSuspended();
  const [ignoring, setIgnoring] = useState(false);
  const answer = useAnswer(client, room, () => undefined, onDeclined);
  const heading = useId();
  // What the server's summary tells of the room: asked once, and nothing said where it cannot.
  const [seen, setSeen] = useState<RoomPreview | "unknown">();
  useEffect(() => {
    let current = true;
    setSeen(undefined);
    client.roomPreview(room.id).then(
      (preview) => current && setSeen(preview),
      () => current && setSeen("unknown"),
    );
    return () => {
      current = false;
    };
  }, [client, room.id]);
  const name = room.name || t("Unnamed room");
  const told = seen === "unknown" ? undefined : seen;
  const members = told?.members || room.member_count;
  const topic = told?.topic ?? room.topic;
  // (The line of how many are in it is kept while the summary is asked, so that the answers
  // under it do not move as it comes.)
  const counting = !room.is_direct && (members > 0 || seen === undefined);
  const who = inviterName(room);
  // (Pictures on an invitation only as the user wants them: pictures.ts.)
  const pictures = pictureRules.invite_pictures;
  return (
    <div className="invitation">
      <div className="room-seen" role="group" aria-label={name}>
        <Avatar client={client} id={room.id} url={pictures ? room.avatar_url : null} name={name} />
        <h2>{name}</h2>
        {counting && <p className="muted small">{members === 0 ? "\u00a0" : members === 1 ? t("1 person") : t("{n} people", { n: members })}</p>}
        {topic && <p className="room-seen-topic">{topic}</p>}
      </div>
      {room.inviter && who ? (
        <section className="invited-by" aria-labelledby={heading}>
          <h3 id={heading}>{t("Invited by")}</h3>
          <ListRow
            headline={who}
            supporting={room.inviter.user_id}
            leading={{ avatar: { client, id: room.inviter.user_id, url: pictures ? room.inviter.avatar_url : null, name: who } }}
          />
        </section>
      ) : (
        <p>{room.is_direct ? t("You are invited to talk.") : t("You are invited to {room}.", { room: room.name || t("this room") })}</p>
      )}
      {/* (Suspended: that, in place of the refusal itself, which says the same.) */}
      {suspended ? <ErrorText text={suspendedWords()} /> : answer.problem && <ErrorText text={answer.problem} assertive />}
      {/* An invitation is a question, answered "Decline" or "Accept", as on Android and iOS:
          the way out first and the main answer last, as a dialog's answers are. */}
      <span className="actions">
        <Button kind="text" disabled={answer.busy !== undefined} onClick={answer.decline}>
          {answer.busy === "decline" ? t("Declining…") : t("Decline")}
        </Button>
        <Button kind="filled" disabled={answer.busy !== undefined || suspended} onClick={answer.accept}>
          {answer.busy === "join" ? t("Joining…") : t("Accept")}
        </Button>
      </span>
      <div className="actions">
        {who && (
          <Button kind="text" danger disabled={answer.busy !== undefined} onClick={() => setIgnoring(true)}>
            {t("Decline and ignore")}
          </Button>
        )}
        <ReportInvitation key={room.inviter?.user_id} client={client} room={room} disabled={answer.busy !== undefined} onDeclined={onDeclined} />
      </div>
      {ignoring && who && <IgnoreDialog who={who} onConfirm={answer.ignore} onCancel={() => setIgnoring(false)} />}
    </div>
  );
}
