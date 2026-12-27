import { t } from "./i18n";
import { type ReactNode, useEffect, useRef, useState } from "react";
import QRCode from "qrcode";
import { Client, type QrControls, type QrStep } from "./core";
import { IconButton } from "./Icon";
import { ErrorText } from "./ErrorText";
import { Button } from "./Button";
import { LoadingView } from "./Loading";
import { TextInput } from "./TextInput";
import { webAddress } from "./webAddress";

// Signing in with a QR code (MSC4388, or MSC4108 where the server has only that): a new
// device and one signed in already find each other through the server, one showing a code
// and the other scanning it; two digits confirm each to the other; the user approves the new
// device at the server's page; the device that was signed in hands over its keys. Here a
// browser shows the code: as a new device, for a phone signed in to scan; or as the device
// signed in, for a new phone to scan. (A browser does not scan.) As on Android.

/** How far a QR sign-in has come, of `STAGES`: the code, the check, the approval, the keys. */
function stageOf(step: QrStep | undefined): number {
  switch (step?.step) {
    case undefined:
    case "show_code":
      return 1;
    case "type_check_code":
    case "tell_check_code":
      return 2;
    case "approve":
    case "awaiting_approval":
      return 3;
    default:
      return 4;
  }
}

const STAGES = 4;

/**
 * A QR sign-in as a screen of its own that fills the window, step by step, as on Android: what it is at the top with the way out, how far it has come,
 * and what this step asks. A click beside it cannot close it, as one beside a small dialog
 * did; only Cancel (Close once it is done) or Escape does.
 */
function QrScreen({ title, step, onClose, children }: { title: string; step?: QrStep; onClose: () => void; children: ReactNode }) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = ref.current;
    if (dialog && !dialog.open) dialog.showModal();
  }, []);
  const stage = stageOf(step);
  const done = step?.step === "done";
  const where = t("Step {n} of {all}", { n: stage, all: STAGES });
  return (
    <dialog
      ref={ref}
      className="qr-screen"
      aria-label={title}
      onClose={(event) => {
        if (event.target === ref.current) onClose();
      }}
    >
      <header>
        <IconButton icon="close" label={done ? t("Close") : t("Cancel")} onClick={onClose} />
        <h2>{title}</h2>
      </header>
      <div className="qr-progress">
        <progress max={STAGES} value={stage} aria-label={where} />
        <span className="muted small">{where}</span>
      </div>
      <div className="qr-screen-body">{children}</div>
      <footer>
        {done ? (
          <button className="filled" type="button" onClick={onClose}>
            {t("Close")}
          </button>
        ) : (
          <button type="button" className="link" onClick={onClose}>
            {t("Cancel")}
          </button>
        )}
      </footer>
    </dialog>
  );
}

/**
 * A QR code of `code`'s bytes (byte mode), as a picture: always dark on light, as a camera
 * wants it. (The bytes themselves are on the page in development builds only, for the tests
 * to scan.)
 */
export function QrCode({ code, label }: { code: number[]; label: string }) {
  const [picture, setPicture] = useState<string>();
  useEffect(() => {
    let current = true;
    void QRCode.toDataURL([{ data: Uint8Array.from(code), mode: "byte" }], { errorCorrectionLevel: "M", margin: 2, width: 288 }).then(
      (url) => current && setPicture(url),
    );
    return () => {
      current = false;
    };
  }, [code]);
  return picture ? <img className="qr-code" src={picture} alt={label} data-code={import.meta.env.DEV || import.meta.env.VITE_SMALTINO_VERSION === "test-built" ? code.join(",") : undefined} width={288} height={288} /> : null;
}

/** What one step of a QR sign-in asks of the user, on this device. */
function StepShown({ step, controls, newDevice }: { step: QrStep; controls: QrControls; newDevice: boolean }) {
  const [digits, setDigits] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  const act = (what: Promise<void>) => {
    setBusy(true);
    setProblem(undefined);
    what.catch((e) => setProblem(e instanceof Error ? e.message : String(e))).finally(() => setBusy(false));
  };
  switch (step.step) {
    case "show_code":
      return (
        <div className="qr-step">
          <QrCode code={step.code} label={t("QR code to sign in with")} />
          <p>
            {newDevice
              ? t("On a device where you are signed in, open Smaltino (or Element): Account, Devices, “Link a new device”, and scan this code.")
              : t("On the new device, choose “Sign in with a QR code” in Smaltino (or Element), and scan this code.")}
          </p>
        </div>
      );
    case "type_check_code":
      return (
        <form
          className="qr-step stack"
          onSubmit={(e) => {
            e.preventDefault();
            act(controls.enterCheckCode(digits));
          }}
        >
          <TextInput kind="code" digits={2} label={t("The two digits the other device shows")} value={digits} onChange={setDigits} autoComplete="one-time-code" autoFocus />
          {problem && <ErrorText text={problem} assertive />}
          <button className="filled" type="submit" disabled={busy || digits.length !== 2}>
            {t("Continue")}
          </button>
        </form>
      );
    case "tell_check_code":
      return (
        <div className="qr-step">
          <p>{t("Type these two digits on the other device:")}</p>
          <p className="check-code" aria-label={t("Check code {digits}", { digits: step.digits })}>
            {step.digits}
          </p>
        </div>
      );
    case "approve":
      return (
        <div className="qr-step stack">
          <p>{t("Approve the new device at your server: its page opens in a new tab. Check that it shows the code the new device shows, and allow it there.")}</p>
          {problem && <ErrorText text={problem} assertive />}
          <button className="filled"
            type="button"
            disabled={busy}
            onClick={() => {
              const page = webAddress(step.url);
              if (page) window.open(page, "_blank", "noopener");
              act(controls.approvalOpened());
            }}
          >
            {t("Open the page to approve")}
          </button>
        </div>
      );
    case "awaiting_approval":
      // The server's page there shows the same code: that is how the user knows it is this
      // device they let in.
      return (
        <div className="qr-step">
          <p>{t("Approve the sign-in on your other device. Check that the page there shows this code:")}</p>
          <p className="approval-code" aria-label={t("Code {code}", { code: step.code.split("").join(" ") })}>
            {step.code}
          </p>
        </div>
      );
    case "handing_over":
      return <p className="qr-step">{t("Handing over your keys…")}</p>;
    case "done":
      return <p className="qr-step">{newDevice ? t("Signed in.") : t("The new device is signed in, and verified.")}</p>;
  }
}

