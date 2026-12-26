import { type ReactNode, useEffect, useRef, useState } from "react";
import { type Appearance, chosenAppearance, shownTheme, watchLook } from "./appearance";
import { Banner } from "./Banner";
import type { Client, Person, Security } from "./core";
import { localpart } from "./format";
import { chosenLanguage, LANGUAGES, t } from "./i18n";
import type { IconName } from "./Icon";
import { ListRow } from "./ListRow";
import { notificationsWanted, type NotifyState, notifyState, onNotifyChange } from "./notify";
import type { SettingsPage } from "./settingsPlace";
import { THEMES } from "./themes";
import { versionLabel } from "./update";
import { browserPushes, checkWebPush, webPushBuilt } from "./webPush";

/*
 * The first page of the settings: what asks for something to be done over it, who is signed in,
 * and the subjects, in groups, each a row with its drawing, its name and, where it says something,
 * how it stands now; and signing out at the foot. Each row leads to a page (Security.tsx), which
 * on a wide window stands beside the list. The division, the names and the drawings are the same on
 * Android (ui/Settings.kt) and iOS (SettingsList.swift), which have parental control too.
 */

/** What each subject is called, on its row and as its page's title. */
export const PAGE_NAMES: Record<SettingsPage, string> = {
  account: t("Account"),
  devices: t("Devices"),
  security: t("Security"),
  notifications: t("Notifications"),
  privacy: t("Privacy"),
  conversations: t("Conversations"),
  appearance: t("Appearance"),
  language: t("Language"),
  about: t("About and help"),
};

const PAGE_ICONS: Record<Exclude<SettingsPage, "account">, IconName> = {
  devices: "device",
  security: "shield",
  notifications: "bell",
  privacy: "lock",
  conversations: "room",
  appearance: "palette",
  language: "public",
  about: "help",
};

/** The subjects under the account, those that belong together in one card. */
const GROUPS: Exclude<SettingsPage, "account">[][] = [["devices", "security"], ["notifications", "privacy"], ["conversations", "appearance", "language"], ["about"]];

const APPEARANCES: Record<Appearance, string> = { system: t("System"), light: t("Light"), dark: t("Dark"), black: t("Black") };

/** How the account's safety stands, in a word or two; none until it is known. */
function securityNow(security: Security): string | undefined {
  if (security.device === "unknown" || security.recovery === "unknown") return undefined;
  if (security.device === "unverified" || security.recovery === "incomplete") return t("Not verified");
  return security.recovery === "disabled" ? t("No recovery key") : t("Verified");
}

/** Whether notifications are on, and in how many rooms they are not (`muted`, where that is known). */
function notificationsNow(state: NotifyState, muted: number | undefined): string | undefined {
  if (state === "unsupported") return undefined;
  if (state !== "on") return t("Off");
  if (!muted) return t("On");
  return muted === 1 ? t("On, except 1 room") : t("On, except {n} rooms", { n: muted });
}

/** Light or dark as it is chosen, after the theme's name where that is not Smaltino's own. */
function appearanceNow(): string {
  const theme = THEMES.find((offered) => offered.id === shownTheme().theme && offered.id !== "smaltino");
  const chosen = chosenAppearance();
  if (!theme) return APPEARANCES[chosen];
  if (!theme.light) return theme.name;
  // (Black is dark in a known scheme.)
  return `${theme.name}, ${APPEARANCES[chosen === "black" ? "dark" : chosen]}`;
}

const languageNow = () => LANGUAGES.find(([code]) => code === chosenLanguage())?.[1] ?? t("As the browser has it");

/** What the notifications' page says of them, as it changes. */
function useNotifyState(): NotifyState {
  const [state, setState] = useState<NotifyState>(notifyState);
  useEffect(() => onNotifyChange(() => setState(notifyState())), []);
  return state;
}

/**
 * Whether notifications were asked for here and do not arrive: the browser blocks them since, or
 * the server or the gateway cannot wake it. (Not where a browser has no push at all: they come
 * while a tab is open, which their page says.)
 */
function useNotArriving(client: Client, state: NotifyState): boolean {
  const [silent, setSilent] = useState(false);
  const asking = state === "on" && webPushBuilt() && browserPushes();
  useEffect(() => {
    setSilent(false);
    if (!asking) return;
    let current = true;
    void checkWebPush(client).then((check) => current && setSilent(check.found === "not-known" || check.found === "no-gateway"));
    return () => {
      current = false;
    };
  }, [client, asking]);
  return silent || (state === "blocked" && notificationsWanted());
}

export function SettingsList({
  client,
  security,
  person,
  muted,
  here,
  advice,
  onGo,
  onSignOut,
  signingOut,
}: {
  client: Client;
  security: Security;
  /** Who is signed in, as the server has them; undefined until it said so. */
  person?: Person;
  /** How many rooms are muted, where the whole list of rooms is known. */
  muted?: number;
  /** The page that stands beside the list, on a wide window. */
  here?: SettingsPage;
  /** What the account's safety asks for (Security.tsx), over the list. */
  advice?: ReactNode;
  onGo: (page: SettingsPage) => void;
  onSignOut: () => void;
  /** While what signing out would cost is looked into. */
  signingOut: boolean;
}) {
  const state = useNotifyState();
  const notArriving = useNotArriving(client, state);
  const [look, setLook] = useState(appearanceNow);
  useEffect(() => watchLook(() => setLook(appearanceNow())), []);
  const now: Partial<Record<SettingsPage, string>> = {
    security: securityNow(security),
    notifications: notificationsNow(state, muted),
    appearance: look,
    language: languageNow(),
    about: versionLabel,
  };
  // (The page that stands beside the list, opened by a link: its row in sight.)
  const list = useRef<HTMLElement>(null);
  // (A frame later: the dialog around it opens after this.)
  useEffect(() => {
    const frame = requestAnimationFrame(() => void list.current?.querySelector("[aria-current='page']")?.scrollIntoView({ block: "nearest" }));
    return () => cancelAnimationFrame(frame);
  }, [here]);
  const name = person?.display_name ?? localpart(client.userId);
  // (A page beside the list is one that is chosen; else the row leads to it.)
  const row = (page: SettingsPage) =>
    ({
      onClick: () => onGo(page),
      selected: here === page,
      "aria-current": here === page ? "page" : undefined,
      "data-testid": `settings-${page}`,
      className: "outset",
    }) as const;
  return (
    <nav ref={list} className="settings-list" aria-label={t("Settings")}>
      {advice}
      {notArriving && (
        <Banner
          tone="warning"
          icon="bell-off"
          className="settings-silent"
          text={t("Notifications do not arrive in this browser.")}
          actions={[{ label: t("See why"), main: true, onClick: () => onGo("notifications") }]}
        />
      )}
      <section className="group rows">
        <ListRow {...row("account")} density="two-line" headline={name} supporting={client.userId} leading={{ avatar: { client, id: client.userId, url: person?.avatar_url, name } }} trailing="chevron" />
      </section>
      {GROUPS.map((pages) => (
        <section key={pages[0]} className="group rows">
          {pages.map((page) => (
            <ListRow key={page} {...row(page)} density="one-line" wrap headline={PAGE_NAMES[page]} supporting={now[page]} leading={{ icon: PAGE_ICONS[page] }} trailing="chevron" />
          ))}
        </section>
      ))}
      <button type="button" className="outlined sign-out" onClick={onSignOut} disabled={signingOut}>
        {t("Sign out")}
      </button>
    </nav>
  );
}
