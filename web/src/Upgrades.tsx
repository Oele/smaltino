import { t } from "./i18n";
import { useState } from "react";
import type { Client } from "./core";
import { Banner } from "./Banner";

// Room upgrades: a room moved to a newer version, which made a new room in its place. The old
// one leads to the new one, and the new one back to what was said before. As on Android.

/** In place of the box of a room that was replaced: what happened, and the way to the new room. */
export function Replaced({ client, roomId, onOpenRoom }: { client: Client; roomId: string; onOpenRoom: (roomId: string) => void }) {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  return (
    <Banner
      tone="info"
      placement="foot"
      text={t("This room has been replaced, and is no longer used. The conversation goes on in the new room.")}
      icon="upgrade"
      className="replaced-bar"
      actions={[
        {
          // (Its words say what goes on while it does.)
          label: busy ? t("Joining…") : t("Go to the new room"),
          main: true,
          disabled: busy,
          onClick: () => {
            setBusy(true);
            setProblem(undefined);
            client.followUpgrade(roomId).then(onOpenRoom, (e) => {
              setProblem(e instanceof Error ? e.message : String(e));
              setBusy(false);
            });
          },
        },
      ]}
      problem={problem}
    />
  );
}

/** Over a room that replaced another: the way back to what was said there. */
export function Continues({ onOlder }: { onOlder: () => void }) {
  return <Banner tone="info" text={t("This room continues an older one.")} className="continues-bar" actions={[{ label: t("Older messages"), main: true, onClick: onOlder }]} />;
}
