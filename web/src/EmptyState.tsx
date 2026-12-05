import { Button } from "./Button";
import { Icon, type IconName } from "./Icon";

/*
 * What stands where a list or a view has nothing (design step 7): the same thing as Android's
 * EmptyState (ui/States.kt) and iOS's States.swift. None of it fetches anything: the screen
 * says the list is known to be empty, and this draws it.
 *
 * - `inline`: inside a list, a section, a picker, a dialog or a search's status line, in
 *   body-medium on-surface-variant, 16 at the sides (in line with the rows' words) and 24 above
 *   and under. `live` keeps a status line's live region.
 * - `page`: the view is that list (the room list, a room's threads and files, the pane with no
 *   conversation open): across the middle, 48 below the top of the free space (not in the
 *   middle top to bottom, where on a tall window the words would float far from where the list
 *   begins), at most 20rem wide: `icon`, `text` in title-medium, `words` (one sentence of what
 *   to do, only where it helps) and one text button, `action`.
 */
export function EmptyState({
  text,
  size = "inline",
  words,
  icon,
  action,
  live = false,
  className,
}: {
  /** The "No … yet" words, as they are. */
  text: string;
  size?: "inline" | "page";
  words?: string;
  icon?: IconName;
  action?: { label: string; onClick: () => void; disabled?: boolean };
  live?: boolean;
  /** Where it stands: `outset`, reaching over a panel's padding as the rows there do. */
  className?: string;
}) {
  if (size === "inline") {
    return (
      <p className={className ? `empty ${className}` : "empty"} role={live ? "status" : undefined}>
        {text}
      </p>
    );
  }
  return (
    <div className={className ? `empty-state page ${className}` : "empty-state page"} role={live ? "status" : undefined}>
      {icon && (
        <span className="empty-state-icon" aria-hidden="true">
          <Icon name={icon} />
        </span>
      )}
      <p className="empty-state-title">{text}</p>
      {words && <p className="empty-state-words">{words}</p>}
      {action && (
        <Button kind="text" disabled={action.disabled} onClick={action.onClick}>
          {action.label}
        </Button>
      )}
    </div>
  );
}
