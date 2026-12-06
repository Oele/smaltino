import { useState } from "react";
import { ContextMenu, type MenuPoint } from "./ContextMenu";
import type { RoomListFilter } from "./core";
import { Icon } from "./Icon";
import { t } from "./i18n";

const LABELS: Record<RoomListFilter, string> = {
  all: t("All conversations"),
  unread: t("Unread"),
  direct: t("DMs"),
  favourites: t("Favourites"),
  rooms: t("Rooms"),
  mentions: t("Mentions"),
};

export function ConversationFilters({ value, onChange }: { value: RoomListFilter; onChange: (value: RoomListFilter) => void }) {
  const [menu, setMenu] = useState<MenuPoint>();
  function open(from: HTMLButtonElement, keys: boolean) {
    const box = from.getBoundingClientRect();
    setMenu({ x: box.left, y: box.bottom, keys, from });
  }
  return (
    <div className="conversation-filters">
      <button type="button" className="outlined with-icon" aria-haspopup="menu" aria-expanded={!!menu}
        onClick={(event) => open(event.currentTarget, event.detail === 0)}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown") {
            event.preventDefault();
            open(event.currentTarget, true);
          }
        }}>
        {LABELS[value]} <Icon name="down" />
      </button>
      {menu && (
        <ContextMenu at={menu} label={t("Conversation filters")}
          items={(Object.keys(LABELS) as RoomListFilter[]).map((filter) => ({
            label: LABELS[filter], chosen: filter === value, onSelect: () => onChange(filter),
          }))}
          onClose={() => {
            menu.from?.focus({ preventScroll: true });
            setMenu(undefined);
          }}
        />
      )}
    </div>
  );
}
