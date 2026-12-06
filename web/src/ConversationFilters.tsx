import { useLayoutEffect, useRef, useState } from "react";
import { Segmented } from "./Choices";
import type { RoomListFilter } from "./core";
import { IconButton } from "./Icon";
import { t } from "./i18n";

const OPTIONS = [
  ["all", t("All")],
  ["unread", t("Unread")],
  ["direct", t("DMs")],
  ["favourites", t("Favourites")],
  ["rooms", t("Rooms")],
  ["mentions", t("Mentions")],
] as const;

/** All filters share one row. On a narrow list, its arrows also work with a mouse. */
export function ConversationFilters({ value, onChange }: { value: RoomListFilter; onChange: (value: RoomListFilter) => void }) {
  const row = useRef<HTMLDivElement>(null);
  const viewport = useRef<HTMLDivElement>(null);
  const [overflow, setOverflow] = useState(false);
  const [edges, setEdges] = useState({ left: false, right: false });

  function showEdges() {
    const view = viewport.current;
    if (!view) return;
    const left = view.scrollLeft > 1, right = view.scrollLeft + view.clientWidth < view.scrollWidth - 1;
    setEdges((before) => before.left === left && before.right === right ? before : { left, right });
  }

  useLayoutEffect(() => {
    const view = viewport.current!;
    const container = row.current!;
    const group = view.firstElementChild!;
    function measure() {
      setOverflow(group.getBoundingClientRect().width > container.clientWidth + 1);
      const selected = view.querySelector('[aria-checked="true"]');
      if (selected) {
        const box = view.getBoundingClientRect(), chosen = selected.getBoundingClientRect();
        if (chosen.left < box.left) view.scrollLeft += chosen.left - box.left;
        else if (chosen.right > box.right) view.scrollLeft += chosen.right - box.right;
      }
      showEdges();
    }
    const observer = new ResizeObserver(measure);
    for (const element of [container, view, group]) observer.observe(element);
    measure();
    return () => observer.disconnect();
  }, [value]);

  function scroll(direction: number) {
    const view = viewport.current!;
    view.scrollBy({ left: direction * view.clientWidth });
  }
  return (
    <div className="conversation-filters" ref={row}>
      {overflow && <IconButton icon="back" label={t("Scroll filters left")} disabled={!edges.left} onClick={() => scroll(-1)} />}
      <div className="filter-viewport" ref={viewport} onScroll={showEdges}>
        <Segmented label={t("Conversation filters")} value={value} options={OPTIONS} onChange={onChange} />
      </div>
      {overflow && <IconButton icon="onward" label={t("Scroll filters right")} disabled={!edges.right} onClick={() => scroll(1)} />}
    </div>
  );
}
