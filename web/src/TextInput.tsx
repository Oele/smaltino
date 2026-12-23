import { type CSSProperties, type InputHTMLAttributes, type ReactNode, useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { ErrorText } from "./ErrorText";
import { t } from "./i18n";
import { Icon, IconButton } from "./Icon";
import { Unfold } from "./Unfold";

/*
 * The design system's fields (step 8), as Android's ui/Fields.kt and iOS's Fields.swift: one
 * `TextInput` for whatever is written in, one `SearchField` for whatever is sought. Their
 * look is one block in styles.css ("Fields").
 */

/** What a field holds: words, a password, a code of digits, several lines, or a day. */
export type FieldKind = "text" | "password" | "code" | "multiline" | "date";

type Shared = {
  value: string;
  onChange: (value: string) => void;
};

/**
 * A field that is written in: Material's outlined field, 56 high, `--radius-xs`, its `label`
 * above it (always seen, its `<label for>`: the tests find fields by it). Where there is no
 * room for a label and the placeholder says what goes in, the field is named by an
 * `aria-label` instead.
 *
 * Under it, in Material's supporting line: `supporting` (help), or `error` in its place, which
 * marks the field (`aria-invalid`, and the error as its description; heard at once with
 * `urgent`, where the user just pressed what failed); and from 80% of a `limit` (which typing
 * stops at) the count at the line's end, "64/80", heard as "64 of 80 characters".
 *
 * Words that stand before and after what is typed, inside the edge, as Material's prefix and
 * suffix: `prefix` and `suffix` (a room address's `#`, and its server, which is not typed). A
 * press on them puts the caret in the field.
 *
 * Kinds: `password` (hidden as typed: the caller says which `autoComplete`; an eye at its end
 * shows it, and hides it again, its name saying which: "Show password", or `reveal`'s words
 * for another secret; a secret of several lines, a recovery key, is a field of `shownLines`
 * while it is shown); `code` (digits
 * only, `digits` of them at most where that is known, centred in figures of one width, as
 * wide as they need, numeric keys); `multiline` (grows from one line to `lines`, then
 * scrolls; Enter is a new line; `monospace` for a key); `date` (the browser's own picker).
 * Whatever else an `<input>` takes (autoFocus, autoComplete, placeholder, disabled, …) goes to
 * the field itself.
 */
export function TextInput({
  label,
  value,
  onChange,
  supporting,
  error,
  urgent = false,
  limit,
  kind = "text",
  digits,
  lines = 4,
  monospace = false,
  prefix,
  suffix,
  reveal,
  shownLines,
  className,
  id,
  ...field
}: Shared & {
  label?: string;
  supporting?: ReactNode;
  error?: string;
  urgent?: boolean;
  limit?: number;
  kind?: FieldKind;
  /** A code's length, where it is known: no more than these, and the field as wide as they are. */
  digits?: number;
  /** How many lines a multi-line field grows to before it scrolls. */
  lines?: number;
  monospace?: boolean;
  /** Words before and after what is typed, inside the edge (a one-line field's). */
  prefix?: string;
  suffix?: string;
  /** A secret's eye, by what it shows: its words to show it and to hide it again ("Show password"). */
  reveal?: { show: string; hide: string };
  /** A secret of several lines: how many it has while it is shown. */
  shownLines?: number;
  /** On the whole: the label, the field and the line under it. */
  className?: string;
} & Omit<InputHTMLAttributes<HTMLInputElement>, "value" | "onChange" | "className" | "size" | "prefix">) {
  const own = useId();
  const fieldId = id ?? own;
  const underId = `${fieldId}-under`;
  const countId = `${fieldId}-count`;
  // A secret is hidden until its eye is pressed, and hidden again by the eye.
  const secret = kind === "password";
  const [shown, setShown] = useState(false);
  const eye = reveal ?? { show: t("Show password"), hide: t("Hide password") };
  // (Shown, a secret of several lines is a field of several lines: a recovery key.)
  const lined = kind === "multiline" || (secret && shown && shownLines !== undefined);
  const counted = limit !== undefined && value.length >= limit * 0.8;
  const describedBy = [(error || supporting) && underId, counted && countId, field["aria-describedby"]].filter(Boolean).join(" ") || undefined;

  // A multi-line field as high as its lines, up to `lines` of them (then it scrolls).
  const area = useRef<HTMLTextAreaElement>(null);
  const line = useRef<HTMLInputElement>(null);
  useLayoutEffect(() => fit(area.current), [value, kind, lined]);
  // (And again once it is laid out, or laid out wider or narrower: a dialog shows what is in it
  // only after it is made, when its words had no width to wrap in.)
  useEffect(() => {
    const el = area.current;
    if (!el) return;
    let width = 0;
    const watching = new ResizeObserver(([seen]) => {
      if (!seen || seen.contentRect.width === width) return;
      width = seen.contentRect.width;
      fit(el);
    });
    watching.observe(el);
    return () => watching.disconnect();
  }, [kind, lined]);

  const classes = ["text-input", monospace && "monospace", digits !== undefined && "digits", error && "invalid", field.disabled && "disabled", className]
    .filter(Boolean)
    .join(" ");
  const shared = {
    id: fieldId,
    value,
    "aria-invalid": error ? true : undefined,
    "aria-describedby": describedBy,
    maxLength: limit ?? digits,
    // (So that a Dialog finds it, to give it the focus once it is open: Dialog.tsx.)
    "data-autofocus": field.autoFocus ? "" : undefined,
  };
  // Supporting words or the error in their place, and the count at the line's end.
  const under = (
    <div className="text-input-under">
      {error ? (
        <ErrorText key="error" kind="field" id={underId} text={error} assertive={urgent} />
      ) : (
        supporting && (
          <p key="supporting" id={underId} className="text-input-supporting">
            {supporting}
          </p>
        )
      )}
      {counted && (
        <span id={countId} className="text-input-count">
          <span aria-hidden="true">
            {value.length}/{limit}
          </span>
          <span className="sr-only">{t("{n} of {limit} characters", { n: value.length, limit })}</span>
        </span>
      )}
    </div>
  );
  const input = (
    <input
      type={secret && !shown ? "password" : kind === "date" ? "date" : undefined}
      inputMode={kind === "code" ? "numeric" : undefined}
      {...field}
      {...shared}
      ref={line}
      onChange={(e) => onChange(kind === "code" && digits !== undefined ? e.target.value.replace(/\D/g, "").slice(0, digits) : e.target.value)}
    />
  );
  const textarea = (
    <textarea
      {...(field as InputHTMLAttributes<HTMLTextAreaElement>)}
      {...shared}
      ref={area}
      rows={1}
      style={{ "--lines": secret ? shownLines : lines } as CSSProperties}
      onChange={(e) => onChange(e.target.value)}
    />
  );
  return (
    <div className={classes} data-kind={kind} style={digits !== undefined ? ({ "--digits": digits } as CSSProperties) : undefined}>
      {label && <label htmlFor={fieldId}>{label}</label>}
      {kind === "multiline" ? (
        textarea
      ) : prefix || suffix || secret ? (
        // The edge round the words before and after as well, and a secret's eye; a press on
        // them goes to the field, which keeps the keyboard while the eye is pressed.
        <div
          className="text-input-box"
          onMouseDown={(e) => {
            if (e.target === line.current || e.target === area.current) return;
            e.preventDefault();
            (line.current ?? area.current)?.focus();
          }}
        >
          {prefix && <span className="text-input-affix">{prefix}</span>}
          {lined ? textarea : input}
          {suffix && <span className="text-input-affix">{suffix}</span>}
          {/* Named by words in it that only a screen reader says, not by an aria-label: a
              field is found by its label ("Password"), which this is not. */}
          {secret && (
            <button
              type="button"
              className="icon-button text-input-eye"
              title={shown ? eye.hide : eye.show}
              disabled={field.disabled}
              onClick={() => setShown(!shown)}
            >
              <Icon name={shown ? "eye-off" : "eye"} />
              <span className="sr-only">{shown ? eye.hide : eye.show}</span>
            </button>
          )}
        </div>
      ) : (
        input
      )}
      {/* A field with help has its line from the start, the error fading in in the help's
          place; without, the line opens out as an error or the count comes. */}
      {supporting ? under : <Unfold>{(error || counted) && under}</Unfold>}
    </div>
  );
}

/**
 * A multi-line field as high as its words, up to the most its style lets it be.
 *
 * (The field is measured at one line high, and the whole of it, label and all, keeps its
 * height meanwhile, its rows at its top. Without that, what it stands in, a dialog scrolled
 * to its end, was a few lines shorter for that moment, and the browser kept the dialog's
 * scroll within it: at the next letter typed the field went down by all its lines but one, and
 * stayed there, December 2026. Now only a real change of its height moves what is under it.)
 */
function fit(el: HTMLTextAreaElement | null) {
  if (!el) return;
  const whole = el.closest<HTMLElement>(".text-input");
  if (whole) {
    whole.style.minHeight = getComputedStyle(whole).height;
    whole.style.alignContent = "start";
  }
  el.style.height = "auto";
  el.style.height = `${el.scrollHeight + el.offsetHeight - el.clientHeight}px`;
  if (whole) {
    whole.style.minHeight = "";
    whole.style.alignContent = "";
  }
}

/**
 * A field that something is sought in: Material's search bar, a pill (48 high, `compact` 40
 * in the pickers) on surface-container-high, highest while focused, with a magnifier at its
 * start and, while there are words, a × at its end that empties it and keeps the focus in it
 * (the browser's own × is hidden, so that every browser has this one: Firefox had none).
 * `placeholder` is also its name. `type="search"` stays: its role, searchbox, is how the
 * tests find it. `onClear` is told after the × has emptied it. Whatever else an `<input>`
 * takes goes to the field itself; `className` to the pill.
 */
export function SearchField({
  value,
  onChange,
  placeholder,
  compact = false,
  onClear,
  className,
  ...field
}: Shared & {
  placeholder: string;
  compact?: boolean;
  onClear?: () => void;
  className?: string;
} & Omit<InputHTMLAttributes<HTMLInputElement>, "value" | "onChange" | "className" | "type" | "placeholder" | "size">) {
  const input = useRef<HTMLInputElement>(null);
  const classes = ["search-field", compact && "compact", value && "typed", className].filter(Boolean).join(" ");
  return (
    <div className={classes}>
      <Icon name="search" />
      <input
        aria-label={placeholder}
        {...field}
        // (As TextInput's: a Dialog gives it the focus once it is open.)
        data-autofocus={field.autoFocus ? "" : undefined}
        ref={input}
        type="search"
        placeholder={placeholder}
        value={value}
        onChange={(e) => onChange(e.target.value)}
      />
      <IconButton
        icon="close"
        label={t("Clear")}
        className="search-field-clear"
        // (Out of the way of Tab while there is nothing to empty; hidden then as well.)
        tabIndex={value ? undefined : -1}
        // A press leaves the focus where it is: a device's keyboard stays up.
        onMouseDown={(e) => e.preventDefault()}
        onClick={() => {
          onChange("");
          input.current?.focus();
          onClear?.();
        }}
      />
    </div>
  );
}
