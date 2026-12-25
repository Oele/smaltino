import { useEffect, useState } from "react";
import { Banner } from "./Banner";
import type { Client, Device, IdentityReplaced } from "./core";
import { dayAndTime } from "./format";
import { t } from "./i18n";
import { ListRow } from "./ListRow";
import { webAddress } from "./webAddress";

// What is said where the account's identity was replaced on another device after this one was
// confirmed (the core's `Security.replaced`): that it was, on which device it was probably done,
// and the question whether that was the user. "Yes" leads on to confirming this device, "No" to
// what to do then: sign that device out, change the password, and start over with a new
// identity. As Android's ui/Replaced.kt and iOS's ReplacedView.swift.

/** The device it was probably done on, as it is named: what it calls itself, else its ID. */
const deviceOf = (replaced: IdentityReplaced) => replaced.device_name ?? replaced.device_id ?? undefined;

/** The question, over the list. */
export function ReplacedBanner({ replaced, onYes, onNo }: { replaced: IdentityReplaced; onYes: () => void; onNo: () => void }) {
  const name = deviceOf(replaced);
  return (
    <Banner
      tone="warning"
      icon="unverified"
      className="security-advice"
      title={t("Your account's identity was replaced")}
      text={name ? t("Was that you, on “{name}”?", { name }) : t("Was that you?")}
      actions={[
        { label: t("No"), onClick: onNo },
        { label: t("Yes"), main: true, onClick: onYes },
      ]}
    />
  );
}

/** What happened, before the ways to confirm this device again; and the way out for who did not do it. */
export function ReplacedNote({ replaced, onNotMe }: { replaced: IdentityReplaced; onNotMe: () => void }) {
  const name = deviceOf(replaced);
  return (
    <div className="stack replaced-note">
      <p>
        {name
          ? t("Your account's identity was replaced on another device, probably “{name}”.", { name })
          : t("Your account's identity was replaced on another device.")}
      </p>
      {replaced.noticed != null && <p className="muted small">{t("Noticed on this device: {when}", { when: dayAndTime(replaced.noticed) })}</p>}
      <p>{t("If that was you, confirm this device again. A recovery key from before that no longer works.")}</p>
      <ListRow className="outset" leading={{ icon: "unverified" }} headline={t("That was not me")} onClick={onNotMe} />
    </div>
  );
}

/**
 * What to do where it was not the user, over the list of devices: sign that device out (`suspect`,
 * the first of the list; none where it is not known, or signed out already), change the
 * password, and only then start over with an identity of their own: whoever made this one holds
 * its keys, but while they are signed in another would only be replaced again. Nothing of it is
 * done by itself. `onStartOver` leads to the account's Security page, which asks first.
 */
export function NotMe({
  client,
  replaced,
  suspect,
  onChangePassword,
  onStartOver,
}: {
  client: Client;
  replaced: IdentityReplaced;
  suspect?: Device;
  onChangePassword: () => void;
  onStartOver: () => void;
}) {
  const name = deviceOf(replaced);
  const page = useAccountPage(client);
  return (
    <div className="stack not-me">
      <p>{t("If that was not you, someone else may be signed in to your account. Do this now, in this order:")}</p>
      <ol className="steps">
        <li>
          {name === undefined
            ? t("Select every device below that is not yours, and sign it out.")
            : suspect
              ? t("Select “{name}” below and sign it out, with every other device that is not yours.", { name })
              : t("“{name}” is signed out. Sign out every other device that is not yours as well.", { name })}
        </li>
        <li>{t("Then change your password.")}</li>
        <li>{t("Then start over with a new identity.")}</li>
      </ol>
      {page ? (
        <a className="button-link" href={webAddress(page)} target="_blank" rel="noreferrer noopener">
          {t("Manage account")}
        </a>
      ) : (
        <ListRow className="outset" leading={{ icon: "key" }} headline={t("Change password")} onClick={onChangePassword} />
      )}
      <ListRow className="outset" leading={{ icon: "again" }} headline={t("Start over with a new identity")} wrap danger onClick={onStartOver} />
    </div>
  );
}

/** The server's own page for the account, where it has one: undefined while asked, null for an account with a password here. */
export function useAccountPage(client: Client): string | null | undefined {
  const [page, setPage] = useState<string | null>();
  useEffect(() => {
    let current = true;
    client.accountPage().then(
      (address) => current && setPage(address ?? null),
      () => current && setPage(null),
    );
    return () => {
      current = false;
    };
  }, [client]);
  return page;
}
