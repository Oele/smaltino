import { type ButtonHTMLAttributes, type CSSProperties, type KeyboardEvent, type ReactNode, type SelectHTMLAttributes, useId } from "react";
import { Icon } from "./Icon";

/*
 * The design system's choices (step 8), as Android's ui/Choices.kt: one `Select` for one value
 * of many in a form, one `Segmented` for one of a few short words that applies at once, and
 * one `Chip` for a set that grows or has long words, a search's filters, keywords of one's
 * own and suggestions. Which is which: a fixed choice of 2-4 short words that applies at once
 * is segmented; a set that grows, or words too long for a device's width, are chips; many
 * values or long ones in a form a select; choices that each need a sentence radio rows
 * (ListRow.tsx). Their look is one block in styles.css ("Choices").
 */

/** One of a select's values: what it is, what it says, and how it is drawn in the list (a typeface in itself). */
export interface SelectOption<T extends string> {
  value: T;
  label: string;
  style?: CSSProperties;
}

/**
 * One value of several in a form or a settings page: Material's exposed dropdown, the field's
 * look (TextInput.tsx: outlined, 56 high, `--radius-xs`, its `label` above it) with the value
 * in body-large and a `down` of 24 at its end. Its list is the browser's own `<select>`'s, so
 * that keys, screen readers and a device's own picker work as they come. Where a header above
 * already names it, it is named by an `aria-label` instead of a label. Whatever else a
 * `<select>` takes (disabled, style, …) goes to it.
 */
export function Select<T extends string>({
  label,
  value,
  onChange,
  options,
  supporting,
  className,
  id,
  ...select
}: {
  label?: string;
  value: T;
  onChange: (value: T) => void;
  options: readonly SelectOption<T>[];
  /** Help under it, in the field's supporting line. */
  supporting?: ReactNode;
  className?: string;
} & Omit<SelectHTMLAttributes<HTMLSelectElement>, "value" | "onChange" | "className" | "children">) {
  const own = useId();
  const fieldId = id ?? own;
  const underId = `${fieldId}-under`;
  const classes = ["text-input", "select", select.disabled && "disabled", className].filter(Boolean).join(" ");
  return (
    <div className={classes}>
      {label && <label htmlFor={fieldId}>{label}</label>}
      <span className="select-box">
        <select {...select} id={fieldId} value={value} aria-describedby={supporting ? underId : undefined} onChange={(e) => onChange(e.target.value as T)}>
          {options.map((option) => (
            <option key={option.value} value={option.value} style={option.style}>
              {option.label}
            </option>
          ))}
        </select>
        <Icon name="down" />
      </span>
      {supporting && (
        <div className="text-input-under">
          <p id={underId} className="text-input-supporting">
            {supporting}
          </p>
        </div>
      )}
    </div>
  );
}

/**
 * One of a few fixed choices, 2-4 short words seen at once, that applies when it is chosen:
 * Material's segmented buttons, 40 high, fully round at the ends, outlined, as wide as each
 * other (as wide as the longest needs, sharing what there is where that is less, words that
 * do not fit going to a second line inside their button); the chosen one on the secondary
 * container, without a tick (room for its words, as on Android). To a screen reader a radio
 * group, named `label`: Tab goes to the chosen one, the arrows to the one beside it, choosing
 * it, as radios do.
 *
 * At an accessibility size of text (textSize.ts) the same buttons are drawn as choice chips
 * instead (styles.css), one for each choice, the chosen one ticked, that go whole to the next
 * line where they do not fit: a share of the width held a letter or two of their words, and
 * the four of the appearance reached past the dialog's edge. As Android's and iOS's. The same
 * elements, names and keys, so that one that has the focus keeps it as the size changes.
 *
 * The chosen one chosen again says nothing (`onChange` is not called), unless `again`: where
 * the one shown chosen is only a default that nothing has kept yet, and choosing it keeps it.
 */
export function Segmented<T extends string | number | boolean>({
  label,
  value,
  options,
  onChange,
  disabled,
  className,
  again,
}: {
  label: string;
  value: T;
  options: readonly (readonly [T, string])[];
  onChange: (value: T) => void;
  disabled?: boolean;
  className?: string;
  again?: boolean;
}) {
  const at = options.findIndex(([one]) => one === value);
  const choose = (index: number) => {
    const [one] = options[index]!;
    if (one !== value || again) onChange(one);
  };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const last = options.length - 1;
    const from = Math.max(0, options.findIndex(([one]) => String(one) === (event.target as HTMLElement).dataset.value));
    const to = { ArrowRight: from + 1, ArrowDown: from + 1, ArrowLeft: from - 1, ArrowUp: from - 1, Home: 0, End: last }[event.key];
    if (to === undefined || disabled) return;
    event.preventDefault();
    const index = (to + options.length) % options.length;
    event.currentTarget.querySelectorAll<HTMLButtonElement>('[role="radio"]')[index]?.focus();
    choose(index);
  };
  return (
    <div className={["segmented", className].filter(Boolean).join(" ")} role="radiogroup" aria-label={label} onKeyDown={onKeyDown}>
      {options.map(([one, words], index) => (
        <button
          key={String(one)}
          type="button"
          role="radio"
          aria-checked={one === value}
          data-value={String(one)}
          // (One stop for Tab: the chosen one, or the first while none is.)
          tabIndex={index === Math.max(at, 0) ? 0 : -1}
          disabled={disabled}
          onClick={() => choose(index)}
        >
          {/* (The chosen one's tick, drawn only where it is a chip: at an accessibility size of text.) */}
          {one === value && <Icon name="save" />}
          <span>{words}</span>
        </button>
      ))}
    </div>
  );
}

