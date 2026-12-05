import { t } from "./i18n";
import { type FormEvent, useEffect, useRef, useState } from "react";
import { Client, type KeptAccount, type SignInWays, signInWays } from "./core";
import { QrSignInDialog } from "./QrSignIn";
import { ErrorText } from "./ErrorText";
import { TextInput } from "./TextInput";
import { webAddress } from "./webAddress";

const LAST_SERVER_KEY = "smaltino.last-server";

export function Login({
  error,
  onSignedIn,
  back,
  onBack,
}: {
  error?: string;
  onSignedIn: (client: Client) => void;
  /** The account to go back to, when this is for adding one. */
  back?: KeptAccount;
  onBack?: () => void;
}) {
  // The server used here before, or the one this copy of the app was published for.
  const [homeserver, setHomeserver] = useState(
    () => localStorage.getItem(LAST_SERVER_KEY) ?? import.meta.env.VITE_SMALTINO_SERVER ?? "",
  );
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState(error);
  // Signing in with a QR code that a device signed in already scans.
  const [byQr, setByQr] = useState(false);

  // How the server that is typed signs people in, once it has said; asked when the field
  // is left, and for a server that was filled in from last time.
  const [ways, setWays] = useState<{ of: string; ways: SignInWays }>();
  const asked = useRef("");
  function askWays() {
    const server = homeserver.trim();
    if (!server || asked.current === server) return;
    asked.current = server;
    signInWays(server).then(
      (found) => asked.current === server && setWays({ of: server, ways: found }),
      // A server that cannot be asked now is asked again at the next try; the form stays as it is.
      () => asked.current === server && (asked.current = ""),
    );
  }
  useEffect(askWays, []); // eslint-disable-line react-hooks/exhaustive-deps
  const known = ways && ways.of === homeserver.trim() ? ways.ways : undefined;
  // At the server's own page, where the server offers nothing else.
  const throughBrowser = known !== undefined && (known.browser || known.sso);
  const inBrowser = throughBrowser && !known.password;

  /** Signs in at the server's page, in a window opened for it by this click. */
  async function signInInBrowser() {
    setBusy(true);
    setProblem(undefined);
    // Opened at once, while the browser still knows it was asked for: later it would be stopped as unasked.
    const opened = window.open("about:blank", "_blank");
    // The page has the window, to send it to the server; the server's pages (or those of
    // whoever it signs people in with) have no hold on the page that opened it.
    if (opened) opened.opener = null;
    try {
      // The newer way where the server has it; the older one where that is all there is.
      const client = await Client.loginInBrowser(homeserver.trim(), known?.browser !== true, (url) => {
        // The server's page: an address on the web, and nothing that runs where it is opened.
        const page = webAddress(url);
        if (!page) throw new Error(t("The server gave an address that is not a web page: {address}", { address: url }));
        if (opened) opened.location.href = page;
        else location.assign(page);
      });
      localStorage.setItem(LAST_SERVER_KEY, homeserver.trim());
      onSignedIn(client);
    } catch (e) {
      opened?.close();
      setProblem(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (inBrowser) return signInInBrowser();
    setBusy(true);
    setProblem(undefined);
    try {
      const client = await Client.login(homeserver.trim(), username.trim(), password);
      localStorage.setItem(LAST_SERVER_KEY, homeserver.trim());
      onSignedIn(client);
    } catch (e) {
      setProblem(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  }

  return (
    <main className="center">
      <form className="login" onSubmit={submit}>
        <h1>smaltino</h1>
        <TextInput
          label={t("Server")}
          name="homeserver"
          inputMode="url"
          value={homeserver}
          onChange={setHomeserver}
          onBlur={askWays}
          placeholder="example.org"
          autoCapitalize="none"
          autoCorrect="off"
          spellCheck={false}
          required
        />
        {inBrowser ? (
          <p className="muted small">{t("This server has its own sign-in page. It opens in a window of its own; your password is typed there, not here.")}</p>
        ) : (
          <>
          <TextInput
            label={t("Username")}
            name="username"
            value={username}
            onChange={setUsername}
            autoComplete="username"
            autoCapitalize="none"
            autoCorrect="off"
            spellCheck={false}
            required
          />
          <TextInput
            label={t("Password")}
            kind="password"
            name="password"
            value={password}
            onChange={setPassword}
            autoComplete="current-password"
            required
          />
          </>
        )}
        {problem && <ErrorText text={problem} assertive />}
        <button className="filled" type="submit" disabled={busy}>
          {busy ? (inBrowser ? t("Waiting for you to sign in at the server's page…") : t("Signing in…")) : inBrowser ? t("Sign in at {server}", { server: homeserver.trim() }) : t("Sign in")}
        </button>
        {/* With a QR code: where the server signs in through OAuth 2.0, which that needs. */}
        {known?.browser && (
          <button type="button" className="link" disabled={busy} onClick={() => setByQr(true)}>
            {t("Sign in with a QR code")}
          </button>
        )}
        {throughBrowser && known.password && (
          <button type="button" className="link" disabled={busy} onClick={signInInBrowser}>
            {t("Sign in at the server's own page instead")}
          </button>
        )}
        {back && (
          <button type="button" className="link" disabled={busy} onClick={onBack}>
            {t("Back to {name}", { name: back.name ?? back.userId })}
          </button>
        )}
      </form>
      {/* (Beside the form, not in it: the dialog has a form of its own.) */}
      {byQr && (
        <QrSignInDialog
          homeserver={homeserver.trim()}
          onClose={() => setByQr(false)}
          onSignedIn={(client) => {
            localStorage.setItem(LAST_SERVER_KEY, homeserver.trim());
            onSignedIn(client);
          }}
        />
      )}
    </main>
  );
}
