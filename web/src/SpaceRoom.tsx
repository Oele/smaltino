import { suspendedWords, useSuspended } from "./account";
import type { Client, PublicRoom } from "./core";
import { t } from "./i18n";
import { useJoin } from "./joins";
import { ListRow } from "./ListRow";

/** One of a space's rooms that the user is not in: what it is, and the way in at its end. As Android's and iOS's. */
export function SpaceRoom({ client, room, onJoined, onFailed }: { client: Client; room: PublicRoom; onJoined: (roomId: string) => void; onFailed: (words: string) => void }) {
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
      leading={{ avatar: { client, id: room.id, url: room.avatar_url, name } }}
      trailing={{
        // Joining, the main thing to do here: filled, wherever a room is offered to join.
        control: (
          <button
            type="button"
            className="filled"
            disabled={joining !== undefined || suspended}
            title={suspended ? suspendedWords() : undefined}
            aria-label={joining ? undefined : t("Join: {name}", { name })}
            onClick={() => join(name, () => client.join(room.alias ?? room.id))}
          >
            {joining ? t("Joining…") : t("Join")}
          </button>
        ),
      }}
    />
  );
}
