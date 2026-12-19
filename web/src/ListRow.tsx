import { type ButtonHTMLAttributes, Fragment, type HTMLAttributes, type ReactNode, useId } from "react";
import { Avatar } from "./Avatar";
import type { Client } from "./core";
import { Icon, type IconName } from "./Icon";

// One row of a list, the same wherever there is a list: Material 3's list item, by the
// design's measures (tokens.css), as the Android app's ListRow.kt has it. Something at its
// start (a picture, a drawing, a box to tick, a thumbnail, a reaction, or nothing), a
// headline of one line (body-large; in weight 600 where it is `emphasized`, a room in which
// something waits to be read), up to two lines under it (body-medium, on-surface-variant; or
// one, and a third line of its own, each cut short by itself), and something at its end (a
// time and a badge, a control, a chevron, a switch, a box, or nothing); 16px at its sides
// and between its parts. Three heights: two lines (72px, a picture of 40), one line (56, 40), and
// compact (48, 36) for dialogs, sheets and menus; with three lines it is 84. Lit under the
// pointer, when pressed and when chosen, in its own shape: 4px in from its sides with round
// corners (as the room list has it), or across its whole width. The look is in styles.css
// ("List rows").
//
// A row of what can be done that cannot be undone, or takes the user or someone out (leave,
// remove, ban, delete), or tells on someone (every "Report"), is `danger`: its words and its
// drawing in the error colour, the same on a menu and on a page. A row that leads to a page
// may say what is known of that page before its chevron ("1 banned").
//
// At an accessibility size of text (textSize.ts) its words wrap, as many lines as they need,
// rather than being cut short; the lines under the headline of a row whose words are a preview
// of what was said (`preview`: a room's last message, a thread) keep three lines each there;
// a control or a theme's swatch at its end that beside its words would break the longest of
// them stands under them, where they begin; and a setting's switch stands there always, its
// words the whole width (styles.css), as on Android and iOS.
// Below that size its lines are as said here.
//
// A setting is a row too: a switch at its end that the whole row turns, its words wrapping
// (`wrap`) where they are long (what the setting means as it stands), as Android's own
// settings have them; and so is a choice in a form (a box to tick, one of a few), whose
// words are not cut short either. A row out of reach (`disabled`) is drawn faded, as
// Material has what is disabled (38%), and does nothing.
//
// What it is in the page follows from what it does: a <button> where it is clicked (and so
// one thing to a screen reader, its words its name), a <button role="switch"> where it turns
// a setting (named by its headline, described by what is under it), a <label> where it ticks
// or chooses what is at its start or a box at its end (the whole row does), and otherwise a
// plain element, a <div> or an <li> (one of a listbox's options, say). A control at its end
// is a button of its own, in a row that is not one itself; in a row with a box at its start
// too, the box and the words are a label that reaches over the whole row under the control.

/** How tall a row is at least, and how large its picture: see the top of this file. */
export type RowDensity = "two-line" | "one-line" | "compact";

/** Where a row lights up: inside it, 4px from its sides with round corners, or across its whole width, square. */
export type RowHighlight = "inset" | "bleed";

/** What stands at the start of a row. */
export type Leading =
  /** Someone's or a room's picture, as large as the row's density has it. */
  | { avatar: { client: Client; id: string; url?: string | null; name: string } }
  /**
   * A drawing, 24px, in the on-surface-variant; or `null`, its room left empty, so that the
   * words stand in line with those of rows that have one (in a menu, say).
   */
  | { icon: IconName | null }
  /**
   * A box to tick, in the room of a drawing (24px): a click anywhere on the row ticks it.
   * `label` names the box where the row's words would say more than that ("Select: …").
   */
  | { check: { checked: boolean; onChange: (checked: boolean) => void; disabled?: boolean; label?: string } }
  /**
   * One of a few to choose: a click anywhere on the row chooses it. In a row that is clicked
   * (a menu's item, `role="menuitemradio"`) it is drawn only, where the drawings of the rows
   * around it stand, and the row says whether it is the one chosen.
   */
  | { radio: { checked: boolean; onChange?: () => void; name?: string; disabled?: boolean } }
  /** A small picture of what the row is (a file), 56px square, with a thumbnail's corners. */
  | { thumbnail: ReactNode }
  /**
   * A reaction (an emoji, or the picture of one of a room's own), as large as a picture is at
   * the row's density, where a picture stands: who gave which, in "All" of who reacted.
   */
  | { reaction: ReactNode };

