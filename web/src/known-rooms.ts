import { createContext } from "react";
import type { RoomSummary } from "./core";

/** The rooms the list shows, for whatever needs to offer one of them: forwarding a message. */
export const KnownRooms = createContext<RoomSummary[]>([]);
