import { type ReactNode, useEffect, useState } from "react";
import { Dialog } from "./Dialog";
import { ErrorText } from "./ErrorText";
import { t } from "./i18n";
import { Icon, type IconName } from "./Icon";
import { ListRow } from "./ListRow";
import { LoadingInline } from "./Loading";
import { SectionHeader } from "./SectionHeader";

/** The project's privacy policy, under About, as on Android and iOS. */
export const PRIVACY_PAGE = "https://smaltino.org/privacy/";
/** Where the source code is, with the full texts of the licences (NOTICE). */
export const SOURCE_PAGE = "https://github.com/Oele/smaltino";

/** One part of what the app holds that others made. */
type Part = { name: string; version: string; licence: string };
/** As scripts/licences.py writes it when the app is built (build-web.sh: public/core/licences.json). */
type Listed = { core: Part[]; libraries: Part[]; material: Part[] };

/**
 * A row that leads out of the app, to a page of its own in a tab of its own, as the About part
 * of the account's dialog has them (Security.tsx, LinkRow).
 */
export function PageRow({ icon, label, value, href }: { icon: IconName; label: string; value: ReactNode; href: string }) {
  return (
    <a className="link-row" href={href} target="_blank" rel="noopener noreferrer">
      <ListRow className="outset" leading={{ icon }} headline={label} supporting={value} trailing={{ meta: <Icon name="open" /> }} />
    </a>
  );
}

/** The way to the open-source licences, under About: a row that opens them. */
export function LicencesRow() {
  const [open, setOpen] = useState(false);
  return (
    <>
      <ListRow className="outset licences" leading={{ icon: "book" }} headline={t("Open-source licences")} trailing="chevron" onClick={() => setOpen(true)} />
      {open && <LicencesDialog onClose={() => setOpen(false)} />}
    </>
  );
}

/**
 * What the app holds that others made, with the licence each part comes under, in three
 * groups: the core's Rust crates, the web client's own packages, and fonts, emoji and
 * pictures. Made from the builds' own lists when the app is built (scripts/licences.py), so
 * that it cannot fall behind them; the full texts are with the source code.
 */
function LicencesDialog({ onClose }: { onClose: () => void }) {
  const [listed, setListed] = useState<Listed>();
  const [problem, setProblem] = useState<string>();
  useEffect(() => {
    let current = true;
    fetch(`${import.meta.env.BASE_URL}core/licences.json`)
      .then((answer) => {
        if (!answer.ok) throw new Error(`${answer.status} ${answer.statusText}`);
        return answer.json() as Promise<Listed>;
      })
      .then(
        (found) => current && setListed(found),
        (e) => current && setProblem(e instanceof Error ? e.message : String(e)),
      );
    return () => {
      current = false;
    };
  }, []);
  const groups: [string, keyof Listed][] = [
    [t("The core (Rust)"), "core"],
    [t("Libraries of the app"), "libraries"],
    [t("Fonts, emoji and pictures"), "material"],
  ];
  return (
    <Dialog title={t("Open-source licences")} onClose={onClose}>
      <p>
        {t("Smaltino is open source, under the Apache License 2.0. It is built with the work of others: what the app holds of it is listed here, each part with the licence it comes under. Their full texts come with the source code.")}
      </p>
      <PageRow icon="code" label={t("Source code")} value={<>github.com/<wbr />Oele/<wbr />smaltino</>} href={SOURCE_PAGE} />
      {problem && <ErrorText text={problem} />}
      {!listed && !problem && <LoadingInline />}
      {listed &&
        groups.map(([title, key]) => (
          <section key={key} className="licence-group">
            <SectionHeader className="outset" title={title} count={listed[key].length} tone="primary" />
            <ul className="outset" aria-label={title}>
              {listed[key].map((part) => (
                <li key={`${part.name} ${part.version}`}>
                  <ListRow headline={part.name} supporting={[part.version, part.licence].filter(Boolean).join(" · ")} wrap />
                </li>
              ))}
            </ul>
          </section>
        ))}
    </Dialog>
  );
}
