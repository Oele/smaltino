import { type ReactNode, useEffect, useMemo, useState } from "react";
import { Button } from "./Button";
import { Chip } from "./Choices";
import { inTheRow } from "./ConversationFilters";
import { ContextMenu, type MenuPoint, menuPoint } from "./ContextMenu";
import type { Client, OwnList, RoomSummary } from "./core";
import { ConfirmDialog, Dialog } from "./Dialog";
import { EmptyState } from "./EmptyState";
import { ErrorText, errorWords } from "./ErrorText";
import { t } from "./i18n";
import { IconButton } from "./Icon";
import { ALL_CONVERSATIONS, useScopedRooms } from "./known-rooms";
import { ListRow } from "./ListRow";
import { LoadingInline } from "./Loading";
import { UnreadBadge } from "./RoomRow";
import { SectionHeader } from "./SectionHeader";
import { SearchField, TextInput } from "./TextInput";

/*
 * The lists users make of their own conversations ("Work", "Family"), as on Android
 * (ui/OwnLists.kt) and iOS (OwnLists.swift): a chip for each after the filters above the list,
 * which then holds that list's conversations, whatever space is chosen; the filters narrow it
 * down as they do everything. Made and changed in a dialog with its name and the conversations
 * to tick; from a conversation's menu ("Lists…") it is put in them or taken out. Nobody else
 * sees them, and the account's other devices have the same (`own_lists.rs`).
 */

/** How long a name may be, as the core has it. */
const LONGEST_NAME = 60;

/** The user's own lists, in their order; none until they are known. */
export function useOwnLists(client: Client): OwnList[] | undefined {
  const [lists, setLists] = useState<OwnList[]>();
  useEffect(() => client.onOwnLists(setLists), [client]);
  return lists;
}

/** The IDs of a list's conversations: the same array for as long as they are the same, so that what follows them is not begun anew. */
export function useRoomsOf(list: OwnList | undefined): string[] | undefined {
  const ids = list?.room_ids.join("\n");
  return useMemo(() => (ids === undefined ? undefined : ids ? ids.split("\n") : []), [ids]);
}

/** What was asked for from a list's menu, or from "New list". */
type Asked = { what: "new" } | { what: "edit" | "delete"; list: OwnList };

/**
 * The chips of the lists and of a new one, to stand among the filters; and what is asked from
 * them, over the page. `chosen` is the name of the one that is shown, if one is.
 */
export function useListChips({ client, lists, chosen, onChoose, onSaid }: {
  client: Client;
  lists: OwnList[] | undefined;
  chosen: string | undefined;
  onChoose: (name: string | undefined) => void;
  onSaid: (text: string) => void;
}): { chips: ReactNode; more: ReactNode; over: ReactNode; edit: (list: OwnList) => void } {
  const [menu, setMenu] = useState<{ list: OwnList; at: MenuPoint }>();
  const [asked, setAsked] = useState<Asked>();
  // Whether the list that is edited was the one shown: the core tells of its new name before the dialog is done.
  const [shownThen, setShownThen] = useState(false);
  const names = (lists ?? []).map((l) => l.name);
  const edit = (list: OwnList) => {
    setShownThen(list.name === chosen);
    setAsked({ what: "edit", list });
  };
  const move = (name: string, by: number) => {
    const at = names.indexOf(name);
    const order = names.filter((n) => n !== name);
    order.splice(at + by, 0, name);
    client.orderOwnLists(order).catch((e) => onSaid(errorWords(e)));
  };
  const now = lists?.find((l) => l.name === chosen);
  const chips = lists && (
    <>
      {lists.map((list) => (
        <Chip
          key={`list ${list.name}`}
          kind="choice"
          chosen={list.name === chosen}
          className="own-list"
          title={list.name}
          {...inTheRow(list.name === chosen)}
          onClick={() => onChoose(list.name === chosen ? undefined : list.name)}
          onContextMenu={(e) => {
            const at = menuPoint(e);
            if (at) setMenu({ list, at });
          }}
        >
          <bdi>{list.name}</bdi>
          {list.unread > 0 && <UnreadBadge unread={list.unread} named={list.mentions > 0} section />}
        </Chip>
      ))}
      <Chip kind="suggestion" {...inTheRow(false)} onClick={() => setAsked({ what: "new" })}>
        {t("New list")}
      </Chip>
    </>
  );
  // The way to its menu that can be seen: a right click is not found by everybody, and a
  // touch screen may have none.
  const more = now && (
    <IconButton
      icon="more"
      label={t("More about the list {name}", { name: now.name })}
      aria-haspopup="menu"
      aria-expanded={menu !== undefined}
      onClick={(e) => {
        const box = e.currentTarget.getBoundingClientRect();
        setMenu({ list: now, at: { x: box.right, y: box.bottom + 4, end: true, keys: e.detail === 0, from: e.currentTarget } });
      }}
    />
  );
  const at = menu ? names.indexOf(menu.list.name) : -1;
  const over = (
    <>
      {menu && (
        <ContextMenu
          at={menu.at}
          label={menu.list.name}
          onClose={() => setMenu(undefined)}
          items={[
            { label: t("Edit list"), icon: "edit", onSelect: () => edit(menu.list) },
            { label: t("Move left"), icon: "back", disabled: at <= 0, onSelect: () => move(menu.list.name, -1) },
            { label: t("Move right"), icon: "onward", disabled: at < 0 || at === names.length - 1, onSelect: () => move(menu.list.name, 1) },
            { label: t("Delete list"), icon: "delete", danger: true, apart: true, onSelect: () => setAsked({ what: "delete", list: menu.list }) },
          ]}
        />
      )}
      {asked?.what === "new" && (
        <EditList client={client} onClose={() => setAsked(undefined)} onDone={(name) => (setAsked(undefined), onChoose(name))} />
      )}
      {asked?.what === "edit" && (
        <EditList
          client={client}
          list={asked.list}
          onClose={() => setAsked(undefined)}
          onDone={(name) => {
            setAsked(undefined);
            // (It stays the one that is shown, under its new name.)
            if (shownThen) onChoose(name);
          }}
        />
      )}
      {asked?.what === "delete" && (
        <ConfirmDialog
          title={t("Delete the list {name}?", { name: asked.list.name })}
          text={t("Its conversations stay as they are.")}
          action={t("Delete")}
          onCancel={() => setAsked(undefined)}
          onConfirm={() => client.deleteOwnList(asked.list.name).then(() => setAsked(undefined))}
        />
      )}
    </>
  );
  return { chips, more, over, edit };
}

