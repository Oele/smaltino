// Stands in for src/i18n.ts in the design kit: English only, as the app speaks it before a
// translation is looked up; no tables, no storage, no browser languages. What it exports is
// what the kit's components use (RoomRow, SectionHeader, format.ts): a component that comes
// to use more of i18n.ts fails the kit's build until this says it too.

export type Language = "en";

export const language: Language = "en";

/** What dates and times are said in: English, as the app's own shots are taken. */
export const locale = "en";

/** As the app's `t`: the English text, with `{name}` in it replaced by `values.name`. */
export function t(text: string, values?: Record<string, string | number>): string {
  return values ? text.replace(/\{(\w+)\}/g, (whole, name: string) => (name in values ? String(values[name]) : whole)) : text;
}
