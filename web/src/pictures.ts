import { createContext, createElement, type ReactNode, useCallback, useContext, useMemo, useState } from "react";
import type { PictureRules, TimelineItem } from "./core";
import { KnownRooms } from "./known-rooms";

// Hiding pictures from strangers, as the account keeps it (MSC4278, as Element X lets one):
// whether pictures and videos in conversations show by themselves, and whether invitations
// show pictures. Known to every screen; kept up to date by the chat (Chat.tsx).

/** Nothing kept: pictures shown by themselves in private rooms only, as the core has it (pictures.rs). */
export const NOTHING_CHOSEN: PictureRules = { media: "private_rooms", invite_pictures: true, media_chosen: false };

/**
 * Until the account's rules are known: as nothing kept, but without the offer of the choice
 * (MediaOffer.tsx), which the account may well have made.
 */
export const NOT_KNOWN_YET: PictureRules = { ...NOTHING_CHOSEN, media_chosen: true };

export const PictureRulesContext = createContext<PictureRules>(NOT_KNOWN_YET);

/**
 * The way to the setting of when pictures and videos show (the settings' page of conversations, at it),
 * given by the chat (Chat.tsx); none outside one.
 */
export const PictureSettingOpener = createContext<(() => void) | undefined>(undefined);

/** The pictures and videos the user asked for one by one (`asked`, by their `source`), and the way to ask for one. */
export type MediaAsked = { asked: ReadonlySet<string>; ask: (source: string) => void };

/**
 * What was asked for: one list for the account, kept by the chat (Chat.tsx) for as long as
 * the page is open. A picture or video asked for in a conversation or thread shows there, in
 * the room's files and in the viewer, and one opened from the files shows in the
 * conversation, as on Android (PictureRules.kt) and iOS (PictureRules.swift). So does the
 * picture of a link's preview that came with a message (LinkCard.tsx): asked for on one card,
 * it shows on every card that has it.
 */
export const MediaAskedContext = createContext<MediaAsked>({ asked: new Set(), ask: () => {} });

/**
 * Keeps the list for what it holds: the chat, for its account. (Its own state here, so that
 * asking for one draws again what reads the list, not the whole chat.)
 */
export function MediaAskedList({ children }: { children: ReactNode }) {
  const [asked, setAsked] = useState<ReadonlySet<string>>(() => new Set());
  const ask = useCallback((source: string) => setAsked((was) => (was.has(source) ? was : new Set(was).add(source))), []);
  const value = useMemo(() => ({ asked, ask }), [asked, ask]);
  return createElement(MediaAskedContext.Provider, { value }, children);
}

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

/**
 * Whether a message of someone else's has something that waits to be asked for, where the
 * room hides others' pictures: its picture or video, or the picture of the link's preview it
 * brought along (LinkCard.tsx), not asked for yet (`asked`).
 */
export function waitsInMessage(item: Extract<TimelineItem, { kind: "event" }>, asked: ReadonlySet<string>): boolean {
  if (item.is_own) return false;
  const body = item.body;
  const waits = (file: typeof body) => file.type === "media" && (file.media === "image" || file.media === "video") && !asked.has(file.source);
  if (body.type === "media") return waits(body);
  if (body.type === "gallery") return body.files.some(waits);
  const bundled = item.link_preview;
  return bundled.type === "given" && !!bundled.preview.image && !asked.has(bundled.preview.image);
}