const nameOf = (room: RoomSummary) => room.name || t("Unnamed room");

/** Whether a conversation can stand in a list. */
const listable = (room: RoomSummary) => room.membership === "joined" && !room.is_space && !room.replaced_by;

/**
 * A list's name and what is in it: for one that is there, or a new one (`begun`: the
 * conversations it begins with). Those in it come first, then all others; each stays where it
 * is while it is ticked or not. Only what was ticked or not here is changed: what the list
 * holds that has not been shown stays.
 */
export function EditList({ client, list, begun = [], onDone, onClose }: {
  client: Client;
  list?: OwnList;
  begun?: string[];
  /** Called with its name, as it is kept. */
  onDone: (name: string) => void;
  onClose: () => void;
}) {
  // What it held as this opened: the order of the rows goes by that.
  const [held] = useState(() => list?.room_ids ?? begun);
  const [name, setName] = useState(list?.name ?? "");
  const [sought, setSought] = useState("");
  const [query, setQuery] = useState("");
  useEffect(() => {
    const timer = setTimeout(() => setQuery(sought.trim()), 150);
    return () => clearTimeout(timer);
  }, [sought]);
  // The ticks that differ from what it held.
  const [changed, setChanged] = useState<ReadonlyMap<string, boolean>>(new Map());
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  const inside = useScopedRooms(client, held.length > 0, ALL_CONVERSATIONS, held, query);
  const all = useScopedRooms(client, true, ALL_CONVERSATIONS, undefined, query);
  useEffect(() => {
    if (inside.list?.has_more) inside.watch.current?.showMore();
  }, [inside.list, inside.watch]);
  const waiting = !all.list || (held.length > 0 && !inside.list);
  const first = (inside.list?.rooms ?? []).filter(listable);
  const others = (all.list?.rooms ?? []).filter((r) => listable(r) && !held.includes(r.id));
  const ticked = (id: string) => changed.get(id) ?? held.includes(id);
  const tick = (id: string, on: boolean) =>
    setChanged((was) => {
      const now = new Map(was);
      if (on === held.includes(id)) now.delete(id);
      else now.set(id, on);
      return now;
    });

  async function save() {
    if (busy) return;
    setBusy(true);
    setProblem(undefined);
    try {
      const on = [...changed].filter(([, chosen]) => chosen).map(([id]) => id);
      if (!list) {
        const kept = held.filter((id) => ticked(id));
        return onDone(await client.makeOwnList(name, [...kept, ...on]));
      }
      const kept = name === list.name ? name : await client.renameOwnList(list.name, name);
      if (changed.size > 0) await client.chooseInOwnList(kept, [...changed.keys()], on);
      onDone(kept);
    } catch (e) {
      setProblem(errorWords(e));
      setBusy(false);
    }
  }

  const rows = (rooms: RoomSummary[], label: string) => (
    <ul className="outset" aria-label={label}>
      {rooms.map((r) => (
        <li key={r.id}>
          <ListRow
            density="compact"
            headline={nameOf(r)}
            leading={{ avatar: { client, id: r.id, url: r.avatar_url, name: nameOf(r) } }}
            trailing={{ check: { checked: ticked(r.id), onChange: (on) => tick(r.id, on), label: nameOf(r) } }}
          />
        </li>
      ))}
    </ul>
  );
  return (
    <Dialog title={list ? t("Edit list") : t("New list")} onClose={onClose} busy={busy}>
      <TextInput
        label={t("Name of the list")}
        value={name}
        onChange={setName}
        limit={LONGEST_NAME}
        autoFocus={!list}
        supporting={t("Only you see your lists, on all your devices.")}
      />
      <SearchField compact value={sought} onChange={setSought} placeholder={t("Search conversations")} />
      {waiting ? (
        <LoadingInline words={t("Loading your conversations…")} />
      ) : (
        <div className="forward-to">
          {first.length > 0 && (
            <>
              <SectionHeader title={t("In this list")} />
              {rows(first, t("In this list"))}
            </>
          )}
          {others.length > 0 && (
            <>
              {first.length > 0 && <SectionHeader title={t("Other conversations")} />}
              {rows(others, first.length > 0 ? t("Other conversations") : t("Conversations"))}
            </>
          )}
          {all.list?.has_more ? (
            <button type="button" className="link more" onClick={() => all.watch.current?.showMore()}>
              {t("Show more rooms")}
            </button>
          ) : (
            first.length + others.length === 0 && <EmptyState text={query ? t("No conversation has that name.") : t("No conversations yet.")} />
          )}
        </div>
      )}
      {problem && <ErrorText text={problem} assertive />}
      <span className="dialog-actions">
        <Button kind="text" onClick={onClose} disabled={busy}>
          {t("Cancel")}
        </Button>
        <Button kind="text" disabled={busy || name.trim() === ""} onClick={() => void save()}>
          {list ? t("Save") : t("Make list")}
        </Button>
      </span>
    </Dialog>
  );
}

