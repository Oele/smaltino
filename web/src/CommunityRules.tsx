import { useState } from "react";
import { Button } from "./Button";
import type { Client, SignOutRisk } from "./core";
import { ConfirmDialog } from "./Dialog";
import { ErrorText } from "./ErrorText";
import { t } from "./i18n";

/** The community rules in full, on the project's site. */
export const RULES_PAGE = "https://smaltino.org/terms/";
/** Help with the app, on the project's site. */
export const HELP_PAGE = "https://smaltino.org/help/";
/** Where to write to the project. */
export const CONTACT_ADDRESS = "hello@smaltino.org";

/**
 * The community rules, agreed to once per account before the rooms are shown: after the
 * first sign-in, and once after the update for an account signed in before (what both app
 * stores ask of an app where people write to each other; the same words on Android and iOS).
 * The agreement is kept with the account (the core's `rules.rs`), so that its other devices
 * do not ask again. "I agree" goes on; the way back is signing out, asked first where that
 * would cost encrypted messages, in the words the account's own "Sign out" uses.
 */
export function CommunityRules({ client, onAgreed, onSignOut }: { client: Client; onAgreed: () => void; onSignOut: () => Promise<void> }) {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  const [question, setQuestion] = useState<Exclude<SignOutRisk, "nothing_encrypted">>();
  const act = (what: () => Promise<void>) => {
    setBusy(true);
    setProblem(undefined);
    what().catch((e) => {
      setBusy(false);
      setProblem(e instanceof Error ? e.message : String(e));
    });
  };
  return (
    <main className="center">
      <section className="login rules" aria-labelledby="rules-title">
        <h1 id="rules-title">{t("Community rules")}</h1>
        <h2>{t("Be kind")}</h2>
        <ul className="rules-points">
          <li>{t("smaltino has no tolerance for objectionable content or abusive users.")}</li>
          <li>{t("You can report messages, people and rooms, and ignore people: you then no longer see what they write.")}</li>
          <li>{t("Reports go to the moderators of your server, who decide what to do.")}</li>
        </ul>
        <a className="rules-link" href={RULES_PAGE} target="_blank" rel="noopener noreferrer">
          {t("Read the full community rules")}
        </a>
        {problem && <ErrorText text={problem} assertive />}
        <Button
          kind="filled"
          disabled={busy}
          onClick={() =>
            act(async () => {
              await client.agreeToRules();
              onAgreed();
            })
          }
        >
          {t("I agree")}
        </Button>
        <Button
          kind="text"
          disabled={busy}
          onClick={() =>
            act(async () => {
              const risk = await client.signOutRisk();
              if (risk === "nothing_encrypted") return onSignOut();
              setQuestion(risk);
              setBusy(false);
            })
          }
        >
          {t("Sign out")}
        </Button>
      </section>
      {question && (
        <ConfirmDialog
          title={
            { last_device: t("Sign out without recovery?"), other_devices: t("Sign out?"), key_needed: t("Do you have your recovery key?") }[question]
          }
          text={
            {
              last_device: t(
                "This is your account's only device, and there is no recovery key. If you sign out, your encrypted messages are lost for good: no device can read them again.",
              ),
              other_devices: t("There is no recovery key, so your encrypted messages stay readable on your other devices only."),
              key_needed: t("You need it to read your encrypted messages when you sign in again."),
            }[question]
          }
          action={question === "last_device" ? t("Sign out anyway") : t("Sign out")}
          busyAction={t("Signing out…")}
          danger={question === "last_device"}
          onConfirm={onSignOut}
          onCancel={() => setQuestion(undefined)}
        />
      )}
    </main>
  );
}
