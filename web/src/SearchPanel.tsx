import { locale, t } from "./i18n";
import { type MouseEvent, type ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { Client, Person, RoomSummary, SearchAbilities, SearchFilter, SearchKind, SearchResults } from "./core";
import { clockTime, dayLabel, localpart, machineTime } from "./format";
import { IconButton } from "./Icon";
import { PeoplePicker } from "./PeoplePicker";
import { RoomRow } from "./RoomRow";
import { useListMotion } from "./motion";
import { ErrorText } from "./ErrorText";
import { EmptyState } from "./EmptyState";
import { LoadingInline } from "./Loading";
import { SearchField, TextInput } from "./TextInput";
import { Chip, ChipSet, Segmented } from "./Choices";
import { ContextMenu, type MenuPoint } from "./ContextMenu";

/** A search starts with this many letters; the homeserver takes no fewer either. */
const SHORTEST = 3;
/** How long after the last key a search starts. */
const PAUSE = 300;

/**
 * A search as it stands: where it looks, what is typed, and what that found. Whoever shows
 * the panel keeps it, so that a search across all conversations is still there when one of
 * its finds has been looked at in another room.
 */
export interface SearchState {
  /** All conversations, or only the room `roomId`. */
  everywhere: boolean;
  /**
   * What is looked for: conversations by their name, or messages by what they say. It
   * begins on the first from the room list and on the second from a conversation.
   */
  tab: "chats" | "messages";
  /** The room the search was opened in. */
  roomId: string;
  text: string;
  /** What was found, and what for (see `keyOf`). */
  found?: { key: string; results: SearchResults };
  /** The result last opened in this search and the list position to return to. */
  opened?: { roomId: string; eventId: string; scroll: number };
  /** What else the messages are to be: from whom, from when, of what kind. */
  filters?: Filters;
}

/** What a search asks of a message beside its words, as the panel's chips choose it. */
export interface Filters {
  /** Who said it: their Matrix ID, and their name to show on the chip. */
  sender?: { id: string; name: string };
  /**
   * When: in the last 7 or 30 days or 12 months, counted back from now; in one year of
   * the calendar; or between two days (`YYYY-MM-DD`, both included).
   */
  period?: { last: "week" | "month" | "year" } | { year: number } | { from?: string; to?: string };
  kind?: SearchKind;
}

const DAY = 24 * 60 * 60 * 1000;
const LAST: Record<"week" | "month" | "year", number> = { week: 7 * DAY, month: 30 * DAY, year: 365 * DAY };

/**
 * The filters as far as they can be asked where the search is (`abilities`, the core's):
 * in a room the server searches, only what the server applies itself. Who said it can
 * always be asked; the rest once the core has said what can (the search does not wait
 * for that: it can take a while under load, and once took longer than the test waited).
 */
function possible(filters: Filters | undefined, abilities: SearchAbilities | undefined): Filters {
  if (!filters) return {};
  return {
    sender: filters.sender,
    period: abilities?.period ? filters.period : undefined,
    kind: filters.kind && abilities?.kinds.includes(filters.kind) ? filters.kind : undefined,
  };
}

/** The filter for the core, as of now: "the last 7 days" are counted back from this moment. */
function filterOf(filters: Filters | undefined, now = Date.now()): SearchFilter {
  const period = filters?.period;
  let after: number | null = null;
  let before: number | null = null;
  if (period && "last" in period) after = now - LAST[period.last];
  else if (period && "year" in period) {
    // From the first moment of the year to the first of the next, in the user's own time.
    after = new Date(period.year, 0, 1).getTime();
    before = new Date(period.year + 1, 0, 1).getTime();
  } else if (period) {
    // From the start of the first day to the end of the last, in the user's own time.
    if (period.from) after = new Date(`${period.from}T00:00`).getTime();
    if (period.to) before = new Date(`${period.to}T00:00`).getTime() + DAY;
  }
  return { senders: filters?.sender ? [filters.sender.id] : [], after, before, kind: filters?.kind ?? null };
}

/** What results belong to: the place searched, the words, and the filters (those that can be asked there). */
function keyOf(state: SearchState, wanted: string, filters: Filters): string {
  return `${state.everywhere ? "" : state.roomId}\n${wanted}\n${JSON.stringify(filters)}`;
}

/** A kind of message, by its name. */
function kindName(kind: SearchKind): string {
  return { pictures: t("Pictures and videos"), files: t("Files"), links: t("Links"), attachments: t("With an attachment") }[kind];
}

/**
 * A period counted back from now, by its name. Not "last year": that was read as the year
 * before this one, so the years of the calendar are choices of their own.
 */
function lastName(last: "week" | "month" | "year"): string {
  return { week: t("Last 7 days"), month: t("Last 30 days"), year: t("Last 12 months") }[last];
}

/** What the chip of a period says. */
function periodName(period: NonNullable<Filters["period"]>): string {
  if ("last" in period) return lastName(period.last);
  if ("year" in period) return String(period.year);
  const day = (date: string) => new Date(`${date}T00:00`).toLocaleDateString(locale, { day: "numeric", month: "short", year: "numeric" });
  if (period.from && period.to) return `${day(period.from)} – ${day(period.to)}`;
  if (period.from) return t("Since {day}", { day: day(period.from) });
  if (period.to) return t("Until {day}", { day: day(period.to) });
  return t("Any time");
}

/**
 * One search, as on Android: one
 * box, and once something is typed two tabs, as pills. Chats are the conversations whose
 * name has it (`chats`, the room list's own narrowing), in the room list's own rows
 * (RoomRow.tsx); a click opens one. Messages are found by what they say: in the conversation
 * the search was opened from, or in all of them from the room list. A click on a found
 * message goes to it, in its own room.
 *
 * Where the search happens is the core's decision, room by room, and is said under the
 * results: the server searches a room it can read, and this device searches an encrypted
 * one, among the messages it holds.
 */
export function SearchPanel({
  client,
  ownProfile,
  room,
  state,
  onState,
  missing,
  chats,
  onChat,
  onClose,
  onJump,
}: {
  client: Client;
  ownProfile?: Person;
  /** The conversation the panel stands beside; none when the search stands by itself. */
  room?: RoomSummary;
  state: SearchState;
  onState: (change: (state: SearchState) => SearchState) => void;
  /** The found message that was asked for and could not be shown in the conversation. */
  missing?: string;
  /** The conversations whose name has what is typed; none until the list has narrowed. */
  chats?: RoomSummary[];
  onChat?: (roomId: string) => void;
  onClose: () => void;
  onJump: (roomId: string, eventId: string) => void;
}) {
  const onMessages = state.tab === "messages" || !onChat;
  const [busy, setBusy] = useState(false);
  /** Loading older messages, for a search here that reaches further back. */
  const [reaching, setReaching] = useState(false);
  /** What is open under the chips: who said it (the people picker), or two days to search between. */
  const [choosing, setChoosing] = useState<"sender" | "between">();
  /** The chip whose menu is open (the period, the kind), and where. */
  const [menu, setMenu] = useState<{ of: "period" | "kind"; at: MenuPoint }>();
  const [problem, setProblem] = useState<string>();
  // Without a conversation there is only everywhere to search.
  const everywhere = state.everywhere || !room;
  const { text } = state;
  const wanted = text.trim();
  // What can be asked beside the words where the search is: the core's to say.
  const scope = room && !everywhere ? room.id : undefined;
  const [abilities, setAbilities] = useState<{ scope?: string; abilities: SearchAbilities }>();
  useEffect(() => {
    let current = true;
    client.searchAbilities(scope).then(
      (found) => current && setAbilities({ scope, abilities: found }),
      () => undefined,
    );
    return () => {
      current = false;
    };
  }, [client, scope]);
  const can = abilities && abilities.scope === scope ? abilities.abilities : undefined;
  const filters = possible(state.filters, can);
  const self = client.userId;
  const fromMe = filters.sender?.id === self;
  const key = keyOf({ ...state, everywhere }, wanted, filters);
  // Enough to search for: some words, or a filter alone where that can be searched for
  // (the device always; a server that says it takes it).
  const filtered = !!(filters.sender || filters.period || filters.kind);
  const enough = wanted.length >= SHORTEST || (wanted === "" && filtered && !!can?.without_words);
  const results = state.found?.key === key ? state.found.results : undefined;
  const search = (more?: string) => {
    const filter = filterOf(filters);
    return room && !everywhere ? client.searchRoom(room.id, wanted, filter, more) : client.searchAll(wanted, filter, more);
  };
  const setFilters = (change: Partial<Filters>) => {
    setChoosing(undefined);
    onState((s) => ({ ...s, filters: { ...s.filters, ...change }, opened: undefined }));
  };
  /** A chip's menu, under it (from the keys, with its first entry marked). */
  const openMenu = (of: "period" | "kind") => (event: MouseEvent<HTMLButtonElement>) => {
    const box = event.currentTarget.getBoundingClientRect();
    setChoosing(undefined);
    setMenu({ of, at: { x: box.left, y: box.bottom + 4, keys: event.detail === 0 } });
  };
  const thisYear = new Date().getFullYear();
  const period = filters.period;
  const between = !!period && !("last" in period) && !("year" in period);

  /** Loads older messages of what this device searches, and searches again. */
  function further() {
    setReaching(true);
    setProblem(undefined);
    client
      .searchFurtherBack(room && !everywhere ? room.id : undefined)
      .then(() => search())
      .then(
        (found) => onState((s) => (keyOf({ ...s, everywhere }, s.text.trim(), possible(s.filters, can)) === key ? { ...s, found: { key, results: found } } : s)),
        (e) => setProblem(e instanceof Error ? e.message : String(e)),
      )
      .finally(() => setReaching(false));
  }

  // A moment after the last key, and only the latest search counts. What is already
  // found for these words is not looked for again: the panel may have been away.
  useEffect(() => {
    setProblem(undefined);
    if (!onMessages || !enough || state.found?.key === key) {
      setBusy(false);
      return;
    }
    let current = true;
    setBusy(true);
    const timer = setTimeout(() => {
      search()
        .then(
          (found) => current && onState((s) => ({ ...s, found: { key, results: found } })),
          (e) => current && setProblem(e instanceof Error ? e.message : String(e)),
        )
        .finally(() => current && setBusy(false));
    }, PAUSE);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [client, key, onMessages, enough]);

  // Looked for before this device had caught up with the server (the page just opened):
  // once more when it has, in place, for what came meanwhile.
  const behind = !!results?.behind;
  useEffect(() => {
    if (!behind) return;
    let current = true;
    client
      .caughtUp()
      .then((now) => (now && current ? search() : undefined))
      .then(
        (found) => found && current && onState((s) => (s.found?.key === key ? { ...s, found: { key, results: { ...found, behind: false } } } : s)),
        () => undefined,
      );
    return () => {
      current = false;
    };
  }, [client, key, behind]);

  function more() {
    if (!results?.more) return;
    setBusy(true);
    search(results.more)
      .then(
        (next) =>
          onState((s) => {
            if (s.found?.key !== key) return s;
            // The server's next results can be older than some, and newer than others, of
            // what this device found.
            const hits = [...s.found.results.hits, ...next.hits].sort((a, b) => b.timestamp - a.timestamp);
            return { ...s, found: { key, results: { ...s.found.results, hits, more: next.more } } };
          }),
        (e) => setProblem(e instanceof Error ? e.message : String(e)),
      )
      .finally(() => setBusy(false));
  }

  // Restore once the matching results exist. A filtered search can get them back
  // after mount, when the server's search abilities have arrived.
  const panel = useRef<HTMLElement>(null);
  const listedKey = onMessages && results ? key : undefined;
  useLayoutEffect(() => {
    if (!listedKey || !panel.current) return;
    panel.current.scrollTop = state.opened?.scroll ?? 0;
    const hit = panel.current.querySelector<HTMLButtonElement>('.hit[aria-current="true"]');
    if (hit) {
      hit.focus({ preventScroll: true });
      // The panel may be a different width now, with excerpts wrapping differently.
      hit.scrollIntoView({ block: "nearest" });
    }
  }, [listedKey]);
  // What is found goes to its new place as more is found, rather than jumping (motion.ts).
  useListMotion(panel);

  const count = results?.hits.length ?? 0;
  const label = everywhere ? t("Search") : t("Search this conversation");
  return (
    <aside className="side search" aria-label={t("Search")} ref={panel}>
      <IconButton icon="close" label={t("Close")} className="side-close" onClick={onClose} />
      <SearchField
        placeholder={label}
        value={text}
        onChange={(text) => onState((s) => ({ ...s, text, opened: text.trim() === s.text.trim() ? s.opened : undefined }))}
        autoFocus={!state.opened}
      />
      {/* Chats or messages, once something is typed: segmented, as on Android and iOS. */}
      {text !== "" && onChat && (
        <Segmented
          label={t("Search")}
          value={state.tab}
          options={[
            ["chats", t("Chats")],
            ["messages", t("Messages")],
          ]}
          onChange={(tab) => onState((s) => ({ ...s, tab, opened: undefined }))}
        />
      )}
      {/* Filter chips: who said it opens the people picker under them; when and what kind a
          menu, as on Android and iOS. */}
      {onMessages && (
        <ChipSet className="search-filters" label={t("Filters")}>
          <Chip
            kind="filter"
            chosen={!!filters.sender}
            expanded={choosing === "sender"}
            onClick={() => {
              setMenu(undefined);
              setChoosing((c) => (c === "sender" ? undefined : "sender"));
            }}
          >
            {fromMe ? t("From me") : filters.sender ? t("From {name}", { name: filters.sender.name }) : t("From anyone")}
          </Chip>
          {/* Only what can be asked here: in a room the server searches, what the server applies. */}
          {can?.period && (
            <Chip kind="filter" chosen={!!period} expanded={menu?.of === "period" || choosing === "between"} aria-haspopup="menu" onClick={openMenu("period")}>
              {period ? periodName(period) : t("Any time")}
            </Chip>
          )}
          {can && can.kinds.length > 0 && (
            <Chip kind="filter" chosen={!!filters.kind} expanded={menu?.of === "kind"} aria-haspopup="menu" onClick={openMenu("kind")}>
              {filters.kind ? kindName(filters.kind) : t("Any kind")}
            </Chip>
          )}
        </ChipSet>
      )}
      {menu?.of === "period" && (
        <ContextMenu
          at={menu.at}
          label={t("When")}
          onClose={() => setMenu(undefined)}
          items={[
            { label: t("Any time"), chosen: !period, onSelect: () => setFilters({ period: undefined }) },
            ...(["week", "month", "year"] as const).map((last) => ({
              label: lastName(last),
              chosen: !!period && "last" in period && period.last === last,
              onSelect: () => setFilters({ period: { last } }),
            })),
            ...[thisYear, thisYear - 1].map((year) => ({
              label: String(year),
              chosen: !!period && "year" in period && period.year === year,
              onSelect: () => setFilters({ period: { year } }),
            })),
            // (Two days of one's own are chosen under the chips, as who said it is.)
            { label: `${t("Between these days")}…`, chosen: between, apart: true, onSelect: () => setChoosing("between") },
          ]}
        />
      )}
      {menu?.of === "kind" && (
        <ContextMenu
          at={menu.at}
          label={t("Kind")}
          onClose={() => setMenu(undefined)}
          items={([[undefined, t("Any kind")], ...(can?.kinds ?? []).map((kind) => [kind, kindName(kind)])] as [SearchKind | undefined, string][]).map(([kind, name]) => ({
            label: name,
            chosen: filters.kind === kind,
            onSelect: () => setFilters({ kind }),
          }))}
        />
      )}
      {onMessages && choosing === "sender" && (
        <div className="search-choices">
          <ChipSet label={t("Sender")}>
            <Chip kind="choice" chosen={!filters.sender} onClick={() => setFilters({ sender: undefined })}>
              {t("From anyone")}
            </Chip>
            <Chip kind="choice" chosen={fromMe} onClick={() => setFilters({ sender: { id: self, name: localpart(self) } })}>
              {t("From me")}
            </Chip>
          </ChipSet>
          <PeoplePicker
            client={client}
            label={t("From whom?")}
            includeSelf={ownProfile?.user_id === self ? ownProfile : { user_id: self, display_name: null, avatar_url: null }}
            autoFocus
            onPick={(person) => setFilters({ sender: { id: person.user_id, name: person.display_name ?? localpart(person.user_id) } })}
          />
        </div>
      )}
      {onMessages && choosing === "between" && can?.period && <BetweenDays period={period} onChoose={(period) => setFilters({ period })} />}
      {!onMessages && wanted !== "" && chats !== undefined && (
        <>
          {chats.length === 0 && <EmptyState className="outset" text={t("No conversation by that name.")} live />}
          {/* Each as the room list has it, reaching over the panel's padding so that the
              pictures stand in line with the field. */}
          <ul className="chats-found outset" aria-label={t("Chats")}>
            {chats.map((chat) => (
              <li key={chat.id} data-flip={`chat ${chat.id}`}>
                <RoomRow client={client} room={chat} onSelect={() => onChat?.(chat.id)} />
              </li>
            ))}
          </ul>
        </>
      )}
      {onMessages && (
      <>
      {/* The status line: searching (a spinner after a moment), nothing found, or how many. */}
      {reaching || busy ? (
        <LoadingInline className="outset" words={reaching ? t("Loading older messages…") : t("Searching…")} />
      ) : results && count === 0 ? (
        <EmptyState className="outset" text={t("No message says that.")} live />
      ) : (
        <p className="muted small" role="status">
          {!results
            ? can?.without_words
              ? t("Type {SHORTEST} letters or more, or choose a filter.", { SHORTEST })
              : t("Type {SHORTEST} letters or more.", { SHORTEST })
            : (count === 1 ? t("1 message") : t("{n} messages", { n: count })) + (results.more ? t(", and more") : "")}
        </p>
      )}
      {!busy && (!results || count === 0) && <p className="muted small">{t("\"Quotes\" find words together, -word leaves a word out, and or finds either.")}</p>}
      {problem && <ErrorText text={problem} assertive />}
      {missing && <ErrorText text={t("That message is further back than this conversation can show yet.")} assertive />}
      {results && (
        <ol aria-label={t("Results")}>
          {results.hits.map((hit) => (
            <li key={`${hit.room_id} ${hit.event_id}`} data-flip={`${hit.room_id} ${hit.event_id}`}>
              <button
                type="button"
                className="hit"
                aria-current={(state.opened?.roomId === hit.room_id && state.opened.eventId === hit.event_id) || undefined}
                onClick={() => {
                  const scroll = panel.current?.scrollTop ?? 0;
                  onState((s) => ({ ...s, opened: { roomId: hit.room_id, eventId: hit.event_id, scroll } }));
                  onJump(hit.room_id, hit.event_id);
                }}
              >
                {everywhere && <span className="hit-room">{hit.room_name || t("Unnamed room")}</span>}
                <span className="hit-from">
                  <strong>{hit.sender.display_name ?? localpart(hit.sender.user_id)}</strong>
                  <time dateTime={machineTime(hit.timestamp)}>
                    {dayLabel(hit.timestamp)}, {clockTime(hit.timestamp)}
                  </time>
                </span>
                {/* What of it says what was searched for (the core's excerpt), marked. */}
                <span className="hit-text">{marked(hit.excerpt, results.marks)}</span>
              </button>
            </li>
          ))}
        </ol>
      )}
      {results?.more && (
        <button className="link" disabled={busy} onClick={more}>
          {t("More results")}
        </button>
      )}
      {results && <p className="muted small where">{everywhere ? whereAll(results) : whereHere(results)}</p>}
      {results && results.rooms_here > 0 && !results.whole_history_here && (
        <button className="link" disabled={busy || reaching} onClick={further}>
          {t("Search further back")}
        </button>
      )}
      </>
      )}
    </aside>
  );
}

/** Who searched one room, and how far. */
function whereHere(results: SearchResults): string {
  if (results.on_server) return t("The server searched all of this room's history.");
  if (results.oldest === null) return t("Searched on this device, which holds no messages of this room yet.");
  const said = t("Searched on this device: the {n} messages it holds of this room, back to {since}. The room is encrypted, so the server cannot search it.", {
    n: results.looked_through,
    since: since(results.oldest),
  });
  return results.whole_history_here ? `${said} ${t("That is all of its history.")}` : said;
}

/** Who searched which conversations, and how far. */
function whereAll(results: SearchResults): string {
  // Each with one conversation and with several: languages differ in more than a letter.
  const said: string[] = [];
  const there = results.rooms_on_server;
  const here = results.rooms_here;
  if (there > 0) {
    said.push(
      there === 1
        ? t("The server searched all the history of the 1 conversation it can read.")
        : t("The server searched all the history of the {n} conversations it can read.", { n: there }),
    );
  }
  if (here > 0) {
    const found = { n: here, messages: results.looked_through, since: results.oldest === null ? "" : since(results.oldest) };
    said.push(
      results.oldest === null
        ? here === 1
          ? t("This device holds no messages yet of the 1 encrypted conversation, which the server cannot search.")
          : t("This device holds no messages yet of the {n} encrypted conversations, which the server cannot search.", found)
        : here === 1
          ? t("This device searched the 1 encrypted conversation, which the server cannot search: the {messages} messages it holds of them, back to {since}.", found)
          : t("This device searched the {n} encrypted conversations, which the server cannot search: the {messages} messages it holds of them, back to {since}.", found),
    );
    if (results.whole_history_here && results.oldest !== null) said.push(here === 1 ? t("That is all of its history.") : t("That is all of their history."));
  }
  return said.join(" ");
}

/** A day as it reads inside a sentence: "today" and "yesterday" without their capital. */
function since(timestamp: number): string {
  const day = dayLabel(timestamp);
  return day === t("Today") || day === t("Yesterday") ? day.toLowerCase() : day;
}

/** `text` with every word and phrase that was searched for (`marks`, the core's) marked in it. */
function marked(text: string, marks: string[]): ReactNode {
  const words = marks.filter(Boolean);
  if (words.length === 0) return text;
  const escaped = words.map((word) => word.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
  const parts = text.split(new RegExp(`(${escaped.join("|")})`, "gi"));
  // With one group in the pattern, every second part is a match.
  return parts.map((part, index) => (index % 2 === 1 ? <mark key={index}>{part}</mark> : part));
}

/**
 * Two days to search between (from the period's menu), either of which can be left open: the
 * days the period has where it is that already.
 */
function BetweenDays({ period, onChoose }: { period: Filters["period"]; onChoose: (period: Filters["period"]) => void }) {
  const between = period && !("last" in period) && !("year" in period) ? period : undefined;
  const [from, setFrom] = useState(between?.from ?? "");
  const [to, setTo] = useState(between?.to ?? "");
  const today = new Date().toLocaleDateString("sv"); // YYYY-MM-DD, in the user's own time
  return (
    <div className="search-choices">
      <form
        className="between"
        onSubmit={(event) => {
          event.preventDefault();
          if (from || to) onChoose({ from: from || undefined, to: to || undefined });
        }}
      >
        <TextInput kind="date" label={t("From")} value={from} max={to || today} onChange={setFrom} />
        <TextInput kind="date" label={t("To")} value={to} min={from || undefined} max={today} onChange={setTo} />
        <button className="filled" type="submit" disabled={!from && !to}>
          {t("Between these days")}
        </button>
      </form>
    </div>
  );
}
