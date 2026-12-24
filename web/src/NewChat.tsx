import { t } from "./i18n";
import { type FormEvent, useEffect, useState } from "react";
import type { Client, Person, PublicRoom } from "./core";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { localpart } from "./format";
import { ListRow } from "./ListRow";
import { Select } from "./Choices";
import { PeoplePicker } from "./PeoplePicker";
import { RoomPreviewCard } from "./RoomPreview";
import { IconButton } from "./Icon";
import { ErrorText } from "./ErrorText";
import { JoiningView, useJoin } from "./joins";
import { EmptyState } from "./EmptyState";
import { LoadingRows, LoadingView } from "./Loading";
import { TextInput } from "./TextInput";
import { Unfold } from "./Unfold";
import { ADDRESS_INVALID, ADDRESS_TAKEN, roomAddressPart, roomAddressProposal } from "./roomAddress";

/** What the list's "+" offers to start. */
export type Starting = "person" | "room" | "space" | "join";

/** What each is called: in the menu of the "+", and over the dialog it opens. */
export const STARTING: [Starting, string][] = [
  ["person", t("Chat with someone")],
  ["room", t("New room")],
  ["space", t("New space")],
  ["join", t("Join a room")],
];

/**
 * Starting something, as chosen from the list's "+": a conversation with one person, a new room (in a space, if one is chosen), a
 * new space, or joining a room that is there to be joined.
 */
