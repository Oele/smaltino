import { t } from "./i18n";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { Avatar } from "./Avatar";
import type { Access, Client, RoomPreview } from "./core";
import { LoadingInline } from "./Loading";

const ACCESS: Record<Access, string | undefined> = {
  open: t("Anyone can join."),
  invited: t("Only those invited can join."),
  asking: t("Only those who ask and are let in can join."),
  space_members: t("Members of its space can join."),
  unknown: undefined,
};

/**
 * A room looked at before it is joined, as Element shows one: its picture, name, address and
 * topic, how many are in it, and who may join (MSC3266's summary, or what else the server
 * can tell). Asked a moment after `address` stops changing; where nothing can be told, or not
 * soon enough (the core waits 20 seconds), that is said in its place, after `otherwise`: the
 * room can be joined all the same.
 */
export function RoomPreviewCard({
  client,
  address,
  otherwise,
  onSeen,
}: {
  client: Client;
  address: string;
  otherwise?: ReactNode;
  /** Told what the server said of the room (undefined while it is asked, or where it could not say). */
  onSeen?: (preview: RoomPreview | undefined) => void;
}) {
  const [seen, setSeen] = useState<RoomPreview | "unknown">();
  const told = useRef(onSeen);
  told.current = onSeen;
  useEffect(() => told.current?.(seen === "unknown" ? undefined : seen), [seen]);
  useEffect(() => {
    let current = true;
    setSeen(undefined);
    const asking = setTimeout(() => {
      client.roomPreview(address).then(
        (preview) => current && setSeen(preview),
        () => current && setSeen("unknown"),
      );
    }, 300);
    return () => {
      current = false;
      clearTimeout(asking);
    };
  }, [client, address]);
  if (seen === undefined) return <LoadingInline words={t("Looking the room up…")} />;
  if (seen === "unknown")
    return (
      <>
        {otherwise}
        <p className="muted small" role="status">
          {t("Details of this room aren't available. You can still try to join it.")}
        </p>
      </>
    );
  return <RoomSeen client={client} seen={seen} address={address} />;
}

/** What the server told of a room that is not joined yet: its picture, name, address and topic, and who is and may be in it. */
export function RoomSeen({ client, seen, address }: { client: Client; seen: RoomPreview; address?: string }) {
  const name = seen.name ?? seen.alias ?? address ?? seen.id;
  const access = ACCESS[seen.access];
  return (
    <div className="room-seen" role="group" aria-label={name}>
      <Avatar client={client} id={seen.id} url={seen.avatar_url} name={name} />
      <h3>{name}</h3>
      {seen.alias && seen.alias !== name && <p className="muted small">{seen.alias}</p>}
      {seen.topic && <p className="room-seen-topic">{seen.topic}</p>}
      <p className="muted small">
        {[seen.is_space ? t("A space") : undefined, seen.members === 1 ? t("1 person") : t("{n} people", { n: seen.members }), access].filter(Boolean).join(" · ")}
      </p>
    </div>
  );
}