/** What is known of it, small, at its end: a time or a mark ("Admin"), and a badge under it. */
export type Meta = { meta?: ReactNode; badge?: ReactNode };
/** Something to be done with it there and then (a button): its own, not the row's. */
export type Control = { control: ReactNode };
/**
 * That a click leads further, to a page behind it; with what is known of that page before it,
 * small ("1 banned"), as Android's `Trailing.Chevron(aside)`.
 */
export type Chevron = { chevron: ReactNode };
/**
 * A setting's switch, as Android's `Trailing.Switch`: a click anywhere on the row turns it (and
 * Space or Enter, the row being a button), and the row is the switch to a screen reader,
 * saying what it is, what that means, and whether it is on. The switch is drawn only.
 */
export type Switch = { switch: { on: boolean; onChange: (on: boolean) => void } };
/**
 * A box to tick at the end, where the start has a picture, as Android's `Trailing.Check`: a
 * click anywhere on the row ticks it, as one at the start is.
 */
export type Check = { check: { checked: boolean; onChange: (checked: boolean) => void; label?: string } };
/** What stands at the end of a row; "chevron": that a click leads further, to a page behind it. */
export type Trailing = Meta | Control | Chevron | Switch | Check | "chevron";

/**
 * A line of its own under the headline, before what is under it, as Android's `RowMark`: a
 * drawing of 16 and a word, in a colour of their own (whether a device is verified: green, or
 * the error colour).
 */
export type RowMark = { icon: IconName; text: ReactNode; tone: "good" | "error" };

interface Parts {
  headline: ReactNode;
  /** Up to two lines under the headline: see `supportingLines`. */
  supporting?: ReactNode;
  /** How many lines `supporting` may take before it is cut short: one (the default) or two. */
  supportingLines?: 1 | 2;
  /**
   * A further line under `supporting`, cut short on its own (a public room's topic, under how
   * many are in it and its address): the row is then of three lines, as with two of
   * `supporting`, and neither of the two can push the other out.
   */
  thirdLine?: ReactNode;
  /** A line under the headline, before `supporting`: see `RowMark`. With `supporting`, the row is of three lines. */
  mark?: RowMark;
  /** The headline in weight 600: a room in which something waits to be read, as all three apps have it. */
  emphasized?: boolean;
  /**
   * Its words wrap rather than being cut short, the headline and `supporting`, as many lines
   * as they take: a setting and what it means, a choice in a form, which say it in full. What
   * stands at its start and end stays in the middle of them, as in Android's settings.
   */
  wrap?: boolean;
  /**
   * The lines under the headline are a preview of what was said (a room's last message, a
   * thread and its latest answer): at an accessibility size of text (textSize.ts) they keep a
   * limit, of three lines each, where all else in the row wraps.
   */
  preview?: boolean;
  leading?: Leading;
  /** The default: two lines where there is a line under the headline, one where there is not. */
  density?: RowDensity;
  highlight?: RowHighlight;
  /** Chosen, as one is among several: lit in the secondary container. */
  selected?: boolean;
  /**
   * What it does cannot be undone, takes the user or someone out, or tells on someone (leave,
   * remove, ban, delete, report): its headline and its drawing in the error colour.
   */
  danger?: boolean;
  /** Out of reach for now: drawn faded (Material's 38%), its box, choice or switch with it, and does nothing. */
  disabled?: boolean;
  className?: string;
}

/** A row that is clicked: a <button>, with nothing at its end that is clicked itself. */
type ClickedRow = Parts & { onClick: NonNullable<ButtonHTMLAttributes<HTMLButtonElement>["onClick"]>; trailing?: Meta | Chevron | "chevron" } & Omit<
    ButtonHTMLAttributes<HTMLButtonElement>,
    keyof Parts | "children" | "onClick" | "type"
  >;

