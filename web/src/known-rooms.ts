import { createContext, useEffect, useMemo, useRef, useState } from "react";
import type { Client, RoomList, RoomListFilter, RoomSummary, WatchedRooms } from "./core";

/** The rooms the list shows, for whatever needs to offer one of them: forwarding a message. */
export const KnownRooms = createContext<RoomSummary[]>([]);

/** No filter chosen: every conversation and the invitations. (One list, so that a subscription is not begun anew at each drawing.) */
export const ALL_CONVERSATIONS: RoomListFilter[] = [];
/** Rooms that are no conversation of two. */
export const GROUP_ROOMS: RoomListFilter[] = ["rooms"];

/** The visible subscription and its page control always belong to the same query. */
export function useScopedRooms(client: Client, enabled: boolean, filters: RoomListFilter[], ids?: string[], query = "") {
  const request = useMemo(() => enabled ? { client, filters, ids, query } : undefined, [client, enabled, filters, ids, query]);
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
  return { watch, list: result && result.request === request ? result.list : undefined };
}
