import { useContext, useId, useRef, useState } from "react";
import { Button } from "./Button";
import type { Client, ShowMedia } from "./core";
import { ErrorText } from "./ErrorText";
import { t } from "./i18n";
import { Icon } from "./Icon";
import { PictureRulesContext, PictureSettingOpener } from "./pictures";

/**
 * Whether the choice of when pictures show is to be offered: the account's rules are known,
 * and no client has made that choice (pictures.rs, `media_chosen`).
 */
export function useMediaOffered(): boolean {
  return !useContext(PictureRulesContext).media_chosen;
}

/**
 * The choice of when others' pictures and videos show, offered once by the latest of them that
 * waits to be asked for (in a conversation, a thread or the room's files), until it is made:
 * what waits and why, "Always show" (which shows what waits at once) and "Keep as is" (in
 * private rooms only, written out), each kept with the account (both names of the config, the
 * core's pictures.rs), so that no device of it offers this again; and the way to the setting
 * with all the choices. A card in the list, not a dialog: one group to a screen reader, its
 * words then its actions, said as it is read and not as it comes. As Android's MediaOffer.kt
 * and iOS's MediaOffer.swift.
 *
 * `focusAfter`: where focus goes once a choice from the card is kept, as the card then goes
 * (the row of what waits).
 */
export function MediaOffer({ client, focusAfter }: { client: Client; focusAfter: () => HTMLElement | null | undefined }) {
  const openSetting = useContext(PictureSettingOpener);
  const words = useId();
  const card = useRef<HTMLDivElement>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  const choose = (media: ShowMedia) => {
    const hadFocus = card.current?.contains(document.activeElement) ?? false;
    setBusy(true);
    setProblem(undefined);
    client.setMediaShown(media).then(
      () => {
        setBusy(false);
        const now = document.activeElement;
        if (!hadFocus || (now && now !== document.body && !card.current?.contains(now))) return;
        const to = focusAfter();
        if (!to) return;
        // (A row is not a stop of the keys: it takes focus once, as one brought into view does.)
        if (!to.hasAttribute("tabindex")) {
          to.tabIndex = -1;
          to.addEventListener("blur", () => to.removeAttribute("tabindex"), { once: true });
        }
        to.focus({ preventScroll: true });
      },
      (e) => {
        setBusy(false);
        setProblem(e instanceof Error ? e.message : String(e));
      },
    );
  };
  return (
    <div className="media-offer" role="group" aria-labelledby={words} ref={card} data-testid="media-offer">
      <Icon name="eye-off" />
      <p id={words}>{t("Pictures and videos from others in public rooms wait until you tap them, for your privacy.")}</p>
      <div className="media-offer-actions">
        {openSetting && (
          <Button kind="text" className="media-offer-more" onClick={openSetting}>
            {t("More choices")}
          </Button>
        )}
        <Button kind="text" disabled={busy} onClick={() => choose("always")}>
          {t("Always show")}
        </Button>
        <Button kind="text" disabled={busy} onClick={() => choose("private_rooms")}>
          {t("Keep as is")}
        </Button>
      </div>
      {problem && <ErrorText text={problem} assertive />}
    </div>
  );
}
