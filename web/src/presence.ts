import { useEffect, useState } from "react";
import type { Client, Presence, Status } from "./core";
import { recency } from "./format";
import { t } from "./i18n";

// Whether someone is online, and when they were last active: asked of the server when it is
// shown, and again every minute while it is (sliding sync does not bring it).

/** How present someone is: undefined until known, null where their server will not say. */
export function usePresence(client: Client, userId: string | undefined): Presence | null | undefined {
  const [presence, setPresence] = useState<Presence | null>();
  useEffect(() => {
    setPresence(undefined);
    if (!userId || userId === client.userId) return;
    let current = true;
    const ask = () =>
      client.presenceOf(userId).then(
        (now) => current && setPresence(now),
        () => current && setPresence(null),
      );
    void ask();
    const every = window.setInterval(() => void ask(), 60_000);
    return () => {
      current = false;
      window.clearInterval(every);
    };
  }, [client, userId]);
  return presence;
}

/** Someone's presence in a few words; undefined where there is nothing to say. */
export function presenceLine(presence: Presence | null | undefined, now = Date.now()): string | undefined {
  if (!presence) return undefined;
  if (presence.state === "online") return t("Online");
  if (presence.state === "away") return t("Away");
  return presence.last_active_ago == null ? undefined : t("Last seen {when}", { when: recency(now - presence.last_active_ago) });
}

/**
 * Someone's status (their own emoji and words, MSC4426): undefined until known, null where
 * they have none. Asked again when sync says their profile changed (where the server says
 * so), and every minute while shown (where it does not). (The core asks the server for a
 * status that was not there once, until their profile changes, or for ten minutes where
 * the server does not say so: `status.rs`.)
 */
export function useStatus(client: Client, userId: string | undefined): Status | null | undefined {
  const [status, setStatus] = useState<Status | null>();
  useEffect(() => {
    setStatus(undefined);
    if (!userId) return;
    let current = true;
    const ask = () =>
      client.statusOf(userId).then(
        (now) => current && setStatus(now),
        () => current && setStatus(null),
      );
    void ask();
    const every = window.setInterval(() => void ask(), 60_000);
    const stop = client.onProfileChanges((users) => {
      if (users.includes(userId)) void ask();
    });
    return () => {
      current = false;
      window.clearInterval(every);
      stop();
    };
  }, [client, userId]);
  return status;
}

/** A status on one line: its emoji, then its words. */
export function statusLine(status: Status | null | undefined): string | undefined {
  if (!status) return undefined;
  return [status.emoji, status.text].filter(Boolean).join(" ") || undefined;
}
