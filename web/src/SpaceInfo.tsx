import { type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { suspendedWords, useSuspended } from "./account";
import { Button } from "./Button";
import { copyWhenReady } from "./clipboard";
import type { Client, JoinRequest, PublicRoom, RoomDetails, RoomSummary, SpaceHome } from "./core";
import { ConfirmDialog, Dialog } from "./Dialog";
import { EmptyState } from "./EmptyState";
import { ErrorText, errorWords } from "./ErrorText";
import { t } from "./i18n";
import { useJoin } from "./joins";
import { JoinRequestsDialog } from "./Knocking";
import { ALL_CONVERSATIONS, GROUP_ROOMS, useScopedRooms } from "./known-rooms";
import { ListRow } from "./ListRow";
import { LoadingInline, LoadingRows } from "./Loading";
import { pictureId } from "./hue";
import { OwnPicture } from "./OwnPicture";
import { PersonPanel } from "./PersonPanel";
import { ChangePicture, EditRoom, FoldedTopic, HeadAction, PeoplePage } from "./RoomDetails";
import { PacksPage, SpacePacksRow } from "./RoomPacks";
import { RoomSettingsSection } from "./RoomSettings";
import { InviteForm } from "./RoomView";
import { SectionHeader } from "./SectionHeader";
import { SpaceRoom } from "./SpaceRoom";
import { SearchField } from "./TextInput";
import { Toast, useToasts } from "./Toast";

// A space looked at closely, in a dialog over the list: what it is, its rooms and the spaces
// inside it, to open, join or go into; and behind that, for a space the user is in, its people,
// and how it is run. As Android's ui/SpaceInfo.kt and iOS's SpaceInfo.swift. Going into a
// space inside it leaves the space chosen above the list as it is.
//
// The names and topics of rooms on other servers are those servers' choice: the core has cut
// them to a length and taken out what would turn the words around them (spaces.rs), and they are
// shown as text.

/** How many placeholder rows stand for a space's rooms while they come. */
const ROOMS_WAITING = 3;

type Page = "home" | "people" | "person" | "settings" | "security" | "roles" | "rooms" | "packs";

/** One page of the way walked: which space, what of it, and what was known of it on the page before. */
interface Place {
  id: string;
  page: Page;
  known?: PublicRoom;
  userId?: string;
}

/** What has been read of a space so far, kept while the dialog is open: going back to it shows it at once. */
interface Read {
  home?: SpaceHome;
}

export function SpaceInfo({
  client,
  space,
  spaces,
  onOpenRoom,
  onLeave,
  onChanged,
  onClose,
}: {
  client: Client;
  /** The space it opens on. */
  space: RoomSummary;
  /** The spaces the user is in, as far as the list has them. */
  spaces: RoomSummary[];
  onOpenRoom: (roomId: string) => void;
  /** Asks whether to leave a space (LeaveSpace.tsx). */
  onLeave: (space: RoomSummary) => void;
  /** Called when what a space holds was changed here. */
  onChanged: () => void;
  onClose: () => void;
}) {
  const [path, setPath] = useState<Place[]>([{ id: space.id, page: "home" }]);
  const [moved, setMoved] = useState<"deeper" | "back">();
  const read = useRef(new Map<string, Read>());
  const { shown, say } = useToasts();
  // Those of the spaces on the way here that the user is in, as they are now. (Not from the list
  // behind the dialog, which may not have come to all of them.)
  const walked = [...new Set(path.map((place) => place.id))].join(" ");
  const ids = useMemo(() => walked.split(" "), [walked]);
  const { list } = useScopedRooms(client, true, ALL_CONVERSATIONS, ids);
  const [mine, setMine] = useState(spaces);
  useEffect(() => {
    if (list) setMine(list.rooms.filter((r) => r.is_space && r.membership === "joined"));
  }, [list]);
  // The pages behind a space's own are for those in it: left elsewhere meanwhile, its own page stays.
  const isIn = (id: string) => mine.some((s) => s.id === id);
  const reachable = path.filter((place) => place.page === "home" || isIn(place.id));
  const here = reachable[reachable.length - 1] ?? path[0]!;
  const joined = mine.find((s) => s.id === here.id) ?? (here.id === space.id ? space : undefined);
  const go = (place: Omit<Place, "id"> & { id?: string }) => {
    setMoved("deeper");
    setPath([...reachable, { id: here.id, ...place }]);
  };
  const nameOf = (place: Place) => mine.find((s) => s.id === place.id)?.name || place.known?.name || place.known?.alias || t("Unnamed space");
  const name = nameOf(here);
  const before = reachable[reachable.length - 2];
  const titles: Record<Page, string> = {
    home: t("Space info"),
    people: t("People"),
    person: t("People"),
    settings: t("Space settings"),
    security: t("Security & privacy"),
    roles: t("Roles & permissions"),
    rooms: t("Rooms in this space"),
    packs: t("Emoji and stickers"),
  };
  const [told, setDetails] = useState<RoomDetails>();
  // (Not those of the space on the page before.)
  const details = told?.id === here.id ? told : undefined;
  const joinedId = joined?.id;
  useEffect(() => {
    setDetails(undefined);
    return joinedId === undefined ? undefined : client.onRoomDetails(joinedId, setDetails);
  }, [client, joinedId]);
  const waiting = <LoadingInline words={t("Loading…")} />;
  // A space can hold one it is in itself: that one is not offered again on the way down.
  const above = new Set(reachable.filter((place) => place.page === "home").map((place) => place.id));
  const key = `${reachable.length} ${here.id} ${here.page}`;
  return (
    <Dialog
      title={titles[here.page]}
      page={key}
      back={
        before && {
          label: t("Back to {name}", { name: before.page === "home" ? nameOf(before) : titles[before.page] }),
          onClick: () => {
            setMoved("back");
            setPath(reachable.slice(0, -1));
          },
        }
      }
      onClose={onClose}
    >
      <div key={key} className={["room-info-page space-page", moved ?? ""].join(" ")}>
        {here.page === "home" ? (
          <HomePage
            client={client}
            id={here.id}
            joined={joined}
            known={here.known}
            details={details}
            read={read.current}
            above={above}
            onGo={go}
            onOpenRoom={onOpenRoom}
            onLeave={onLeave}
            onChanged={onChanged}
            onSaid={say}
          />
        ) : !joined || !details ? (
          waiting
        ) : here.page === "people" ? (
          <PeoplePage client={client} details={details} space onPerson={(userId) => go({ page: "person", userId })} />
        ) : here.page === "person" ? (
          <PersonPanel client={client} room={joined} userId={here.userId!} space onOpenRoom={onOpenRoom} />
        ) : here.page === "settings" ? (
          <SettingsPage client={client} space={joined} name={name} details={details} onGo={go} />
        ) : here.page === "rooms" ? (
          <RoomsPage client={client} space={joined} name={name} details={details} read={read.current} onChanged={onChanged} onSaid={say} />
        ) : here.page === "packs" ? (
          <PacksPage client={client} roomId={joined.id} space />
        ) : (
          <RoomSettingsSection client={client} roomId={joined.id} part={here.page} space />
        )}
      </div>
      {/* (Over the whole window: the dialog scrolls.) */}
      <div className="over-all">
        <Toast shown={shown} />
      </div>
    </Dialog>
  );
}

type Go = (place: Omit<Place, "id"> & { id?: string }) => void;

/** The page of a space: what it is, the ways to its other pages, and what it holds. */
function HomePage({
  client,
  id,
  joined,
  known,
  details,
  read,
  above,
  onGo,
  onOpenRoom,
  onLeave,
  onChanged,
  onSaid,
}: {
  client: Client;
  id: string;
  /** The space among those the user is in. */
  joined?: RoomSummary;
  /** What the space it is in says of it. */
  known?: PublicRoom;
  details?: RoomDetails;
  read: Map<string, Read>;
  above: ReadonlySet<string>;
  onGo: Go;
  onOpenRoom: (roomId: string) => void;
  onLeave: (space: RoomSummary) => void;
  onChanged: () => void;
  onSaid: (text: string) => void;
}) {
  const suspended = useSuspended();
  const { home, loading, problem, next, anew } = useSpaceHome(client, id, read);
  const mayAdd = useMayList(client, id, details);
  const [doing, setDoing] = useState<"invite" | "add" | "requests">();
  const [failed, setFailed] = useState<string>();
  const [requests, setRequests] = useState<JoinRequest[]>([]);
  const isIn = joined !== undefined;
  useEffect(() => {
    setRequests([]);
    return isIn ? client.onJoinRequests(id, setRequests) : undefined;
  }, [client, id, isIn]);
  const { joining, join } = useJoin({ inList: true, onJoined: () => anew(), onFailed: setFailed });

  const seen = home?.space ?? known;
  const name = joined?.name || seen?.name || seen?.alias || t("Unnamed space");
  const topic = details ? details.topic : (joined?.topic ?? seen?.topic);
  const address = details ? details.address : seen?.alias;
  const members = joined?.member_count ?? seen?.members;
  const mayLetIn = (details?.joining === "asking" || details?.joining === "asking_or_space_members") && details.can_invite && !suspended;
  const access = details && ACCESS[details.joining];

  // Shared through what the browser offers for it, where that is something; else copied. The
  // link, made as the page opens: the browser's sharing must be asked while the click is
  // answered (Safari). As a room's info has it.
  const [link, setLink] = useState<string>();
  useEffect(() => {
    let current = true;
    setLink(undefined);
    if (isIn) client.roomLink(id).then((made) => current && setLink(made), () => undefined);
    return () => {
      current = false;
    };
  }, [client, id, isIn, address]);
  const copy = (words: Promise<string>, said: string) => {
    setFailed(undefined);
    copyWhenReady(words).then(
      () => onSaid(said),
      (e) => setFailed(e instanceof Error ? e.message : t("The text could not be copied.")),
    );
  };
  const copyLink = () => copy(client.roomLink(id), t("Link copied."));
  const share = () => {
    if (!link || typeof navigator.share !== "function") return copyLink();
    setFailed(undefined);
    navigator.share({ title: name, url: link }).catch((e: unknown) => {
      // (Put away again by the user: nothing to say.)
      if (e instanceof DOMException && e.name === "AbortError") return;
      copyLink();
    });
  };

  return (
    <>
      <div className="room-info-head">
        <OwnPicture client={client} id={id} url={details ? details.avatar_url : (joined?.avatar_url ?? seen?.avatar_url)} name={name} />
        <h3>{name}</h3>
        {address && (
          <button type="button" className="muted small room-info-address" title={t("Copy")} onClick={() => copy(Promise.resolve(address), t("Address copied."))}>
            {address}
          </button>
        )}
        {topic && <FoldedTopic topic={topic} />}
        {members !== undefined && (
          <p>
            {members === 1 ? t("1 person") : t("{n} people", { n: members })}
            {access && ` · ${access}`}
          </p>
        )}
      </div>
      {joined ? (
        <div className="room-info-actions" role="group" aria-label={t("Space actions")}>
          <HeadAction icon="share" label={t("Share")} onClick={share} />
          {details?.can_invite && !suspended && <HeadAction icon="invite" label={t("Invite")} onClick={() => setDoing("invite")} />}
          {mayAdd && <HeadAction icon="plus" label={t("Add a room")} onClick={() => setDoing("add")} />}
        </div>
      ) : (
        <div className="space-join">
          <Button
            kind="filled"
            disabled={joining !== undefined || suspended}
            title={suspended ? suspendedWords() : undefined}
            onClick={() => {
              setFailed(undefined);
              join(name, () => client.join(id));
            }}
          >
            {joining ? t("Joining…") : t("Join space")}
          </Button>
        </div>
      )}
      {failed && <ErrorText text={failed} assertive />}
      {joined && (
        <nav className="outset" aria-label={t("Space info")}>
          <ListRow
            headline={details?.members_complete ? t("People ({size})", { size: details.members.length }) : t("People")}
            leading={{ icon: "people" }}
            trailing="chevron"
            onClick={() => onGo({ page: "people" })}
          />
          {mayLetIn && (
            <ListRow headline={t("Requests to join")} leading={{ icon: "invite" }} trailing={requests.length > 0 ? { chevron: String(requests.length) } : "chevron"} onClick={() => setDoing("requests")} />
          )}
          <SpacePacksRow client={client} spaceId={id} onOpen={() => onGo({ page: "packs" })} />
          <ListRow headline={t("Space settings")} leading={{ icon: "settings" }} trailing="chevron" onClick={() => onGo({ page: "settings" })} />
          <ListRow headline={t("Leave space")} leading={{ icon: "leave" }} danger onClick={() => onLeave(joined)} />
        </nav>
      )}
      <Held
        client={client}
        home={home}
        above={above}
        onInto={(child) => onGo({ id: child.id, page: "home", known: child })}
        room={(room, isIn) => <SpaceRoom client={client} room={room} joined={isIn} detailed onOpen={() => onOpenRoom(room.id)} onJoined={onOpenRoom} onFailed={setFailed} />}
      />
      <HeldEnd home={home} loading={loading} problem={problem} next={next} />
      {doing === "invite" && (
        <Dialog title={t("Invite to {name}", { name })} onClose={() => setDoing(undefined)}>
          <InviteForm
            client={client}
            roomId={id}
            onInvited={(who) => {
              setDoing(undefined);
              onSaid(t("Invited {who}.", { who }));
            }}
          />
        </Dialog>
      )}
      {doing === "requests" && <JoinRequestsDialog client={client} roomId={id} requests={requests} keptWhenEmpty onClose={() => setDoing(undefined)} />}
      {doing === "add" && mayAdd && (
        <AddRoom
          client={client}
          spaceId={id}
          spaceName={name}
          onClose={() => setDoing(undefined)}
          onAdded={() => {
            setDoing(undefined);
            onSaid(t("Room added."));
            anew();
            onChanged();
          }}
        />
      )}
    </>
  );
}

/** Who may join a space, in a few words after how many are in it. */
const ACCESS: Record<RoomDetails["joining"], string | undefined> = {
  invited: t("Invite only"),
  anyone: t("Open to anyone"),
  asking: t("Anyone may ask to join"),
  space_members: undefined,
  asking_or_space_members: undefined,
  other: undefined,
};

/**
 * What a space holds, a part at a time. `next` asks for the first part, the one after what is
 * there, or the one that failed once more; `anew` for all of it again, what is there staying
 * until it comes.
 */
function useSpaceHome(client: Client, id: string, read: Map<string, Read>) {
  const [home, setHome] = useState(() => read.get(id)?.home);
  const [loading, setLoading] = useState(false);
  const [problem, setProblem] = useState<string>();
  // Which asking is the last one: the answers to those before it are dropped.
  const asked = useRef(0);
  // Whether the next part failed: failing again, the space is read anew, as what was read of it
  // is not kept for ever (`space_home` in spaces.rs).
  const failing = useRef(false);
  const ask = useCallback(
    (sofar: SpaceHome | undefined) => {
      const mine = ++asked.current;
      setLoading(true);
      setProblem(undefined);
      client.spaceHome(id, sofar?.more ?? undefined).then(
        (part) => {
          if (mine !== asked.current) return;
          const now = sofar ? { ...part, space: sofar.space, rooms: [...sofar.rooms, ...part.rooms], subspaces: [...sofar.subspaces, ...part.subspaces] } : part;
          failing.current = false;
          read.set(id, { home: now });
          setHome(now);
          setLoading(false);
        },
        (e) => {
          if (mine !== asked.current) return;
          setProblem(errorWords(e));
          setLoading(false);
        },
      );
    },
    [client, id, read],
  );
  const anew = useCallback(() => ask(undefined), [ask]);
  const next = useCallback(() => {
    if (problem !== undefined && failing.current) return ask(undefined);
    failing.current = problem !== undefined;
    ask(home);
  }, [ask, home, problem]);
  useEffect(() => {
    if (!read.get(id)?.home) ask(undefined);
    return () => {
      asked.current++;
    };
  }, [ask, id, read]);
  return { home, loading, problem, next, anew };
}

/** The spaces inside a space, then its rooms, each under its header. */
function Held({
  client,
  home,
  above,
  onInto,
  room,
}: {
  client: Client;
  home?: SpaceHome;
  /** The spaces on the way here, which are not offered again. */
  above: ReadonlySet<string>;
  onInto: (child: PublicRoom) => void;
  /** A room's row; whether the user is in it, as it is now. */
  room: (room: PublicRoom, joined: boolean) => ReactNode;
}) {
  // Joined or left meanwhile, here or on another device: the row follows.
  const ids = useMemo(() => home?.rooms.map((r) => r.id), [home]);
  const { list, watch } = useScopedRooms(client, ids !== undefined && ids.length > 0, ALL_CONVERSATIONS, ids);
  useEffect(() => {
    if (list?.has_more) watch.current?.showMore();
  }, [list, watch]);
  const standing = new Map(list?.rooms.map((r) => [r.id, r.membership === "joined"]));
  if (!home) return null;
  const subspaces = home.subspaces.filter((s) => !above.has(s.id));
  return (
    <>
      {subspaces.length > 0 && (
        <section className="outset">
          <SectionHeader title={t("Spaces")} count={home.more ? undefined : subspaces.length} />
          <ul className="space-rooms" aria-label={t("Spaces in this space")}>
            {subspaces.map((s) => {
              const name = s.name ?? s.alias ?? s.id;
              return (
                <li key={s.id}>
                  <ListRow
                    headline={name}
                    supporting={s.members === 1 ? t("1 person") : t("{n} people", { n: s.members })}
                    leading={{ avatar: { client, id: s.id, url: s.avatar_url, name } }}
                    trailing="chevron"
                    onClick={() => onInto(s)}
                  />
                </li>
              );
            })}
          </ul>
        </section>
      )}
      {home.rooms.length > 0 ? (
        <section className="outset">
          <SectionHeader title={t("Rooms")} count={home.more ? undefined : home.rooms.length} />
          <ul className="space-rooms" aria-label={t("Rooms")}>
            {home.rooms.map((r) => (
              // (Until all of the user's own have come, a room that is not among them may still be.)
              <li key={r.id}>{room(r, standing.get(r.id) ?? ((!list || list.has_more) && r.joined))}</li>
            ))}
          </ul>
        </section>
      ) : (
        !home.more && subspaces.length === 0 && <EmptyState text={t("No rooms in this space.")} />
      )}
    </>
  );
}

/** The end of what a space holds: that it is being asked for, that it failed, or the way to more, which is gone as soon as it comes into sight. */
function HeldEnd({ home, loading, problem, next }: { home?: SpaceHome; loading: boolean; problem?: string; next: () => void }) {
  const end = useRef<HTMLButtonElement>(null);
  const more = !loading && problem === undefined && home?.more != null;
  useEffect(() => {
    const button = end.current;
    if (!more || !button || typeof IntersectionObserver === "undefined") return;
    const observer = new IntersectionObserver((seen) => {
      if (seen.some((entry) => entry.isIntersecting)) next();
    });
    observer.observe(button);
    return () => observer.disconnect();
  }, [more, next]);
  if (problem !== undefined) return <ErrorText text={problem} onRetry={next} />;
  if (loading) return home ? <LoadingInline words={t("Loading rooms…")} /> : <LoadingRows className="outset" count={ROOMS_WAITING} words={t("Loading rooms…")} />;
  if (!more) return null;
  return (
    <button ref={end} type="button" className="link more" onClick={next}>
      {t("Show more rooms")}
    </button>
  );
}

/** Whether the user may list rooms in a space and take them out: asked again as the space changes. */
function useMayList(client: Client, id: string, details?: RoomDetails): boolean {
  const suspended = useSuspended();
  const [may, setMay] = useState(false);
  useEffect(() => {
    if (!details) return setMay(false);
    let current = true;
    client.spacesToAddTo().then(
      (ids) => current && setMay(ids.includes(id)),
      () => current && setMay(false),
    );
    return () => {
      current = false;
    };
  }, [client, id, details]);
  return may && !suspended;
}

/** How a space is run: its picture, name and topic, and the ways to who may join, who may do what, and its rooms. */
function SettingsPage({ client, space, name, details, onGo }: { client: Client; space: RoomSummary; name: string; details: RoomDetails; onGo: Go }) {
  const suspended = useSuspended();
  const mayAdd = useMayList(client, space.id, details);
  const [editing, setEditing] = useState(false);
  const mayEdit = (details.can_rename || details.can_change_topic) && !suspended;
  return (
    <>
      <div className="room-info-head">
        <OwnPicture client={client} id={space.id} url={details.avatar_url} name={name} />
        {details.can_set_picture && !suspended && <ChangePicture client={client} roomId={space.id} />}
        <h3>{name}</h3>
        {details.topic && <FoldedTopic topic={details.topic} />}
      </div>
      <div className="outset">
        {mayEdit && <ListRow headline={t("Name and topic")} leading={{ icon: "edit" }} trailing="chevron" onClick={() => setEditing(true)} />}
        <ListRow headline={t("Security & privacy")} leading={{ icon: "lock" }} trailing="chevron" onClick={() => onGo({ page: "security" })} />
        <ListRow headline={t("Roles & permissions")} leading={{ icon: "shield" }} trailing="chevron" onClick={() => onGo({ page: "roles" })} />
        {mayAdd && <ListRow headline={t("Rooms in this space")} leading={{ icon: "room" }} trailing="chevron" onClick={() => onGo({ page: "rooms" })} />}
      </div>
      {editing && mayEdit && <EditRoom client={client} roomId={space.id} details={details} space onDone={() => setEditing(false)} />}
    </>
  );
}

/** What a space holds, to take out of it; and the way to put a room in it. */
function RoomsPage({
  client,
  space,
  name,
  details,
  read,
  onChanged,
  onSaid,
}: {
  client: Client;
  space: RoomSummary;
  name: string;
  details: RoomDetails;
  read: Map<string, Read>;
  onChanged: () => void;
  onSaid: (text: string) => void;
}) {
  const { home, loading, problem, next, anew } = useSpaceHome(client, space.id, read);
  const may = useMayList(client, space.id, details);
  const [adding, setAdding] = useState(false);
  const [taking, setTaking] = useState<PublicRoom>();
  const called = (room: PublicRoom) => room.name ?? room.alias ?? room.id;
  const changed = (said: string) => {
    onSaid(said);
    anew();
    onChanged();
  };
  const held: [string, PublicRoom[]][] = home
    ? [
        [t("Spaces"), home.subspaces],
        [t("Rooms"), home.rooms],
      ]
    : [];
  return (
    <>
      {may && <ListRow className="outset" headline={t("Add a room")} leading={{ icon: "plus" }} trailing="chevron" onClick={() => setAdding(true)} />}
      {held
        .filter(([, rooms]) => rooms.length > 0)
        .map(([title, rooms]) => (
          <section key={title} className="outset">
            <SectionHeader title={title} count={home?.more ? undefined : rooms.length} />
            <ul className="space-rooms" aria-label={title}>
              {rooms.map((room) => (
                <li key={room.id}>
                  <ListRow
                    headline={called(room)}
                    supporting={room.alias ?? (room.members === 1 ? t("1 person") : t("{n} people", { n: room.members }))}
                    leading={{ avatar: { client, id: room.id, url: room.avatar_url, name: called(room) } }}
                    trailing={
                      may
                        ? {
                            control: (
                              <Button kind="text" danger aria-label={t("Take out: {name}", { name: called(room) })} onClick={() => setTaking(room)}>
                                {t("Take out")}
                              </Button>
                            ),
                          }
                        : undefined
                    }
                  />
                </li>
              ))}
            </ul>
          </section>
        ))}
      {home && !home.more && home.rooms.length + home.subspaces.length === 0 && <EmptyState text={t("No rooms in this space.")} />}
      <HeldEnd home={home} loading={loading} problem={problem} next={next} />
      {adding && may && (
        <AddRoom
          client={client}
          spaceId={space.id}
          spaceName={name}
          onClose={() => setAdding(false)}
          onAdded={() => {
            setAdding(false);
            changed(t("Room added."));
          }}
        />
      )}
      {taking && may && (
        <ConfirmDialog
          title={t("Take {room} out of {space}?", { room: called(taking), space: name })}
          text={t("It stays as it is, and everyone in it stays in it. It is no longer found through this space.")}
          action={t("Take out")}
          busyAction={t("Taking out…")}
          onCancel={() => setTaking(undefined)}
          onConfirm={() =>
            client.removeRoomFromSpace(space.id, taking.id).then(() => {
              setTaking(undefined);
              changed(t("Taken out of the space."));
            })
          }
        />
      )}
    </>
  );
}

/** A room the user is in, chosen by name from all of them, to list in a space. Not those the space holds already, also deeper down. */
function AddRoom({ client, spaceId, spaceName, onClose, onAdded }: { client: Client; spaceId: string; spaceName: string; onClose: () => void; onAdded: () => void }) {
  const [sought, setSought] = useState("");
  const { list, watch } = useScopedRooms(client, true, GROUP_ROOMS, undefined, sought.trim());
  const [held, setHeld] = useState<Set<string>>();
  const [failed, setFailed] = useState<string>();
  const [attempt, setAttempt] = useState(0);
  const [chosen, setChosen] = useState<RoomSummary>();
  useEffect(() => {
    let current = true;
    setFailed(undefined);
    client.spaceRooms(spaceId).then(
      (rooms) => current && setHeld(new Set(rooms.map((r) => r.id))),
      (e) => current && setFailed(errorWords(e)),
    );
    return () => {
      current = false;
    };
  }, [client, spaceId, attempt]);
  const choices = held && list?.rooms.filter((r) => r.membership === "joined" && !r.is_direct && !r.is_space && !r.replaced_by && !held.has(r.id));
  const name = (room: RoomSummary) => room.name || t("Unnamed room");
  return (
    <Dialog title={t("Add a room")} onClose={onClose}>
      <SearchField autoFocus value={sought} onChange={setSought} placeholder={t("Search rooms")} />
      {failed ? (
        <ErrorText text={failed} onRetry={() => setAttempt((n) => n + 1)} />
      ) : !choices ? (
        <LoadingInline words={t("Loading rooms…")} />
      ) : (
        <>
          {choices.length > 0 && (
            <ul className="forward-to outset" aria-label={t("Rooms")}>
              {choices.map((room) => (
                <li key={room.id}>
                  <ListRow
                    headline={name(room)}
                    supporting={room.member_count === 1 ? t("1 person") : t("{n} people", { n: room.member_count })}
                    leading={{ avatar: { client, id: pictureId(room), url: room.avatar_url, name: name(room) } }}
                    onClick={() => setChosen(room)}
                  />
                </li>
              ))}
            </ul>
          )}
          {list?.has_more ? (
            <button type="button" className="link more" onClick={() => watch.current?.showMore()}>
              {t("Show more rooms")}
            </button>
          ) : (
            choices.length === 0 && <EmptyState text={sought.trim() ? t("No room with that name.") : t("No rooms to add.")} />
          )}
        </>
      )}
      {chosen && (
        <ConfirmDialog
          title={t("Add {room} to {space}?", { room: name(chosen), space: spaceName })}
          text={t("People who can see this space may discover the room. Who can join stays the same.")}
          action={t("Add")}
          busyAction={t("Adding…")}
          danger={false}
          onCancel={() => setChosen(undefined)}
          onConfirm={() => client.addRoomToSpace(spaceId, chosen.id).then(onAdded)}
        />
      )}
    </Dialog>
  );
}
