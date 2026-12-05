import { t } from "./i18n";
import { useContext, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { Client, ImagePack, Reaction } from "./core";
import { Dialog } from "./Dialog";
import { localpart } from "./format";
import { RoomContext } from "./LinkCard";
import { ListRow } from "./ListRow";
import { ReactionKey, reactionName } from "./PackPicture";

// Who gave which reaction to a message, as on Android (MessageActions.kt, `ReactionsList`)
// and iOS (MessageActions.swift): a dialog with tabs, "All" first and then one for each
// reaction in the message's order, each with how many gave it.
// "All" has a row for each reaction of each person: the reaction as large as a picture at
// the row's start, where a person's picture stands elsewhere, the person's name and under it
// what the reaction is called. A reaction's own tab lists who gave it as people are listed
// everywhere: their picture, their name and their address. One's own is marked "You", as
// the room's people are; a click on someone leads to who it is.
//
// The dialog stays as high whichever tab is open (asked 2026-12-01: it jumped between them):
// as high as "All" needs, its longest list, up to as high as a dialog may be, from the moment
// it opens. A reaction's tab keeps the room "All" had, its rows at the top; a list longer than
// there is room for scrolls under the title and the tabs. As on Android and iOS.

/** Unicode's names of the emoji (emoji-data.ts, which the picker reads too), read once. */
let emojiNames: Promise<Map<string, string>> | undefined;

/** An emoji with and without its variation selector is the same emoji. */
const plain = (emoji: string) => emoji.replaceAll("️", "");

/**
 * What each reaction is called: an emoji by its name in Unicode's tables, an emoji of the
 * room's own (a picture) by its `:name:` in a pack the room or the user has, and otherwise
 * as `reactionName` says it.
 */
function useReactionNames(client: Client, keys: string[]): Map<string, string> {
  const roomId = useContext(RoomContext);
  const [names, setNames] = useState(() => new Map<string, string>());
  const wanted = keys.join("\n");
  useEffect(() => {
    let current = true;
    const custom = keys.some((key) => key.startsWith("mxc://"));
    emojiNames ??= import("./emoji-data").then(
      (data) => new Map(data.EMOJI.flatMap((group) => group.emoji.map(([emoji, name]) => [plain(emoji), name] as const))),
    );
    const packs: Promise<ImagePack[]> = custom && roomId ? client.emoticonPacks(roomId).catch(() => []) : Promise.resolve([]);
    Promise.all([emojiNames, packs]).then(([named, packs]) => {
      if (!current) return;
      const byUrl = new Map<string, string>();
      for (const pack of packs) for (const image of pack.images) if (!byUrl.has(image.url)) byUrl.set(image.url, `:${image.name}:`);
      setNames(new Map(keys.map((key) => [key, key.startsWith("mxc://") ? (byUrl.get(key) ?? reactionName(key)) : (named.get(plain(key)) ?? key)])));
    });
    return () => {
      current = false;
    };
    // (`wanted` is `keys` as one value.)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [client, roomId, wanted]);
  return names;
}

export function WhoReacted({
  client,
  reactions,
  onPerson,
  onClose,
}: {
  client: Client;
  reactions: Reaction[];
  onPerson: (userId: string) => void;
  onClose: () => void;
}) {
  // The reaction whose tab is open; none for "All". (One taken back while the dialog is open
  // leaves "All" open.)
  const [open, setOpen] = useState<string>();
  const shown = reactions.find((reaction) => reaction.key === open);
  const names = useReactionNames(
    client,
    reactions.map((reaction) => reaction.key),
  );
  const nameOf = (key: string) => names.get(key) ?? reactionName(key);
  const all = reactions.reduce((sum, reaction) => sum + reaction.by.length, 0);
  const own = (userId: string) => (userId === client.userId ? { meta: t("You") } : undefined);
  // How high the list is held: as high as "All"'s, as last laid out (a ResizeObserver sees
  // the layout's size, unmoved by the dialog's rising in), or a reaction's own where that is
  // higher (one more gave it since "All" was open). A reaction's tab is held to it.
  const list = useRef<HTMLUListElement>(null);
  const [listHigh, setListHigh] = useState<number>();
  const onAll = !shown;
  useLayoutEffect(() => {
    const listed = list.current;
    if (!listed) return;
    const watching = new ResizeObserver(([seen]) => {
      const high = seen!.borderBoxSize[0]!.blockSize;
      setListHigh((held) => (onAll || held === undefined ? high : Math.max(held, high)));
    });
    watching.observe(listed);
    return () => watching.disconnect();
  }, [onAll]);
  return (
    <Dialog title={t("Reactions")} onClose={onClose}>
      <div className="tabs reaction-tabs" role="tablist" aria-label={t("Reactions")}>
        <button type="button" role="tab" aria-selected={!shown} onClick={() => setOpen(undefined)}>
          {t("All")} {all}
        </button>
        {reactions.map((reaction) => (
          <button
            key={reaction.key}
            type="button"
            role="tab"
            aria-selected={shown === reaction}
            // (An emoji by itself, as it reads; a picture by its name.)
            aria-label={`${reaction.key.startsWith("mxc://") ? nameOf(reaction.key) : reaction.key} ${reaction.by.length}`}
            onClick={() => setOpen(reaction.key)}
          >
            <span className="reaction-tab">
              <span className="reaction-tab-key">
                <ReactionKey client={client} reactionKey={reaction.key} />
              </span>
              {reaction.by.length}
            </span>
          </button>
        ))}
      </div>
      <div
        role="tabpanel"
        aria-label={shown ? nameOf(shown.key) : t("All")}
        // (Reaching out over the dialog's padding itself, as a list does there: what scrolls
        // would cut off a list that reached beyond it.)
        className="reaction-list outset"
        style={shown && listHigh !== undefined ? { height: listHigh } : undefined}
      >
        <ul ref={list}>
          {shown
            ? shown.by.map((person) => {
                const name = person.display_name ?? localpart(person.user_id);
                return (
                  <li key={person.user_id}>
                    <ListRow
                      title={t("About {name}", { name })}
                      headline={name}
                      supporting={person.user_id}
                      leading={{ avatar: { client, id: person.user_id, url: person.avatar_url, name } }}
                      trailing={own(person.user_id)}
                      onClick={() => onPerson(person.user_id)}
                    />
                  </li>
                );
              })
            : reactions.flatMap((reaction) =>
                reaction.by.map((person) => {
                  const name = person.display_name ?? localpart(person.user_id);
                  return (
                    <li key={`${reaction.key} ${person.user_id}`}>
                      <ListRow
                        title={t("About {name}", { name })}
                        headline={name}
                        supporting={nameOf(reaction.key)}
                        leading={{ reaction: <ReactionKey client={client} reactionKey={reaction.key} /> }}
                        trailing={own(person.user_id)}
                        onClick={() => onPerson(person.user_id)}
                      />
                    </li>
                  );
                }),
              )}
        </ul>
      </div>
    </Dialog>
  );
}
