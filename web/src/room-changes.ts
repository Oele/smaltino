import type { TimelineItem } from "./core";

type Change = Extract<TimelineItem, { kind: "event" }>;
/** Changes of the room that follow each other, told in one line that opens. */
export type RoomChanges = { kind: "room_changes"; id: string; changes: Change[]; expanded: boolean };

/** What a change is remembered by, whichever run it is in. */
export function changeId(item: Change): string {
  return item.event_id ?? item.id;
}

/** Whether this is a change of the room that goes into one line with others (the core's word). */
export function folds(item: TimelineItem): item is Change {
  return item.kind === "event" && item.folds;
}

/** So many changes in a row make one line. */
const FOLDED_FROM = 3;

/**
 * What is shown of a conversation, with three or more changes of the room in a row as one line,
 * and themselves under it where that is opened. Everything else ends a run: a message, a call, a
 * day's line, the line above what is new, and a change that is not to be missed (someone removed or
 * banned, the room encrypted), which the core has not fold.
 *
 * `opened` holds the changes whose run is open, by themselves, so that it stays open as older
 * history or a new change makes it longer; `target` is one that is gone to, whose run is open for
 * it. `drawn` holds the rows of the drawing before: a run that grows at its start keeps the line it
 * had, and with it the focus and its place.
 */
export function foldRoomChanges(
  items: TimelineItem[],
  opened: ReadonlySet<string>,
  target?: string,
  drawn?: ReadonlySet<string>,
): (TimelineItem | RoomChanges)[] {
  const rows: (TimelineItem | RoomChanges)[] = [];
  for (let at = 0; at < items.length; ) {
    const changes: Change[] = [];
    for (let item = items[at]; item && folds(item); item = items[at + changes.length]) changes.push(item);
    if (changes.length === 0) {
      rows.push(items[at++]!);
      continue;
    }
    at += changes.length;
    if (changes.length < FOLDED_FROM) {
      rows.push(...changes);
      continue;
    }
    const expanded = changes.some((change) => opened.has(changeId(change)) || (target !== undefined && change.event_id === target));
    const idOf = (change: Change) => `changes:${changeId(change)}`;
    const line = changes.find((change) => drawn?.has(idOf(change))) ?? changes[0]!;
    rows.push({ kind: "room_changes", id: idOf(line), changes, expanded });
    if (expanded) rows.push(...changes);
  }
  return rows;
}