/** As a new device: signs in at `homeserver` by a code shown here. */
export function QrSignInDialog({ homeserver, onSignedIn, onClose }: { homeserver: string; onSignedIn: (client: Client) => void; onClose: () => void }) {
  const [step, setStep] = useState<QrStep>();
  const [controls, setControls] = useState<QrControls>();
  const [problem, setProblem] = useState<string>();
  const [attempt, setAttempt] = useState(0);
  // One sign-in for each attempt: an effect may run twice (React's strict mode, in
  // development), and two would race on one rendezvous. What a former attempt says is let go.
  const begun = useRef(-1);
  useEffect(() => {
    if (begun.current === attempt) return;
    begun.current = attempt;
    const mine = attempt;
    setStep(undefined);
    setProblem(undefined);
    void Client.signInWithQr(homeserver, (now) => mine === begun.current && setStep(now)).then(
      ({ controls, signedIn }) => {
        setControls(controls);
        signedIn.then(
          (client) => mine === begun.current && onSignedIn(client),
          (e) => mine === begun.current && setProblem(e instanceof Error ? e.message : String(e)),
        );
      },
      (e) => setProblem(e instanceof Error ? e.message : String(e)),
    );
  }, [homeserver, attempt]); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <QrScreen
      title={t("Sign in with a QR code")}
      step={problem ? undefined : step}
      onClose={() => {
        void controls?.cancel();
        onClose();
      }}
    >
      <div className="qr-sign-in stack">
        {/* A failure is not the view's main action: "Try again" outlined. */}
        {problem ? (
          <>
            <ErrorText text={problem} assertive />
            <Button kind="outlined" onClick={() => setAttempt((n) => n + 1)}>
              {t("Try again")}
            </Button>
          </>
        ) : step && controls ? (
          <StepShown step={step} controls={controls} newDevice />
        ) : (
          <LoadingView words={t("Getting a code…")} />
        )}
      </div>
    </QrScreen>
  );
}

/**
 * As the device signed in: lets a new device in by a code shown here, or by `scanned`, the
 * code the new device shows (a browser does not scan: the tests hand it in, `LinkDevice`).
 */
export function LinkDeviceDialog({ client, scanned, onClose }: { client: Client; scanned?: Uint8Array; onClose: () => void }) {
  const [step, setStep] = useState<QrStep>();
  const [controls, setControls] = useState<QrControls>();
  const [problem, setProblem] = useState<string>();
  const [attempt, setAttempt] = useState(0);
  // One grant for each attempt, as above: two would race on one rendezvous.
  const begun = useRef(-1);
  useEffect(() => {
    if (begun.current === attempt) return;
    begun.current = attempt;
    const mine = attempt;
    setStep(undefined);
    setProblem(undefined);
    const { controls, done } = client.linkDevice((now) => mine === begun.current && setStep(now), scanned);
    setControls(controls);
    done.catch((e) => mine === begun.current && setProblem(e instanceof Error ? e.message : String(e)));
  }, [client, scanned, attempt]);
  return (
    <QrScreen
      title={t("Link a new device")}
      step={problem ? undefined : step}
      onClose={() => {
        void controls?.cancel();
        onClose();
      }}
    >
      <div className="qr-sign-in stack">
        {problem ? (
          <>
            <ErrorText text={problem} assertive />
            <Button kind="outlined" onClick={() => setAttempt((n) => n + 1)}>
              {t("Try again")}
            </Button>
          </>
        ) : step && controls ? (
          <StepShown step={step} controls={controls} newDevice={false} />
        ) : (
          <LoadingView words={t("Getting a code…")} />
        )}
      </div>
    </QrScreen>
  );
}