/** Which of the lists a conversation is in, from its menu: a tick for each, done at once; and a new one that begins with it. */
export function RoomLists({ client, room, onClose }: { client: Client; room: RoomSummary; onClose: () => void }) {
  const lists = useOwnLists(client);
  const [making, setMaking] = useState(false);
  // Ticks on their way to the server, by the list's name.
  const [underway, setUnderway] = useState<ReadonlyMap<string, boolean>>(new Map());
  const [problem, setProblem] = useState<string>();
  const put = (name: string, on: boolean) => {
    if (underway.has(name)) return;
    const without = (was: ReadonlyMap<string, boolean>) => new Map([...was].filter(([other]) => other !== name));
    setUnderway((was) => new Map(was).set(name, on));
    setProblem(undefined);
    client.chooseInOwnList(name, [room.id], on ? [room.id] : []).then(
      // (The lists as they are now come a moment after the answer.)
      () => setTimeout(() => setUnderway(without), 300),
      (e) => {
        setProblem(errorWords(e));
        setUnderway(without);
      },
    );
  };
  if (making) return <EditList client={client} begun={[room.id]} onClose={() => setMaking(false)} onDone={() => setMaking(false)} />;
  return (
    <Dialog title={t("Lists with {name}", { name: nameOf(room) })} onClose={onClose}>
      {!lists ? (
        <LoadingInline words={t("Loading your lists…")} />
      ) : lists.length === 0 ? (
        <p className="text">{t("Put conversations together in a list of your own, such as Work or Family. Only you see it, on all your devices.")}</p>
      ) : (
        <ul className="forward-to outset" aria-label={t("Lists")}>
          {lists.map((list) => (
            <li key={list.name}>
              <ListRow
                headline={<bdi>{list.name}</bdi>}
                supporting={list.room_ids.length === 1 ? t("1 conversation") : t("{n} conversations", { n: list.room_ids.length })}
                leading={{
                  check: {
                    checked: underway.get(list.name) ?? list.room_ids.includes(room.id),
                    onChange: (on) => put(list.name, on),
                    label: list.name,
                  },
                }}
              />
            </li>
          ))}
        </ul>
      )}
      {problem && <ErrorText text={problem} assertive />}
      <span className="dialog-actions">
        <Button kind="text" onClick={() => setMaking(true)}>
          {t("New list")}
        </Button>
        <Button kind="text" onClick={onClose}>
          {t("Done")}
        </Button>
      </span>
    </Dialog>
  );
}
