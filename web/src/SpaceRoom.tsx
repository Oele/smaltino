import { suspendedWords, useSuspended } from "./account";
import { Button } from "./Button";
import type { Client, PublicRoom } from "./core";
import { t } from "./i18n";
import { useJoin } from "./joins";
import { ListRow } from "./ListRow";

/**
 * One of a space's rooms: what it is, and at its end the way in; or, on the space's own page
 * where they are in it already (`joined`), the way to it. As Android's and iOS's.
 */
export function SpaceRoom({
  client,
  room,
  joined = false,
  detailed = false,
  onOpen,
  onJoined,
  onFailed,
}: {
  client: Client;
  room: PublicRoom;
  joined?: boolean;
  /** With what it is about, on a line of its own. */
  detailed?: boolean;
  onOpen?: () => void;
  onJoined: (roomId: string) => void;
  onFailed: (words: string) => void;
}) {
  const suspended = useSuspended();
  const { joining, join } = useJoin({ inList: true, onJoined, onFailed });
  const name = room.name ?? room.alias ?? room.id;
  return (
    <ListRow
      headline={name}
      wrap={joining?.long}
      supporting={
        joining?.long
          ? t("Joining a large room can take minutes. You don't have to wait: the room comes into your list by itself.")
          : room.members === 1
            ? t("1 person")
            : t("{n} people", { n: room.members })
      }
      thirdLine={(detailed && !joining?.long && room.topic) || undefined}
      leading={{ avatar: { client, id: room.id, url: room.avatar_url, name } }}
      trailing={{
        // Joining, the main thing to do here: filled, wherever a room is offered to join.
        control: joined && !joining ? (
          <Button kind="text" aria-label={t("Open: {name}", { name })} onClick={onOpen}>
            {t("Open")}
          </Button>
        ) : (
          <button
            type="button"
            className="filled"
            disabled={joining !== undefined || suspended}
            title={suspended ? suspendedWords() : undefined}
            aria-label={joining ? undefined : t("Join: {name}", { name })}
            // (By its ID, for which the core has the ways in: its address is what the room says of
            // itself, and may lead elsewhere.)
            onClick={() => join(name, () => client.join(room.id))}
          >
            {joining ? t("Joining…") : t("Join")}
          </button>
        ),
      }}
    />
  );
}
