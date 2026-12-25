import { useEffect, useState } from "react";
import { Button } from "./Button";
import type { Client, LeavingRoom, SpaceDeparture, SpaceLeaving } from "./core";
import { Dialog } from "./Dialog";
import { ErrorText, errorWords } from "./ErrorText";
import { t } from "./i18n";
import { ListRow } from "./ListRow";
import { LoadingInline } from "./Loading";
import { SectionHeader } from "./SectionHeader";

// Leaving a space, and with it those of its rooms the user ticks; as Android's
// ui/LeaveSpace.kt and iOS's LeaveSpace.swift. Nothing is ticked beforehand, and nothing is
// left before the last question, which says what cannot be undone: which rooms take an
// invitation to come back to, and which nobody can run any more.

/**
 * How long the last question stands there before it can be answered, in milliseconds: its
 * "Leave" can come where "Next" was, and the second press of a double one is no answer.
 */
const SETTLED = 500;

/** What it costs to leave a room, with the other rooms that are left too. */
export interface Costs {
  /** Nobody else is in it: there is no way back. */
  gone: boolean;
  /** An invitation is the only way back. */
  invited: boolean;
  /** Others stay behind with nobody who can run it. */
  onlyAdmin: boolean;
}

/**
 * What it costs to leave `room` along with the rooms and spaces `chosen`: one that lets in the
 * members of a space inside the space takes an invitation too, once that space is left as well.
 */
export function costsOf(room: LeavingRoom, chosen: ReadonlySet<string>): Costs {
  const shut = room.through.length > 0 && room.through.every((id) => chosen.has(id));
  return {
    gone: room.way_back === "gone",
    invited: room.way_back === "invited" || (room.way_back === "open" && shut),
    onlyAdmin: room.only_admin,
  };
}

/** What a room is called in this dialog. */
const nameOf = (room: LeavingRoom) => room.name || (room.is_space ? t("Unnamed space") : t("Unnamed room"));

