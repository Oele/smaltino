import { t } from "./i18n";
import { useState } from "react";
import { Avatar } from "./Avatar";
import type { Client } from "./core";
import { ownPicture, Viewer } from "./Viewer";

/**
 * Someone's or a room's picture where it is told about: a click shows it by itself, whole
 * and as large as the window allows. Without a picture there is only the letter, and
 * nothing to click.
 */
export function OwnPicture({ client, id, url, name }: { client: Client; id: string; url?: string | null; name: string }) {
  const [large, setLarge] = useState(false);
  if (!url) return <Avatar client={client} id={id} url={url} name={name} />;
  return (
    <>
      <button type="button" className="avatar-button own-picture" aria-label={t("Show picture of {name}", { name })} title={t("Show picture")} onClick={() => setLarge(true)}>
        <Avatar client={client} id={id} url={url} name={name} />
      </button>
      {large && <Viewer client={client} picture={ownPicture(url, name)} backTo={name} onClose={() => setLarge(false)} />}
    </>
  );
}
