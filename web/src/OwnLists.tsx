import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { Button } from "./Button";
import { Chip } from "./Choices";
import { inTheRow, showLatest } from "./ConversationFilters";
import { ContextMenu, type MenuPoint, menuPoint } from "./ContextMenu";
import type { Client, OwnList, RoomSummary } from "./core";
import { ConfirmDialog, Dialog } from "./Dialog";
import { EmptyState } from "./EmptyState";
import { ErrorText, errorWords } from "./ErrorText";
import { t } from "./i18n";
import { pictureId } from "./hue";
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
function useOwnLists(client: Client): OwnList[] | undefined {
  const [lists, setLists] = useState<OwnList[]>();
  useEffect(() => client.onOwnLists(setLists), [client]);
  return lists;
}

/** The lists, and which of them is shown in place of all conversations, if one is. */
interface ChosenList {
  lists: OwnList[] | undefined;
  list: OwnList | undefined;
  /** The IDs of its conversations: the same array for as long as they are the same, so that what follows them is not begun anew. */
  ids: string[] | undefined;
  /** This choice, whatever the list is called and holds meanwhile. */
  key: number | undefined;
  choose: (name: string | undefined) => void;
  /** Before it is renamed: the core can tell of the new name before the renaming is said to be done (`renamed`). */
  renaming: (from: string, to: string) => void;
  /** Has a list that was renamed here stay the one that is shown. */
  renamed: (from: string, to: string) => void;
}

/** Which of the user's own lists is shown. One that is gone, or that another device renamed, is no longer. */
export function useChosenList(client: Client): ChosenList {
  const lists = useOwnLists(client);
  // (Its new name, and the one before for as long as the core has yet to tell of the new one.)
  const [choice, setChoice] = useState<{ names: string[]; key: number }>();
  const choices = useRef(0);
  const list = choice?.names.map((name) => lists?.find((l) => l.name === name)).find((l) => l !== undefined);
  const joined = list?.room_ids.join("\n");
  const ids = useMemo(() => (joined === undefined ? undefined : joined ? joined.split("\n") : []), [joined]);
  // (One that was just made is not there yet, and stays chosen.)
  const seen = useRef<number>(undefined);
  useEffect(() => {
    if (!choice) return;
    if (list) seen.current = choice.key;
    else if (seen.current === choice.key) setChoice(undefined);
  }, [choice, list]);
  return {
    lists,
    list,
    ids,
    key: list && choice?.key,
    choose: (name) => setChoice(name === undefined ? undefined : { names: [name], key: ++choices.current }),
    renaming: (from, to) => setChoice((was) => (was?.names[0] === from ? { ...was, names: [from, to.trim().split(/\s+/).join(" ")] } : was)),
    renamed: (from, to) => setChoice((was) => (was?.names[0] === from ? { ...was, names: [to, from] } : was)),
  };
}

/** What was asked for from a list's menu, or from "New list". */
type Asked = { what: "new" } | { what: "edit" | "delete"; list: OwnList };

/**
 * The chips of the lists and of a new one, to stand among the filters; and what is asked from
 * them, over the page.
 */
