import type { FocusEvent, ReactNode } from "react";
import { Chip, ChipSet } from "./Choices";
import type { RoomListFilter } from "./core";
import { t } from "./i18n";

type Filter = Exclude<RoomListFilter, "all">;

const choices: [Filter, string][] = [
  ["unread", t("Unread")],
  ["direct", t("DMs")],
  ["rooms", t("Rooms")],
  ["favourites", t("Favourites")],
  ["mentions", t("Mentions")],
  ["invitations", t("Invitations")],
];

/** Joined conversations can match several filters. Invitations stand on their own. */
function toggle(filters: RoomListFilter[], choice: Filter): RoomListFilter[] {
  if (filters.includes(choice)) return filters.filter((f) => f !== choice);
  if (choice === "invitations") return [choice];
  const opposite = choice === "direct" ? "rooms" : choice === "rooms" ? "direct" : undefined;
  return [...filters.filter((f) => f !== "invitations" && f !== opposite), choice];
}

function showFocused({ currentTarget }: FocusEvent<HTMLButtonElement>) {
  if (currentTarget.matches(":focus-visible")) currentTarget.scrollIntoView({ block: "nearest", inline: "nearest" });
}

// Attach only when the latest choice changes or the row returns after search.
// Toggling a chip off by keyboard must leave that focused button in view.
export function showLatest(button: HTMLButtonElement | null) {
  if (!button) return;
  const focused = button.parentElement?.querySelector("button:focus-visible");
  if (!focused || focused === button) button.scrollIntoView({ block: "nearest", inline: "nearest" });
}

/** What a chip in this row has besides, `latest` being whether it was chosen last: it comes into view with the focus, and as it is chosen. */
export const inTheRow = (latest: boolean) => ({ ref: latest ? showLatest : undefined, onFocus: showFocused });

/**
 * The filters, and after them the user's own lists (`lists`: their chips, `listMore`: the way to
 * what can be done with the chosen one). `narrowed`: whether there is something to clear.
 */
export function ConversationFilters({ value, onChange, lists, listMore, narrowed, onClear }: {
  value: RoomListFilter[];
  onChange: (value: RoomListFilter[]) => void;
  lists?: ReactNode;
  listMore?: ReactNode;
  narrowed: boolean;
  onClear: () => void;
}) {
  return (
    <div className="conversation-filters" role="group" aria-label={t("Conversation filters")}>
      <ChipSet scroll>
        {choices.map(([filter, label]) => (
          <Chip
            key={filter}
            kind="choice"
            chosen={value.includes(filter)}
            {...inTheRow(value.at(-1) === filter)}
            onClick={() => onChange(toggle(value, filter))}
          >
            {label}
          </Chip>
        ))}
        {lists}
      </ChipSet>
      {listMore}
      {/* Beside the choices, not among them: in reach also where they have scrolled, as on Android and iOS. */}
      {narrowed && (
        <Chip kind="suggestion" onClick={(event) => {
          // Clear disappears. Leave the focus at the start of the choices.
          event.currentTarget.parentElement?.querySelector("button")?.focus();
          onClear();
        }}>
          {t("Clear")}
        </Chip>
      )}
    </div>
  );
}
