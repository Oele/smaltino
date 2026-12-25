import { createContext, useEffect, useMemo, useRef, useState } from "react";
import type { Client, RoomList, RoomListFilter, RoomSummary, WatchedRooms } from "./core";

/** The rooms the list shows, for whatever needs to offer one of them: forwarding a message. */
export const KnownRooms = createContext<RoomSummary[]>([]);

/** No filter chosen: every conversation and the invitations. (One list, so that a subscription is not begun anew at each drawing.) */
export const ALL_CONVERSATIONS: RoomListFilter[] = [];
/** Rooms that are no conversation of two. */
export const GROUP_ROOMS: RoomListFilter[] = ["rooms"];

/**
 * The visible subscription and its page control always belong to the same query. `same` says what the `ids` are the rooms of, where
 * that can change what it holds (a list of the user's own): the rooms shown then stay until those it holds now are there.
 */
export function useScopedRooms(client: Client, enabled: boolean, filters: RoomListFilter[], ids?: string[], query = "", same?: number) {
  const request = useMemo(() => enabled ? { client, filters, ids, query, same } : undefined, [client, enabled, filters, ids, query, same]);
  const watch = useRef<WatchedRooms>(undefined);
  const [result, setResult] = useState<{ request: typeof request; list: RoomList }>();
  useEffect(() => {
    if (!request) return;
    const subscription = request.client.watchRooms((list) => setResult({ request, list }), request.filters, request.ids, request.query);
    watch.current = subscription;
    return () => {
      watch.current = undefined;
      subscription.stop();
    };
  }, [client, request]);
  const was = result?.request;
  const holds = was === request || (was && request && same !== undefined && was.same === same && was.client === client && was.filters === filters && was.query === query);
  return { watch, list: holds ? result?.list : undefined };
}
