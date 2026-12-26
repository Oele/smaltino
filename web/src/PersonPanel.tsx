import { t } from "./i18n";
import { useContext, useEffect, useLayoutEffect, useRef, useState } from "react";
import { LEAVING_ACCOUNT, useSuspended } from "./account";
import { CallsContext } from "./CallBar";
import { HeadAction } from "./RoomDetails";
import { OwnPicture } from "./OwnPicture";
import type { Client, Person, RoomDetails, RoomSummary, Standing, Role } from "./core";
import { localpart } from "./format";
import { Icon, IconButton } from "./Icon";
import { ConfirmDialog } from "./Dialog";
import { ListRow } from "./ListRow";
import { presenceLine, statusLine, usePresence, useStatus } from "./presence";
import type { PersonAsk } from "./PersonMenu";
import { PersonShared, usePersonShare } from "./personShare";
import { ErrorText } from "./ErrorText";
import { LostMark, useLostVerification } from "./LostVerification";
import { LoadingInline } from "./Loading";
import { TextInput } from "./TextInput";
import { Segmented } from "./Choices";
import { inOrder } from "./sendOrder";

const ROLES = { creator: t("Creator"), admin: t("Admin"), moderator: t("Moderator"), member: undefined };

/**
 * Someone looked at closely, in a panel beside the conversation, as in Element: who they
 * are, what they are in this room, and what can be done about them from here. Talking to
 * them and verifying them are buttons; the rest are rows with the drawings of their menu
 * (PersonMenu.tsx), as on Android, taking them out, banning them and reporting them in the
 * error colour. Of someone in a space (`space`) it is a page of that space's dialog
 * (SpaceInfo.tsx), which has the way to close it, and it speaks of the space.
 */