export function NewChat({
  client,
  kind,
  spaces,
  inSpace,
  onClose,
  onOpened,
  onSpace,
}: {
  client: Client;
  kind: Starting;
  /** The spaces the user is in, by ID and name: those of them they may add to are offered. */
  spaces: { id: string; name: string }[];
  /** The space chosen above the list, if one is: a new room goes into it unless changed. */
  inSpace?: string;
  onClose: () => void;
  onOpened: (roomId: string) => void;
  /** Called with a space that was made here, once the list has it. */
  onSpace: (spaceId: string) => void;
}) {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  const [name, setName] = useState("");
  const [invited, setInvited] = useState<Person[]>([]);
  const [encrypted, setEncrypted] = useState(true);
  // A public room, and its address: the part before the colon, made from the name until the
  // user writes one of their own (as Element X proposes one); what the server said of it.
  const [publicRoom, setPublicRoom] = useState(false);
  const [ownAddress, setOwnAddress] = useState<string>();
  const [addressProblem, setAddressProblem] = useState<string>();
  const address = ownAddress ?? roomAddressProposal(name);
  const server = client.userId.slice(client.userId.indexOf(":") + 1);
  // The spaces a room can be put in: asked once.
  const [addable, setAddable] = useState<string[]>([]);
  const [space, setSpace] = useState("");
  useEffect(() => {
    if (kind !== "room") return;
    let current = true;
    client.spacesToAddTo().then(
      (ids) => {
        if (!current) return;
        setAddable(ids);
        if (inSpace && ids.includes(inSpace)) setSpace(inSpace);
      },
      () => undefined,
    );
    return () => {
      current = false;
    };
  }, [client, kind, inSpace]);
  const offered = spaces.filter((s) => addable.includes(s.id));

  // A room is joined to the end also when this is closed on the way (joins.tsx).
  const { joining, join } = useJoin({ onJoined: onOpened, onFailed: setProblem });
  const joinRoom = (address: string, ask: () => Promise<string>) => {
    setProblem(undefined);
    join(address, ask);
  };

  async function open(action: () => Promise<string>) {
    setBusy(true);
    setProblem(undefined);
    setAddressProblem(undefined);
    try {
      onOpened(await action());
    } catch (e) {
      // What was wrong with the address is said beside it, where it is changed.
      const named = e instanceof Error ? e.name : undefined;
      if (named === ADDRESS_TAKEN) setAddressProblem(t("Another room has this address. Choose another."));
      else if (named === ADDRESS_INVALID) setAddressProblem(t("This address cannot be used. Choose another."));
      else setProblem(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  }

  function createRoom(event: FormEvent) {
    event.preventDefault();
    void open(() =>
      client.createRoom({
        name: name.trim() || undefined,
        invite: invited.map((p) => p.user_id),
        encrypted,
        space: space || undefined,
        public: publicRoom,
        address: publicRoom ? address || undefined : undefined,
      }),
    );
  }

  // A new space is not opened as a conversation: it is chosen above the list, once the
  // list has it (onSpace), and its rooms are made from there.
  const [made, setMade] = useState<string>();
  useEffect(() => {
    if (made && spaces.some((s) => s.id === made)) onSpace(made);
  }, [made, spaces, onSpace]);

  async function createSpace(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    setProblem(undefined);
    try {
      setMade(await client.createSpace({ name: name.trim(), invite: invited.map((p) => p.user_id) }));
    } catch (e) {
      setProblem(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  }

  // As on Android: those invited so far, each in a row with the way out, and a fresh
  // field under them for one more; oneself is not offered.
  const inviting = (
    <>
      {invited.length > 0 && (
        <ul className="invited outset" aria-label={t("Invited")}>
          {invited.map((person) => {
            const shown = person.display_name ?? localpart(person.user_id);
            return (
              <li key={person.user_id}>
                <ListRow
                  headline={shown}
                  supporting={person.user_id}
                  leading={{ avatar: { client, id: person.user_id, url: person.avatar_url, name: shown } }}
                  trailing={{
                    control: (
                      <IconButton
                        icon="close"
                        label={t("Do not invite {name}", { name: person.display_name ?? person.user_id })}
                        onClick={() => setInvited((list) => list.filter((p) => p.user_id !== person.user_id))}
                      />
                    ),
                  }}
                />
              </li>
            );
          })}
        </ul>
      )}
      <PeoplePicker
        key={invited.length}
        client={client}
        label={invited.length === 0 ? t("Invite someone (optional)") : t("Invite someone else")}
        exclude={[...invited.map((p) => p.user_id), client.userId]}
        autoFocus={invited.length > 0}
        onPick={(person) => setInvited((list) => [...list, person])}
      />
    </>
  );

  return (
    <Dialog title={STARTING.find(([which]) => which === kind)![1]} onClose={onClose}>
      {problem && <ErrorText text={problem} assertive />}
      {/* While it is made or opened, only that is said, as on Android. */}
      {joining ? (
        <JoiningView joining={joining} />
      ) : busy ? (
        <LoadingView words={kind === "room" || kind === "space" ? t("Creating…") : t("Opening…")} />
      ) : kind === "join" ? (
        <JoinRoom
          client={client}
          busy={busy}
          onJoin={(address) => joinRoom(address, () => client.join(address))}
          onAsk={(address, reason) => joinRoom(address, () => client.knock(address, reason))}
          onOpen={onOpened}
        />
      ) : kind === "person" ? (
        <div className="stack" aria-busy={busy}>
          <PeoplePicker
            client={client}
            label={t("Who do you want to talk to?")}
            exclude={[client.userId]}
            autoFocus
            onPick={(person) => void open(() => client.startDirectChat(person.user_id))}
          />
        </div>
      ) : kind === "space" ? (
        <form className="stack" onSubmit={(e) => void createSpace(e)}>
          <p className="muted small">{t("A space groups rooms. Only those you invite can join it; the rooms you make in it, its members can join.")}</p>
          <TextInput label={t("Space name")} value={name} onChange={setName} placeholder={t("For example: Pottery club")} required autoFocus />
          {inviting}
          {/* The main action, filled as on Android's page: at the dialog's end, not across it. */}
          <span className="dialog-actions">
            <Button kind="filled" type="submit" disabled={!name.trim()}>
              {t("Create space")}
            </Button>
          </span>
        </form>
      ) : (
        <form className="stack" onSubmit={createRoom}>
          <TextInput label={t("Room name")} value={name} onChange={setName} placeholder={t("For example: Weekend plans")} autoFocus />
          {/* The order of Android's: the name, the space, whether it is public (and its address),
              encryption, then who is invited. */}
          {/* A select, as on iOS: the spaces one is in are a list that grows. */}
          {offered.length > 0 && (
            <Select
              label={t("In space")}
              value={space}
              options={[{ value: "", label: t("None") }, ...offered.map((s) => ({ value: s.id, label: s.name || t("Unnamed space") }))]}
              onChange={setSpace}
              supporting={space ? t("Members of the space can join it without being invited.") : undefined}
            />
          )}
          {/* Boxes the whole row ticks, reaching out over the dialog's padding: their box in line with the field. */}
          <ListRow
            className="outset"
            wrap
            leading={{ check: { checked: publicRoom, onChange: setPublicRoom } }}
            headline={t("Public room")}
            supporting={t("Anyone can find it in the server's room directory and join without being invited.")}
          />
          {/* Its address, under it, while it is public: the server's part said, not typed. */}
          <Unfold>
            {publicRoom && (
              <TextInput
                label={t("Address")}
                value={address}
                onChange={(typed) => {
                  setOwnAddress(roomAddressPart(typed));
                  setAddressProblem(undefined);
                }}
                prefix="#"
                suffix={`:${server}`}
                supporting={t("Others can join by this address. It can be left empty.")}
                error={addressProblem}
                urgent
                autoCapitalize="none"
                autoCorrect="off"
                spellCheck={false}
              />
            )}
          </Unfold>
          <ListRow
            className="outset"
            wrap
            leading={{ check: { checked: encrypted, onChange: setEncrypted } }}
            headline={t("End-to-end encrypted")}
            supporting={t("Cannot be turned off later. Only the people in the room can read what is said.")}
          />
          {inviting}
          <span className="dialog-actions">
            <Button kind="filled" type="submit">
              {t("Create room")}
            </Button>
          </span>
        </form>
      )}
    </Dialog>
  );
}

/**
 * Rooms that are there to be joined: those the homeserver lists as public, narrowed down
 * by what is typed, and any room by its address (`#room:server`).
 */
function JoinRoom({
  client,
  busy,
  onJoin,
  onAsk,
  onOpen,
}: {
  client: Client;
  busy: boolean;
  onJoin: (address: string) => void;
  /** For a room that only lets in those who ask: asks, with why if given. */
  onAsk: (address: string, reason?: string) => void;
  onOpen: (roomId: string) => void;
}) {
  const [sought, setSought] = useState("");
  const [server, setServer] = useState("");
  const [rooms, setRooms] = useState<PublicRoom[]>();
  const [problem, setProblem] = useState<string>();
  // Whether the room at the address lets in only those who ask; and why the user asks.
  const [asking, setAsking] = useState(false);
  const [reason, setReason] = useState("");
  const typed = sought.trim();
  // An alias has its server after a colon; a room ID may not (room version 12: `!` and a hash).
  const address = /^(#\S+:\S+|![^\s:]+:\S+|![^\s:]{8,})$/.test(typed) ? typed : undefined;
  // Asked a moment after the typing stops; an answer to an older question is let go.
  useEffect(() => {
    let current = true;
    setProblem(undefined);
    const asking = setTimeout(() => {
      client.publicRooms(address ? undefined : typed || undefined, server.trim() || undefined).then(
        (listed) => current && setRooms(listed),
        (e) => {
          if (!current) return;
          setRooms([]);
          setProblem(e instanceof Error ? e.message : String(e));
        },
      );
    }, 300);
    return () => {
      current = false;
      clearTimeout(asking);
    };
  }, [client, typed, address, server]);

  return (
    <div className="stack" aria-busy={busy}>
      <TextInput label={t("Room name or address")} value={sought} onChange={setSought} placeholder={t("pottery, or #pottery:example.org")} autoFocus />
      <TextInput label={t("On another server (optional)")} value={server} onChange={setServer} placeholder="example.org" inputMode="url" />
      {address && <RoomPreviewCard client={client} address={address} onSeen={(preview) => setAsking(preview?.access === "asking")} />}
      {address && asking && (
        <TextInput label={t("Why you ask (optional)")} value={reason} onChange={setReason} />
      )}
      {address && (
        <span className="dialog-actions">
          <Button kind="filled" disabled={busy} onClick={() => (asking ? onAsk(address, reason.trim() || undefined) : onJoin(address))}>
            {asking ? t("Ask to join") : busy ? t("Joining…") : t("Join {address}", { address })}
          </Button>
        </span>
      )}
      {problem && <ErrorText text={problem} assertive />}
      {!address &&
        (rooms === undefined ? (
          <LoadingRows className="outset" shape="three-line" words={t("Looking for public rooms…")} />
        ) : rooms.length === 0 ? (
          !problem && <EmptyState text={typed ? t("No public room by that name.") : t("This server lists no public rooms.")} />
        ) : (
          // Each a row of two lines, its picture in line with the fields and the title; a
          // topic is a third line, cut short on its own, so that a long address cannot push
          // it out.
          <ul className="public-rooms outset" aria-label={t("Public rooms")}>
            {rooms.map((room) => {
              const name = room.name ?? room.alias ?? room.id;
              return (
                <li key={room.id}>
                  <ListRow
                    headline={name}
                    supporting={`${room.members === 1 ? t("1 person") : t("{n} people", { n: room.members })}${room.alias ? ` · ${room.alias}` : ""}`}
                    thirdLine={room.topic || undefined}
                    leading={{ avatar: { client, id: room.id, url: room.avatar_url, name } }}
                    trailing={{
                      control: room.joined ? (
                        <button type="button" className="link" aria-label={t("Open: {name}", { name })} onClick={() => onOpen(room.id)}>
                          {t("Open")}
                        </button>
                      ) : (
                        // Joining, the main thing to do here: filled.
                        <button className="filled" type="button" disabled={busy} aria-label={t("Join: {name}", { name })} onClick={() => onJoin(room.alias ?? room.id)}>
                          {t("Join")}
                        </button>
                      ),
                    }}
                  />
                </li>
              );
            })}
          </ul>
        ))}
    </div>
  );
}