export function useListChips(client: Client, { lists, list: now, choose, renaming, renamed }: ChosenList, onSaid: (text: string) => void): {
  chips: ReactNode;
  /** The way to what can be done with the list that is shown. */
  more: ReactNode;
  over: ReactNode;
  edit: (list: OwnList) => void;
  /** Brings the chosen list's chip back into view, where the row was scrolled to a filter. */
  toChosen: () => void;
} {
  const chosenChip = useRef<HTMLButtonElement>(null);
  const [holdChosen] = useState(() => (button: HTMLButtonElement | null) => {
    chosenChip.current = button;
    showLatest(button);
  });
  const [menu, setMenu] = useState<{ list: OwnList; at: MenuPoint }>();
  const [asked, setAsked] = useState<Asked>();
  const chosen = now?.name;
  const names = (lists ?? []).map((l) => l.name);
  const edit = (list: OwnList) => setAsked({ what: "edit", list });
  const move = (name: string, by: number) => {
    const at = names.indexOf(name);
    const order = names.filter((n) => n !== name);
    order.splice(at + by, 0, name);
    client.orderOwnLists(order).catch((e) => onSaid(errorWords(e)));
  };
  const chips = lists && (
    <>
      {lists.map((list) => (
        <Chip
          key={`list ${list.name}`}
          kind="choice"
          chosen={list.name === chosen}
          className="own-list"
          title={list.name}
          {...inTheRow(false)}
          ref={list.name === chosen ? holdChosen : undefined}
          onClick={() => choose(list.name === chosen ? undefined : list.name)}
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
        <EditList client={client} onClose={() => setAsked(undefined)} onDone={(name) => (setAsked(undefined), choose(name))} />
      )}
      {asked?.what === "edit" && (
        <EditList client={client} list={asked.list} onRenaming={renaming} onRenamed={renamed} onClose={() => setAsked(undefined)} onDone={() => setAsked(undefined)} />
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
  return { chips, more, over, edit, toChosen: () => showLatest(chosenChip.current) };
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
function EditList({ client, list, begun = [], onRenaming, onRenamed, onDone, onClose }: {
  client: Client;
  list?: OwnList;
  begun?: string[];
  onRenaming?: (from: string, to: string) => void;
  onRenamed?: (from: string, to: string) => void;
  /** Called with its name, as it is kept. */
  onDone: (name: string) => void;
  onClose: () => void;
}) {
  // What it held as this opened: the order of the rows goes by that.
  const [held] = useState(() => list?.room_ids ?? begun);
  const [name, setName] = useState(list?.name ?? "");
  // What it is called at the server, once it is there: trying again after a part of it failed goes on from that.
  const kept = useRef(list?.name);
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
      const was = kept.current;
      if (was === undefined) kept.current = await client.makeOwnList(name);
      else if (name !== was) {
        onRenaming?.(was, name);
        kept.current = await client.renameOwnList(was, name);
        onRenamed?.(was, kept.current);
      }
      const now = kept.current ?? name;
      // (A new one holds nothing yet of what it begins with.)
      const shown = list ? [...changed.keys()] : [...new Set([...held, ...changed.keys()])];
      const chosen = shown.filter(ticked);
      if (list ? shown.length > 0 : chosen.length > 0) await client.chooseInOwnList(now, shown, chosen);
      onDone(now);
    } catch (e) {
      setProblem(errorWords(e));
      setBusy(false);
    }
  }

  const rows = (rooms: RoomSummary[], label: string) => (
    <ul aria-label={label}>
      {rooms.map((r) => (
        <li key={r.id}>
          <ListRow
            density="compact"
            headline={nameOf(r)}
            leading={{ avatar: { client, id: pictureId(r), url: r.avatar_url, name: nameOf(r) } }}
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
        <div className="forward-to outset">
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
  // What was ticked or not here, by the list's name, until the lists have it.
  const [wanted, setWanted] = useState<ReadonlyMap<string, boolean>>(new Map());
  const [problem, setProblem] = useState<string>();
  const holds = (list: OwnList) => list.room_ids.includes(room.id);
  useEffect(() => {
    setWanted((was) => {
      const left = [...was].filter(([name, on]) => lists?.some((l) => l.name === name && l.room_ids.includes(room.id) !== on));
      return left.length === was.size ? was : new Map(left);
    });
  }, [lists, room.id]);
  const put = (name: string, on: boolean) => {
    setWanted((was) => new Map(was).set(name, on));
    setProblem(undefined);
    client.chooseInOwnList(name, [room.id], on ? [room.id] : []).catch((e) => {
      setProblem(errorWords(e));
      setWanted((was) => new Map([...was].filter(([other]) => other !== name)));
    });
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
                    checked: wanted.get(list.name) ?? holds(list),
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
