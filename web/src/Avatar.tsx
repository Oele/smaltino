import type { Client } from "./core";
import { initial } from "./format";
import { hueOf } from "./hue";
import { useAvatar } from "./media";

/** Someone's or a room's picture; the first letter of the name until it is there, or if there is none. */
export function Avatar({
  client,
  id,
  url,
  name,
  small,
  tiny,
}: {
  client: Client;
  /** Whose it is, as a Matrix ID: it decides the colour of the letter that stands in. */
  id: string;
  url?: string | null;
  name: string;
  small?: boolean;
  tiny?: boolean;
}) {
  const picture = useAvatar(client, url);
  const className = tiny ? "avatar tiny" : small ? "avatar small" : "avatar";
  return picture && picture !== "failed" ? (
    <img className={className} src={picture} alt="" />
  ) : (
    <span className={`${className} ${hueOf(id)}`} aria-hidden="true">
      {/* In a box of its own, which the styles cut down to the capital: see `.initial`. */}
      <span className="initial">{initial(name)}</span>
    </span>
  );
}
