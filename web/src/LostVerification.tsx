import { t } from "./i18n";
import { useEffect, useState } from "react";
import type { Client, IdentityChange } from "./core";
import { Icon } from "./Icon";

/**
 * Someone whom the user had verified and whose verification no longer holds, as their identity
 * changed since, or the user's own; kept up to date, undefined where there is nothing to say.
 * The notice above the box (RoomView.tsx) says the same, and takes it from there.
 */
export function useLostVerification(client: Client, roomId: string, userId: string | undefined): IdentityChange | undefined {
  const [changed, setChanged] = useState<IdentityChange[]>([]);
  useEffect(() => {
    setChanged([]);
    if (!userId) return;
    return client.onIdentityChanges(roomId, setChanged);
  }, [client, roomId, userId]);
  return changed.find((c) => c.was_verified && c.person.user_id === userId);
}

/** Whether settling it is on its way, what went wrong with that, and `settle`, which goes for both ways to do it. */
export function useSettling() {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  const settle = (done: Promise<void>) => {
    setBusy(true);
    setProblem(undefined);
    done.then(
      () => setBusy(false),
      (e) => {
        setProblem(e instanceof Error ? e.message : String(e));
        setBusy(false);
      },
    );
  };
  return { busy, problem, settle };
}

/** That, in a mark under their name: in the error colours, unless it is the user who has a new identity. */
export function LostMark({ change }: { change: IdentityChange }) {
  return (
    <span className={change.own_is_new ? "mark" : "mark wrong"}>
      <Icon name="unverified" /> {change.own_is_new ? t("No longer verified") : t("Identity changed")}
    </span>
  );
}