export function LeaveSpace({
  client,
  space,
  onLeft,
  onClose,
}: {
  client: Client;
  space: { id: string; name: string };
  /** Called with what was left, also where that was not all of it. */
  onLeft: (departure: SpaceDeparture) => void;
  onClose: () => void;
}) {
  const [leaving, setLeaving] = useState<SpaceLeaving>();
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  // The last question, once the rooms are ticked.
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  // Why what can be left could not be told, and asking for it again.
  const [failed, setFailed] = useState<string>();
  const [attempt, setAttempt] = useState(0);
  const [stuck, setStuck] = useState<SpaceDeparture>();
  useEffect(() => {
    let current = true;
    setLeaving(undefined);
    setFailed(undefined);
    client.spaceLeaving(space.id).then(
      (told) => {
        if (!current) return;
        setLeaving(told);
        // (What was ticked stays so, as far as it is still there to be left.)
        setChosen((was) => new Set(told.rooms.map((r) => r.id).filter((id) => was.has(id))));
      },
      (e) => current && setFailed(errorWords(e)),
    );
    return () => {
      current = false;
    };
  }, [client, space.id, attempt]);

  const name = space.name || t("Unnamed space");
  const rooms = leaving?.rooms ?? [];
  const ticked = rooms.filter((r) => chosen.has(r.id));
  const tick = (id: string, on: boolean) => {
    const next = new Set(chosen);
    if (on) next.add(id);
    else next.delete(id);
    setChosen(next);
  };
  const again = () => {
    setStuck(undefined);
    setAsking(false);
    setAttempt((n) => n + 1);
  };

  async function leave() {
    if (busy) return;
    setBusy(true);
    setProblem(undefined);
    try {
      const departure = await client.leaveSpace(space.id, ticked.map((r) => r.id));
      onLeft(departure);
      if (departure.space_left) return onClose();
      setStuck(departure);
      setChosen(new Set(departure.not_left.map((r) => r.id)));
    } catch (e) {
      // Nothing was left. What can be left is asked for again: it may have changed.
      setProblem(errorWords(e));
      again();
    }
    setBusy(false);
  }

  const own = leaving && costsOf(leaving.space, chosen);
  const step = stuck ? "stuck" : asking && leaving ? "asking" : "choosing";
  const [settled, setSettled] = useState(false);
  useEffect(() => {
    if (step !== "asking") return;
    const timer = setTimeout(() => setSettled(true), SETTLED);
    return () => {
      clearTimeout(timer);
      setSettled(false);
    };
  }, [step]);
  const title = {
    stuck: t("You are still in {name}", { name }),
    asking: ticked.length === 1 ? t("Leave {name} and 1 room?", { name }) : t("Leave {name} and {n} rooms?", { name, n: ticked.length }),
    choosing: t("Leave {name}?", { name }),
  }[step];
  return (
    <Dialog title={title} page={step} role="alertdialog" busy={busy} onClose={onClose}>
      {stuck ? (
        <>
          {stuck.left.length > 0 && <p>{stuck.left.length === 1 ? t("You left 1 room.") : t("You left {n} rooms.", { n: stuck.left.length })}</p>}
          <p id="not-left">{t("These could not be left:")}</p>
          <ul className="leaving-names" aria-labelledby="not-left">
            {stuck.not_left.map((r) => (
              <li key={r.id}>
                <strong>{r.id === space.id ? name : r.name || t("Unnamed room")}</strong>
                <ErrorText text={r.problem} />
              </li>
            ))}
          </ul>
        </>
      ) : asking && leaving ? (
        <Consequences rooms={[leaving.space, ...ticked]} chosen={chosen} />
      ) : (
        <>
          {problem && <ErrorText text={problem} assertive />}
          {failed ? (
            <ErrorText text={failed} onRetry={again} />
          ) : !leaving || !own ? (
            <LoadingInline words={t("Looking up which of its rooms you are in…")} />
          ) : (
            <>
              {own.gone && <p>{t("Nobody else is in this space: there is no way back.")}</p>}
              {own.invited && <p>{t("You need an invitation to come back to this space.")}</p>}
              {own.onlyAdmin && <p>{t("You are its only admin: nobody can change it once you have left.")}</p>}
              {!leaving.complete && <p>{t("Your server did not say in time what else is in this space, so rooms may be missing here. You stay in those.")}</p>}
              {rooms.length > 0 && <p id="leaving-rooms">{t("You stay in its rooms. Tick those you want to leave as well.")}</p>}
            </>
          )}
          {rooms.length > 0 && (
            <div className="outset" role="group" aria-labelledby="leaving-rooms">
              {rooms.length > 1 && (
                <ListRow
                  headline={t("All of them ({n})", { n: rooms.length })}
                  leading={{ check: { checked: ticked.length === rooms.length, onChange: (on) => setChosen(new Set(on ? rooms.map((r) => r.id) : [])) } }}
                />
              )}
              {rooms.map((r) => (
                <ListRow
                  key={r.id}
                  wrap
                  headline={nameOf(r)}
                  supporting={costWords(r, costsOf(r, chosen))}
                  leading={{ check: { checked: chosen.has(r.id), onChange: (on) => tick(r.id, on) } }}
                  trailing={r.is_space ? { meta: t("Space") } : undefined}
                />
              ))}
            </div>
          )}
        </>
      )}
      {/* The rooms scroll with the whole dialog. While they are chosen the answers stay in sight
          under them; that of the last question comes after all it is about, never over more. */}
      <span className={step === "choosing" && rooms.length > 0 ? "dialog-actions staying" : "dialog-actions"}>
        {stuck ? (
          <>
            <Button kind="text" onClick={onClose}>
              {t("Close")}
            </Button>
            <Button kind="text" onClick={again}>
              {t("Try again")}
            </Button>
          </>
        ) : (
          <>
            {step === "asking" ? (
              <Button kind="text" disabled={busy} onClick={() => setAsking(false)}>
                {t("Back")}
              </Button>
            ) : (
              <Button kind="text" disabled={busy} onClick={onClose}>
                {t("Cancel")}
              </Button>
            )}
            {/* With rooms ticked, a last question first, which names what cannot be undone. */}
            {step === "choosing" && ticked.length > 0 ? (
              <Button
                key="next"
                kind="text"
                onClick={() => {
                  setProblem(undefined);
                  setAsking(true);
                }}
              >
                {t("Next")}
              </Button>
            ) : (
              <Button key="leave" kind="text" danger disabled={busy || !leaving || (step === "asking" && !settled)} onClick={() => void leave()}>
                {busy ? t("Leaving…") : t("Leave")}
              </Button>
            )}
          </>
        )}
      </span>
    </Dialog>
  );
}

/** Under a room's name, what leaving it costs; else how many are in it. */
function costWords(room: LeavingRoom, costs: Costs): string {
  const words = [
    costs.gone && t("Nobody else is in it: there is no way back."),
    costs.invited && t("You need an invitation to come back."),
    costs.onlyAdmin && t("You are its only admin."),
  ].filter(Boolean);
  return words.length > 0 ? words.join(" ") : room.members === 1 ? t("1 person") : t("{n} people", { n: room.members });
}

/** What is about to be left, by what that costs: a room can cost more than one thing. */
function Consequences({ rooms, chosen }: { rooms: LeavingRoom[]; chosen: ReadonlySet<string> }) {
  const all = rooms.map((room) => ({ room, costs: costsOf(room, chosen) }));
  const groups: [string, LeavingRoom[]][] = [
    [t("No way back, as nobody else is in it"), all.filter((r) => r.costs.gone).map((r) => r.room)],
    [t("Only an invitation brings you back"), all.filter((r) => r.costs.invited).map((r) => r.room)],
    [t("Left without an admin, as you are the only one"), all.filter((r) => r.costs.onlyAdmin).map((r) => r.room)],
    [t("You can come back"), all.filter((r) => !r.costs.gone && !r.costs.invited && !r.costs.onlyAdmin).map((r) => r.room)],
  ];
  return (
    <div className="outset">
      {groups
        .filter(([, inIt]) => inIt.length > 0)
        .map(([title, inIt]) => (
          <section key={title}>
            <SectionHeader title={title} count={inIt.length} level={3} />
            <ul className="leaving-names">
              {inIt.map((r) => (
                <li key={r.id}>{nameOf(r)}</li>
              ))}
            </ul>
          </section>
        ))}
    </div>
  );
}