/**
 * A row that is not clicked as a whole: a <div>, or an <li> (`as`); a <label> where it ticks or
 * chooses; a <button role="switch"> where it turns a setting (`trailing={{ switch }}`).
 */
type PlainRow = Parts & { onClick?: undefined; as?: "div" | "li"; trailing?: Trailing } & Omit<HTMLAttributes<HTMLElement>, keyof Parts | "children" | "onClick">;

export type ListRowProps = ClickedRow | PlainRow;

/** One row of a list (see the top of this file). */
export function ListRow(props: ListRowProps) {
  const {
    headline,
    supporting,
    supportingLines = 1,
    thirdLine,
    mark,
    emphasized,
    wrap,
    preview,
    leading,
    trailing,
    density: chosen,
    highlight = "inset",
    selected,
    danger,
    disabled,
    className,
    ...rest
  } = props;
  // (Its words' names, for a row that is a switch: named by its headline, described by what is under it.)
  const words = useId();
  const supported = supporting !== undefined && supporting !== null;
  const marked = mark !== undefined;
  const density = chosen ?? (supported || marked ? "two-line" : "one-line");
  // (A third line only under a second, as on Android.)
  const third = supported && thirdLine !== undefined && thirdLine !== null;
  const two = supported && supportingLines === 2 && !third;
  // (Material's rows of three lines keep their start and end at the top; words that wrap stay
  // in the middle of them, however many lines they take.)
  const tall = !wrap && (two || third || (supported && marked));
  const switching = trailing !== undefined && trailing !== "chevron" && "switch" in trailing ? trailing.switch : undefined;
  const ticking = trailing !== undefined && trailing !== "chevron" && "check" in trailing ? trailing.check : undefined;
  const choosing = leading !== undefined && ("check" in leading || "radio" in leading);
  // A box at its start and a control of its own at its end: the box and the words are a label
  // that reaches over the row under the control.
  const stretched = choosing && trailing !== undefined && trailing !== "chevron" && "control" in trailing;
  const classes = [
    "list-row",
    density,
    highlight === "bleed" && "bleed",
    tall && "tall",
    wrap && "wrap",
    preview && "preview",
    emphasized && "emphasized",
    selected && "selected",
    danger && "destructive",
    disabled && "disabled",
    stretched && "stretched",
    className,
  ]
    .filter(Boolean)
    .join(" ");
  const clicked = "onClick" in rest && rest.onClick !== undefined;
  const lead = leading && <Lead leading={leading} drawn={clicked} disabled={disabled} />;
  const text = (
    <span className="list-row-text">
      <span className="list-row-headline" id={switching && `${words}-headline`}>
        {headline}
      </span>
      {marked && (
        <span className={`list-row-mark ${mark.tone}`}>
          <Icon name={mark.icon} />
          <span>{mark.text}</span>
        </span>
      )}
      {supported && (
        <span className={two ? "list-row-supporting two" : "list-row-supporting"} id={switching && `${words}-supporting`}>
          {switching && typeof supporting === "string" ? commandsKeptWhole(supporting) : supporting}
        </span>
      )}
      {third && <span className="list-row-supporting">{thirdLine}</span>}
    </span>
  );
  const end = trailing && <End trailing={trailing} disabled={disabled} />;
  if (clicked) {
    const { onClick, ...button } = rest as Omit<ClickedRow, keyof Parts | "trailing">;
    return (
      <button type="button" {...button} className={classes} disabled={disabled} onClick={onClick}>
        {lead}
        {text}
        {end}
      </button>
    );
  }
  const { as, onClick: _none, ...plain } = rest as Omit<PlainRow, keyof Parts | "trailing">;
  if (switching) {
    return (
      <button
        type="button"
        {...plain}
        role="switch"
        aria-checked={switching.on}
        aria-labelledby={`${words}-headline`}
        aria-describedby={supported ? `${words}-supporting` : undefined}
        className={classes}
        disabled={disabled}
        onClick={() => switching.onChange(!switching.on)}
      >
        {lead}
        {text}
        {end}
      </button>
    );
  }
  const Tag = as ?? "div";
  if (stretched) {
    return (
      <Tag {...plain} className={classes}>
        <label className="list-row-hit">
          {lead}
          {text}
        </label>
        {end}
      </Tag>
    );
  }
  if (choosing || ticking) {
    return (
      <label {...plain} className={classes}>
        {lead}
        {text}
        {end}
      </label>
    );
  }
  return (
    <Tag {...plain} className={classes}>
      {lead}
      {text}
      {end}
    </Tag>
  );
}

