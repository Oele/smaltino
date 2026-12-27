import { useContext } from "react";
import type { Client, SmallPicture as OfMessage } from "./core";
import { usePictureMedia } from "./media";
import { MediaAskedContext, useMediaHidden } from "./pictures";

/**
 * A message's picture, small beside a line of its words: in what an answer quotes, and in the
 * list of pinned messages. Nothing where others' pictures wait to be asked for in the room and
 * this one was not (it is not loaded either), nor where it cannot be had: the words beside it
 * say that it is a picture. As on Android (SmallPicture.kt) and iOS (SmallPicture.swift).
 */
export function SmallPicture({ client, roomId, picture }: { client: Client; roomId: string; picture: OfMessage }) {
  const { asked } = useContext(MediaAskedContext);
  const hidden = useMediaHidden(roomId, picture.is_own) && !asked.has(picture.source);
  const { picture: loaded } = usePictureMedia(client, hidden ? undefined : picture.shown, picture.mime);
  if (hidden || loaded.state === "failed") return null;
  return <span className="small-picture">{loaded.state === "ready" && <img src={loaded.url} alt="" />}</span>;
}
