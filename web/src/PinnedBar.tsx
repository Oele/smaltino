import { useState } from "react";
import { Button } from "./Button";
import type { Pins } from "./core";
import { oneLine } from "./format";
import { t } from "./i18n";
import { Icon } from "./Icon";

/** Whether there is anything to show in the bar: a pin whose words this account sees. */
export function pinsToShow(pins: Pins | undefined): boolean {
  return pins?.messages.some((pinned) => pinned.text !== null) ?? false;
}

/**
 * What a room keeps pinned, over its conversation, as on Android: the message that the next
 * press leads to, the one pinned last first, and then the one before it, around again after the
 * oldest; and the way to the list of them all. One that cannot be shown (an ignored person's,
 * or one that cannot be fetched) is passed over: the list has it, for those who may unpin it.
 * What is shown of a message is the core's line of it, as in the list: what its writer hid
 * stays hidden.
 */
export function PinnedBar({ messages, onJump, expanded, onViewAll }: {
  messages: Pins["messages"];
  onJump: (eventId: string) => void;
  /** Whether the list is open beside the conversation. */
  expanded: boolean;
  onViewAll: () => void;
}) {
  const [step, setStep] = useState(0);
  const shown = messages.map((message, index) => ({ message, number: index + 1 })).filter(({ message }) => message.text !== null);
  const next = shown[step % shown.length];
  if (!next) return null;
  return (
    <div className="pin-bar" role="group" aria-label={t("Pinned messages")}>
      <button
        type="button"
        className="pin-preview"
        title={t("Go to the message")}
        onClick={() => {
          onJump(next.message.event_id);
          setStep((step + 1) % shown.length);
        }}
      >
        <Icon name="pin" />
        <span className="pin-preview-words">
          <strong>
            {messages.length === 1 ? t("1 pinned message") : t("Pinned message {n} of {total}", { n: next.number, total: messages.length })}
          </strong>{" "}
          <span className="pin-preview-text">
            <bdi>{next.message.sender ?? t("Someone")}</bdi>
            {": "}
            <bdi>{oneLine(next.message.text ?? "")}</bdi>
          </span>
        </span>
      </button>
      <Button kind="text" aria-expanded={expanded} onClick={onViewAll}>
        {t("View all")}
      </Button>
    </div>
  );
}
