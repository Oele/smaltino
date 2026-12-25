import { useEffect, useState } from "react";
import { t } from "./i18n";
import { Button } from "./Button";
import type { Client, Security, SignOutRisk, Verification } from "./core";
import { ErrorText, errorWords } from "./ErrorText";
import { LoadingInline } from "./Loading";
import { Comparison, nothingConfirms, Recover, SignOutQuestion } from "./Security";

/** How long the device may be looked into before there is a way past it, in milliseconds. */
const SLOW = 8000;

/**
 * The step after signing in as a new device, before any conversation shows: confirming that it
 * is the user's, with the recovery key or from another device of theirs, so that it reads what
 * was said before and nobody is warned of it. As Android's DeviceCheck and iOS's.
 *
 * A device that needs none of it goes straight on: the account's first, one let in by QR code.
 * And nobody is held here: who cannot confirm now goes on without, and is told what that means;
 * the conversations then say that the device is not verified, as ever. Trust itself is the
 * core's: going on changes nothing of it.
 */
export function ConfirmDevice({
  client,
  security,
  verification,
  onDone,
  onSignOut,
}: {
  client: Client;
  /** Not there until the core has said. */
  security?: Security;
  /** With another device of the account. */
  verification: Verification;
  /** Confirmed, or to go on without. */
  onDone: () => void;
  /** Signs this account out of this browser. */
  onSignOut: () => void;
}) {
  const device = security?.device ?? "unknown";
  const comparing = verification.stage !== "idle";
  // Verified with the key typed here: said before going on. (A comparison says so itself.)
  const [tried, setTried] = useState(false);
  const through = device === "verified" && !comparing && !tried;
  useEffect(() => {
    if (through) onDone();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [through]);

  // A server that takes long to answer, or that is out of reach, holds nobody here either.
  const [slow, setSlow] = useState(false);
  // (Nor is the recovery key asked for before it is known whether there is one.)
  const unsure = device === "unknown" || (device === "unverified" && security?.recovery === "unknown");
  useEffect(() => {
    if (!unsure) return;
    const timer = setTimeout(() => setSlow(true), SLOW);
    return () => clearTimeout(timer);
  }, [unsure]);
  const looking = !comparing && (device === "unknown" || (unsure && !slow));
  const nothing = security !== undefined && device === "unverified" && !comparing && !looking && nothingConfirms(security);

  // "Can't confirm?" was asked: what going on without it means.
  const [helping, setHelping] = useState(false);
  const help = helping && device !== "verified" && !comparing && !nothing;

  const [problem, setProblem] = useState<string>();
  const [question, setQuestion] = useState<Exclude<SignOutRisk, "nothing_encrypted">>();
  const [weighing, setWeighing] = useState(false);
  /** As the account's own "Sign out" does: asked first where that would cost messages. */
  async function askToSignOut() {
    setWeighing(true);
    setProblem(undefined);
    try {
      const risk = await client.signOutRisk();
      if (risk === "nothing_encrypted") onSignOut();
      else setQuestion(risk);
    } catch (e) {
      setProblem(errorWords(e));
    } finally {
      setWeighing(false);
    }
  }

  let body;
  if (help) {
    body = (
      <>
        <p>{t("Some messages may be unreadable. You can verify this device later in your account.")}</p>
        <Button kind="filled" autoFocus onClick={() => setHelping(false)}>
          {t("Back")}
        </Button>
        <Button kind="outlined" onClick={onDone}>
          {t("Continue without confirming")}
        </Button>
      </>
    );
  } else if (comparing) {
    body = (
      <>
        <Comparison client={client} verification={verification} verified={device === "verified"} />
        {/* (In the account's dialog, closing it calls the comparison off.) */}
        {(verification.stage === "they_scanned" || verification.stage === "comparing" || verification.stage === "confirmed") && (
          <Button kind="text" onClick={() => client.endVerification().catch((e) => setProblem(errorWords(e)))}>
            {t("Cancel")}
          </Button>
        )}
      </>
    );
  } else if (through || looking || !security) {
    body = <LoadingInline words={t("Checking this device…")} />;
  } else if (device === "verified") {
    body = (
      <>
        <p role="status">
          {security?.backing_up ? t("This device is verified, and your message keys are backed up.") : t("This device is verified.")}
        </p>
        <Button kind="filled" autoFocus onClick={onDone}>
          {t("Continue")}
        </Button>
      </>
    );
  } else if (nothing) {
    body = (
      <>
        <p>{t("This account has no recovery key, and no other device that can confirm this one.")}</p>
        <p>{t("Messages from before cannot be read here. You can start over with a new identity later, in your account.")}</p>
        <Button kind="filled" autoFocus onClick={onDone}>
          {t("Continue")}
        </Button>
      </>
    );
  } else {
    body = <Recover client={client} security={security} onTry={() => setTried(true)} />;
  }

  return (
    <main className="center confirm-device">
      <div className="login">
        <header className="stack">
          {/* (Nothing is asked yet while the device is looked into, and most often nothing will be.) */}
          <h1>{help ? t("Can't confirm?") : through || looking ? "Smaltino" : t("Verify this device")}</h1>
          <p className="muted">{client.userId}</p>
        </header>
        {problem && <ErrorText text={problem} assertive />}
        {body}
        {!help && !comparing && !nothing && device !== "verified" && (!looking || slow) && (
          <Button kind="text" onClick={() => setHelping(true)}>
            {t("Can't confirm?")}
          </Button>
        )}
        <Button kind="text" disabled={weighing} onClick={() => void askToSignOut()}>
          {t("Sign out")}
        </Button>
        {question && (
          <SignOutQuestion client={client} risk={question} onSignOut={onSignOut} onCancel={() => setQuestion(undefined)} />
        )}
      </div>
    </main>
  );
}