export function PersonPanel({
  client,
  room,
  userId,
  space = false,
  ask,
  onClose,
  onOpenRoom,
}: {
  client: Client;
  room: Pick<RoomSummary, "id" | "is_direct">;
  userId: string;
  space?: boolean;
  /**
   * What is asked about them as the panel opens, from their menu in the conversation
   * (PersonMenu.tsx): a new object every time it is asked for.
   */
  ask?: { what: PersonAsk };
  onClose?: () => void;
  /** Called with the direct conversation for a message or call. */
  onOpenRoom: (roomId: string) => void;
}) {
  // As a member of this room, if they are one; the room's details know that best.
  const [details, setDetails] = useState<RoomDetails>();
  useEffect(() => client.onRoomDetails(room.id, setDetails), [client, room.id]);
  const member = details?.members.find((m) => m.user_id === userId);
  const lost = useLostVerification(client, room.id, userId);
  const presence = presenceLine(usePresence(client, userId));
  const status = statusLine(useStatus(client, userId));

  // Otherwise as the server knows them: someone named in a message need not be here.
  const [found, setFound] = useState<Person | "nobody">();
  useEffect(() => {
    setFound(undefined);
    if (member) return;
    let current = true;
    client.findPerson(userId).then(
      (person) => current && setFound(person ?? "nobody"),
      () => current && setFound("nobody"),
    );
    return () => {
      current = false;
    };
  }, [client, userId, member === undefined]);

  // How they stand to the room, in it or not: someone who left can still be banned, and
  // a ban lifted. Asked again when the room's details change, which is when this does.
  const [standing, setStanding] = useState<Standing>();
  useEffect(() => setStanding(undefined), [client, room.id, userId]);
  // A ban of someone who had left changes nothing in the room's details, and reaches
  // this device a little after the server took it: then it is asked for a few times.
  const [awaited, setAwaited] = useState(0);
  // Asked again after ignoring or no longer ignoring them: an answer asked for before is
  // dropped, as it may come in after the change and still say the opposite.
  const [changed, setChanged] = useState(0);
  // After an invitation is declined, this panel can open before its sender is ignored.
  useEffect(() => client.onIgnoreChange(() => setChanged((n) => n + 1)), [client]);
  const known = useRef(standing);
  known.current = standing;
  useEffect(() => {
    let current = true;
    let tries = awaited > 0 ? 20 : 0;
    const before = known.current?.membership;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const ask = () =>
      client.standing(room.id, userId).then(
        (now) => {
          if (!current) return;
          setStanding(now);
          if (now.membership === before && tries-- > 0) timer = setTimeout(ask, 300);
        },
        () => {},
      );
    ask();
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [client, room.id, userId, details, awaited, changed]);

  const [busy, setBusy] = useState<"message" | "verify" | "unban" | "ignore" | "role" | "slap" | "call">();
  // Whether the user may give roles in this room.
  const [mayGiveRoles, setMayGiveRoles] = useState(false);
  useEffect(() => {
    let current = true;
    client.roomSettings(room.id).then(
      (settings) => current && setMayGiveRoles(settings.may_set_levels),
      () => undefined,
    );
    return () => {
      current = false;
    };
  }, [client, room.id]);
  const [asking, setAsking] = useState<"remove" | "ban">();
  const [reason, setReason] = useState("");
  const [reporting, setReporting] = useState(false);
  const [why, setWhy] = useState("");
  const [said, setSaid] = useState<string>();
  const [problem, setProblem] = useState<string>();
  useEffect(() => {
    setBusy(undefined);
    setAsking(undefined);
    setReason("");
    setProblem(undefined);
  }, [userId]);
  // (After the above, which a new person begins with.)
  useEffect(() => {
    if (ask?.what === "report") setReporting(true);
    else if (ask) setAsking(ask.what);
  }, [ask]);
  const attempt = (what: typeof busy, action: Promise<unknown>) => {
    setBusy(what);
    setProblem(undefined);
    action.catch((e) => setProblem(e instanceof Error ? e.message : String(e))).finally(() => setBusy(undefined));
  };

  // Someone who left may be known to the room only: as they were when last seen there.
  const person = member ?? (found === "nobody" || !found ? standing : { ...found, display_name: found.display_name ?? standing?.display_name, avatar_url: found.avatar_url ?? standing?.avatar_url });
  const name = person?.display_name ?? localpart(userId);
  const banned = standing?.membership === "banned";
  const isOwn = userId === client.userId;
  const isInvited = member?.membership === "invited";
  const calls = useContext(CallsContext);
  const suspended = useSuspended();
  const sharing = usePersonShare(client, userId);
  const canCall = !isOwn && !suspended && (!calls.state || calls.state.over) && !asking && !reporting;
  // Asked first where there is no conversation to call them in: whether to make one, by video or not.
  const [newCall, setNewCall] = useState<{ video: boolean }>();
  useEffect(() => setNewCall(undefined), [client, userId]);
  const pending = useRef<(() => void) | undefined>(undefined);
  // Closing this panel, or looking at someone else or from another account, begins no call
  // after it, also where the server is still making the conversation.
  useLayoutEffect(() => {
    const cancel = () => pending.current?.();
    window.addEventListener(LEAVING_ACCOUNT, cancel);
    window.addEventListener("pagehide", cancel);
    return () => {
      window.removeEventListener(LEAVING_ACCOUNT, cancel);
      window.removeEventListener("pagehide", cancel);
      cancel();
    };
  }, [client, room.id, userId, canCall]);
  function callPerson(video: boolean, make = false) {
    if (!canCall || busy || pending.current) return;
    setBusy("call");
    setProblem(undefined);
    let watch: ReturnType<Client["watchRooms"]> | undefined;
    const finish = () => {
      pending.current = undefined;
      clearTimeout(timer);
      watch?.stop();
      setBusy(undefined);
    };
    pending.current = finish;
    const timer = setTimeout(() => {
      finish();
      setProblem(t("The conversation could not be opened. Try again."));
    }, 30_000);
    // In the conversation with just them, wherever they are looked at: it is asked for by
    // itself, as it may have been made just now, or be far down the list.
    client.directCallRoom(userId, make).then((id) => {
      if (pending.current !== finish) return;
      if (id === undefined) {
        finish();
        setNewCall({ video });
        return;
      }
      watch = client.watchRooms(({ rooms }) => {
        if (pending.current !== finish) return;
        // (It may be there before the word that it is the conversation with them.)
        const target = rooms.find((r) => r.id === id && r.membership === "joined" && r.call_partner === userId);
        if (!target) return;
        finish();
        if (calls.join(target, { userId, name, video })) {
          onClose?.();
          onOpenRoom(id);
        }
      }, ["all"], [id]);
    }).catch((e) => {
      if (pending.current !== finish) return;
      finish();
      setProblem(e instanceof Error ? e.message : String(e));
    });
  }
  // In a few words on one line, as on Android: "You · Admin".
  const marks = [isOwn ? t("You") : undefined, member && ROLES[member.role], isInvited ? t("Invited") : undefined].filter(Boolean);
  const removal = isInvited ? t("Take back invitation") : space ? t("Remove from space") : t("Remove from room");
  const Frame = space ? "section" : "aside";
  return (
    <Frame className={space ? "person-page" : "side person"} aria-label={t("About {name}", { name })}>
      {onClose && <IconButton icon="close" label={t("Close")} className="side-close" onClick={onClose} />}
      <OwnPicture client={client} id={userId} url={person?.avatar_url} name={name} />
      <h3>{name}</h3>
      <p className="muted small person-id">{userId}</p>
      {status && <p className="person-status">{status}</p>}
      {presence && <p className="small person-presence">{presence}</p>}
      {marks.length > 0 && <p className="person-marks">{marks.join(" · ")}</p>}
      {/* Verified, or no longer, in the mark that the info of a conversation of two has for it. */}
      {(member?.verified || lost) && (
        <p className="room-info-marks">
          {member?.verified ? (
            <span className="mark good">
              <Icon name="verified" /> {t("Verified")}
            </span>
          ) : (
            lost && <LostMark change={lost} />
          )}
        </p>
      )}
      {details && !member && (
        !banned && found === undefined ? (
          <LoadingInline words={t("Looking them up…")} />
        ) : (
          <p className="muted small">{notHere(space, banned, standing?.reason)}</p>
        )
      )}
      {problem && <ErrorText text={problem} assertive />}
      {/* Their role, for those who may give roles: not one's own, and not the creator's. */}
      {member && !isOwn && !isInvited && member.role !== "creator" && mayGiveRoles && (
        // One of three short words that applies at once: segmented, as on iOS (and Android).
        <Segmented
          className="person-role"
          label={t("Role")}
          value={member.role}
          options={
            [
              ["member", t("Member")],
              ["moderator", t("Moderator")],
              ["admin", t("Admin")],
            ] as [Role, string][]
          }
          disabled={busy !== undefined}
          onChange={(role) => attempt("role", client.setRole(room.id, userId, role))}
        />
      )}
      <div className="person-actions">
        {(sharing || (!isOwn && !suspended)) && (
          <div className="room-info-actions">
            {!isOwn && !suspended && (
              <>
                <HeadAction icon="phone" label={t("Voice call")} disabled={!canCall || !!busy} onClick={() => callPerson(false)} />
                <HeadAction icon="call" label={t("Video call")} disabled={!canCall || !!busy} onClick={() => callPerson(true)} />
              </>
            )}
            {sharing && <HeadAction icon={sharing.icon} label={sharing.label} disabled={sharing.status === "busy"} onClick={sharing.share} />}
          </div>
        )}
        <PersonShared status={sharing?.status} />
        {busy === "call" && <LoadingInline words={t("Opening…")} />}
        {/* In a conversation between two, this is that conversation already. */}
        {!isOwn && !room.is_direct && (
          <button className="filled" disabled={busy !== undefined} onClick={() => attempt("message", client.startDirectChat(userId).then(onOpenRoom))}>
            {busy === "message" ? t("Opening…") : t("Message")}
          </button>
        )}
        {/* Someone whose keys are known and who has not been verified yet. What follows is in a dialog of its own. */}
        {member?.verified === false && !isOwn && !isInvited && (
          <button className="outlined" disabled={busy !== undefined} onClick={() => attempt("verify", client.requestVerificationOfPerson(userId))}>
            {busy === "verify" ? t("Asking…") : lost ? t("Verify again") : t("Verify")}
          </button>
        )}
      </div>
      {/* (Reaching over the panel's padding, as the room's lists do.) */}
      <div className="person-rows outset">
        {/* The trout, for someone who is in this room to feel it. */}
        {!space && !isOwn && member && !isInvited && (
          <ListRow headline={t("Slap")} leading={{ icon: "react" }} disabled={busy !== undefined} onClick={() => attempt("slap", inOrder(room.id, () => client.slap(room.id, userId)))} />
        )}
        {member?.removable && <ListRow headline={removal} leading={{ icon: "leave" }} danger onClick={() => setAsking("remove")} />}
        {/* Also for someone who has left: banned, they cannot come back. */}
        {standing?.can_ban && <ListRow headline={space ? t("Ban from space") : t("Ban from room")} leading={{ icon: "lock" }} danger onClick={() => setAsking("ban")} />}
        {standing?.can_unban && (
          <ListRow
            headline={busy === "unban" ? t("Lifting the ban…") : t("Unban")}
            leading={{ icon: "lock" }}
            disabled={busy !== undefined}
            onClick={() => attempt("unban", client.unbanMember(room.id, userId).then(() => setAwaited((n) => n + 1)))}
          />
        )}
        {/* Nothing they write is shown any more, in any room; they are not told. */}
        {!isOwn && standing && (
          <ListRow
            headline={standing.ignored ? t("Stop ignoring") : t("Ignore")}
            leading={{ icon: "minus" }}
            disabled={busy !== undefined}
            onClick={() =>
              attempt(
                "ignore",
                client.setIgnored(userId, !standing.ignored).then(() => {
                  setStanding({ ...standing, ignored: !standing.ignored });
                }),
              )
            }
          />
        )}
        {/* To those who run the server, with why, as Element has it; they are not told. */}
        {!isOwn && <ListRow headline={t("Report")} leading={{ icon: "report" }} danger disabled={busy !== undefined} onClick={() => setReporting(true)} />}
      </div>
      {said && (
        <p className="muted small" role="status">
          {said}
        </p>
      )}
      {reporting && (
        <ConfirmDialog
          title={t("Report {name}?", { name })}
          text={t("They are reported to those who run your server. They are not told.")}
          action={t("Report")}
          onConfirm={async () => {
            const taken = await client.reportPerson(userId, why);
            setReporting(false);
            setWhy("");
            // A server older than Matrix 1.14 takes no reports of people: one of their messages then.
            setSaid(taken ? t("Reported.") : t("Your server does not take reports of people. Report one of their messages instead."));
          }}
          onCancel={() => setReporting(false)}
        >
          <TextInput label={t("Reason (optional)")} value={why} onChange={setWhy} limit={300} />
        </ConfirmDialog>
      )}
      {/* Before a conversation is made, and they are invited to it, for a call: what comes of it. */}
      {newCall && (
        <ConfirmDialog
          title={t("Call {name}?", { name })}
          text={t("You have no encrypted conversation with {name} yet. One is made, and {name} is invited to it. They can answer once they have accepted the invitation.", { name })}
          action={t("Invite and call")}
          danger={false}
          onConfirm={async () => {
            setNewCall(undefined);
            callPerson(newCall.video, true);
          }}
          onCancel={() => setNewCall(undefined)}
        />
      )}
      {/* Taking them out and banning them, asked first in a dialog, as on Android and iOS
          (the question stood in the panel, its red answer filled and first). */}
      {asking === "ban" && (
        <ConfirmDialog
          title={space ? t("Ban from space: {name}?", { name }) : t("Ban from room: {name}?", { name })}
          action={t("Ban")}
          busyAction={t("Banning…")}
          onConfirm={() =>
            client.banMember(room.id, userId, reason.trim() || undefined).then(() => {
              setAsking(undefined);
              setReason("");
              setAwaited((n) => n + 1);
            })
          }
          onCancel={() => setAsking(undefined)}
        >
          <TextInput label={t("Reason (optional)")} value={reason} onChange={setReason} limit={200} autoFocus />
        </ConfirmDialog>
      )}
      {asking === "remove" && (
        <ConfirmDialog
          title={`${removal}: ${name}?`}
          action={isInvited ? t("Take back") : t("Remove")}
          busyAction={t("Removing…")}
          onConfirm={() => client.removeMember(room.id, userId).then(() => setAsking(undefined))}
          onCancel={() => setAsking(undefined)}
        />
      )}
    </Frame>
  );
}

/** What is said of someone who is not in the room, or the space. */
function notHere(space: boolean, banned: boolean, reason?: string | null): string {
  if (!banned) return space ? t("Not in this space.") : t("Not in this room.");
  if (reason) return space ? t("Banned from this space. Reason: {reason}", { reason }) : t("Banned from this room. Reason: {reason}", { reason });
  return space ? t("Banned from this space.") : t("Banned from this room.");
}