/** What kind of chip it is (see `Chip`). */
export type ChipKind = "choice" | "filter" | "input" | "suggestion";

type ChipButton = Omit<ButtonHTMLAttributes<HTMLButtonElement>, "type" | "children" | "role">;

/**
 * Material's chips, one look: 32 high, `--radius-s`, outlined in the outline-variant, its words
 * in label-large, 16 at its sides (8 on a drawing's side), 8 between chips; touched over 48 on
 * a touch screen. Kinds:
 *
 * - `choice`: one of a set (the spaces above the list, the language, what is heard by default).
 *   Chosen, it is on the secondary container, no edge, with a tick before its words. One of a
 *   radio group (`radio`) is a radio; otherwise a button that is pressed or not.
 * - `filter`: a search's filter that opens its choices: as a choice chip, with a `down` of 18
 *   at its end; pressed while it narrows the search, `expanded` while its choices are open.
 * - `input`: something of one's own (a keyword): outlined, its words and a × of 18 at its end,
 *   which is the button that takes it out, named `removeLabel`.
 * - `suggestion`: words offered to take (a status): outlined, never chosen.
 *
 * Space and Enter choose it, as any button.
 */
export function Chip(
  props:
    | ({ kind: "choice"; chosen: boolean; radio?: boolean; children: ReactNode } & ChipButton)
    | ({ kind: "filter"; chosen: boolean; expanded?: boolean; children: ReactNode } & ChipButton)
    | { kind: "input"; children: ReactNode; removeLabel: string; onRemove: () => void; disabled?: boolean; className?: string }
    | ({ kind: "suggestion"; children: ReactNode } & ChipButton),
) {
  if (props.kind === "input") {
    const { children, removeLabel, onRemove, disabled, className } = props;
    return (
      <span className={["chip", "input", disabled && "disabled", className].filter(Boolean).join(" ")}>
        <span className="chip-words">{children}</span>
        <button type="button" className="chip-remove" aria-label={removeLabel} title={removeLabel} disabled={disabled} onClick={onRemove}>
          <Icon name="close" />
        </button>
      </span>
    );
  }
  if (props.kind === "suggestion") {
    const { kind: _kind, children, className, ...button } = props;
    return (
      <button type="button" {...button} className={["chip", "suggestion", className].filter(Boolean).join(" ")}>
        <span className="chip-words">{children}</span>
      </button>
    );
  }
  if (props.kind === "filter") {
    const { kind: _kind, chosen, expanded, children, className, ...button } = props;
    return (
      <button type="button" {...button} aria-pressed={chosen} aria-expanded={expanded} className={["chip", "filter", chosen && "chosen", className].filter(Boolean).join(" ")}>
        <span className="chip-words">{children}</span>
        <Icon name="down" />
      </button>
    );
  }
  const { kind: _kind, chosen, radio, children, className, ...button } = props;
  const state = radio ? { role: "radio", "aria-checked": chosen } : { "aria-pressed": chosen };
  return (
    <button type="button" {...button} {...state} className={["chip", "choice", chosen && "chosen", className].filter(Boolean).join(" ")}>
      <span className="chip-words">{children}</span>
    </button>
  );
}

/**
 * Chips side by side, 8 apart: wrapping onto further lines, or (`scroll`) in one line that
 * scrolls sideways (the spaces above the list). A radio group (`radio`) or a group, named by
 * `label` or by what `labelledBy` names; a plain list of them where `as` is "ul" (each chip
 * then goes into an `<li>`).
 */
export function ChipSet({
  label,
  labelledBy,
  radio,
  scroll,
  as = "div",
  className,
  children,
}: {
  label?: string;
  labelledBy?: string;
  radio?: boolean;
  scroll?: boolean;
  as?: "div" | "ul";
  className?: string;
  children: ReactNode;
}) {
  const classes = ["chip-set", scroll && "scroll", className].filter(Boolean).join(" ");
  if (as === "ul") {
    return (
      <ul className={classes} aria-label={label} aria-labelledby={labelledBy}>
        {children}
      </ul>
    );
  }
  return (
    <div className={classes} role={radio ? "radiogroup" : "group"} aria-label={label} aria-labelledby={labelledBy}>
      {children}
    </div>
  );
}
