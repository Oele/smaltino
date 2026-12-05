import { createContext, useContext } from "react";
import type { PictureRules } from "./core";
import { KnownRooms } from "./known-rooms";

// Hiding pictures from strangers, as the account keeps it (MSC4278, as Element X lets one):
// whether pictures and videos in conversations show by themselves, and whether invitations
// show pictures. Known to every screen; kept up to date by the chat (Chat.tsx).

/** Nothing kept: everything shown. */
export const SHOW_EVERYTHING: PictureRules = { media: "always", invite_pictures: true };

export const PictureRulesContext = createContext<PictureRules>(SHOW_EVERYTHING);

/**
 * Whether a picture or video in the room `roomId` waits to be asked for: not one's own,
 * which is always shown; others' as the rules say ("private rooms" are those not anyone may
 * join; a room not known yet is taken to be public).
 */
export function useMediaHidden(roomId: string | undefined, own: boolean): boolean {
  const rules = useContext(PictureRulesContext);
  const isPublic = useContext(KnownRooms).find((room) => room.id === roomId)?.is_public ?? true;
  if (own) return false;
  return rules.media === "never" || (rules.media === "private_rooms" && isPublic);
}
