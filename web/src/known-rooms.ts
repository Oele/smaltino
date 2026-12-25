import { createContext, useEffect, useMemo, useRef, useState } from "react";
import type { Client, RoomList, RoomListFilter, RoomSummary, WatchedRooms } from "./core";

/** The rooms the list shows, for whatever needs to offer one of them: forwarding a message. */
export const KnownRooms = createContext<RoomSummary[]>([]);

/** The visible subscription and its page control always belong to the same query. */
export function useScopedRooms(client: Client, enabled: boolean, filter: RoomListFilter, ids?: string[], query = "") {
  const request = useMemo(() => enabled ? { filter, ids, query } : undefined, [enabled, filter, ids, query]);
  const watch = useRef<WatchedRooms>(undefined);
  const [result, setResult] = useState<{ request: typeof request; list: RoomList }>();
  useEffect(() => {
    if (!request) return;
    const subscription = client.watchRooms((list) => setResult({ request, list }), request.filter, request.ids, request.query);
    watch.current = subscription;
    return () => {
      watch.current = undefined;
      subscription.stop();
    };
  }, [client, request]);
  return { watch, list: result && result.request === request ? result.list : undefined };
}
