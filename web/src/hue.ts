// A colour for each person and room, as Element gives them: one of six, picked by their
// Matrix ID, so that it is the same everywhere and on every device. A name is written in
// it, and a circle that stands in for a missing picture has the letter in it on a lighter
// ground of the same colour. The colours themselves are in styles.css (`.hue-1` to
// `.hue-6`); the Android app picks the same way (Hues.kt).

import type { RoomSummary } from "./core";

/**
 * Whose colour the letter of a room's picture has: the other person's in a conversation of two
 * (or who invites to one), so that they have one colour in the list, over the conversation, by
 * their messages and on the page about them; else the room's own.
 */
export const pictureId = (room: RoomSummary): string => room.direct_with ?? (room.is_direct ? room.inviter?.user_id : undefined) ?? room.id;

/** The class that gives `id` its colour. */
export function hueOf(id: string): string {
  // Each character stirs the number: IDs that differ in one letter get different colours
  // more often than a plain sum of their letters would give them.
  let hash = 0;
  for (let at = 0; at < id.length; at += 1) hash = (Math.imul(hash, 31) + id.charCodeAt(at)) | 0;
  return `hue-${(Math.abs(hash) % 6) + 1}`;
}