/**
 * A switch's words as they are drawn: a command named in them ("/confetti", after a space) keeps
 * its slash, a line may end before it (`<wbr>`) and not inside it (`.command`, which does not
 * wrap). Firefox otherwise ended a line after the slash, which then stood alone at the line's end
 * in a narrow column or at a large size of text. Their text, as copied and as a screen reader
 * hears it (the switch's description), is the words as they are written. As on Android and iOS.
 */
function commandsKeptWhole(words: string): ReactNode {
  const parts = words.split(/(?<=\s)(\/\p{L}+)/u);
  if (parts.length === 1) return words;
  return parts.map((part, at) =>
    at % 2 === 1 ? (
      <Fragment key={at}>
        <wbr />
        <span className="command">{part}</span>
      </Fragment>
    ) : (
      part
    ),
  );
}

/**
 * What stands at a row's start; `drawn`: the row is clicked itself, so that a choice there is a
 * drawing, not a control; `disabled`: the row is out of reach, and so is a box or choice there.
 */
function Lead({ leading, drawn, disabled }: { leading: Leading; drawn: boolean; disabled?: boolean }) {
  if ("avatar" in leading) {
    const { client, id, url, name } = leading.avatar;
    return <Avatar client={client} id={id} url={url} name={name} />;
  }
  if ("icon" in leading) return leading.icon ? <Icon name={leading.icon} /> : <span className="icon" aria-hidden="true" />;
  if ("check" in leading) {
    const { checked, onChange, label } = leading.check;
    return <Box checked={checked} onChange={onChange} label={label} disabled={disabled || leading.check.disabled} />;
  }
  if ("radio" in leading) {
    const { checked, onChange, name } = leading.radio;
    if (drawn) {
      return (
        <span className={checked ? "list-row-radio checked" : "list-row-radio"}>
          <Icon name={checked ? "radio-on" : "radio-off"} />
        </span>
      );
    }
    return (
      <span className="list-row-box">
        <input type="radio" name={name} checked={checked} disabled={disabled || leading.radio.disabled} onChange={() => onChange?.()} />
      </span>
    );
  }
  if ("reaction" in leading) {
    // (Said by the row's words, which name it.)
    return (
      <span className="list-row-emoji" aria-hidden="true">
        {leading.reaction}
      </span>
    );
  }
  return <span className="list-row-thumbnail">{leading.thumbnail}</span>;
}

/** A box to tick, in the room of a drawing (24px), at a row's start or end. */
function Box({ checked, onChange, label, disabled }: { checked: boolean; onChange: (checked: boolean) => void; label?: string; disabled?: boolean }) {
  return (
    <span className="list-row-box">
      <input type="checkbox" checked={checked} disabled={disabled} aria-label={label} onChange={(e) => onChange(e.target.checked)} />
    </span>
  );
}

function End({ trailing, disabled }: { trailing: Trailing; disabled?: boolean }) {
  if (trailing === "chevron" || "chevron" in trailing) {
    const aside = trailing === "chevron" ? undefined : trailing.chevron;
    return (
      <span className="list-row-chevron">
        {aside !== undefined && aside !== null && <span className="list-row-aside">{aside}</span>}
        <Icon name="onward" />
      </span>
    );
  }
  if ("control" in trailing) return <span className="list-row-control">{trailing.control}</span>;
  // (Drawn only: the row is what is turned, and says whether it is on.)
  if ("switch" in trailing) return <span className={trailing.switch.on ? "list-row-switch on" : "list-row-switch"} aria-hidden="true" />;
  if ("check" in trailing) return <Box checked={trailing.check.checked} onChange={trailing.check.onChange} label={trailing.check.label} disabled={disabled} />;
  return (
    <span className="list-row-meta">
      {trailing.meta !== undefined && trailing.meta !== null && <span className="list-row-meta-text">{trailing.meta}</span>}
      {trailing.badge}
    </span>
  );
}
