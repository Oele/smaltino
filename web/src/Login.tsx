import { t } from "./i18n";
import { type FormEvent, useEffect, useRef, useState } from "react";
import { Client, type KeptAccount, type SignInAgain, type SignInWays, signInWays, type Unread } from "./core";
import { QrSignInDialog } from "./QrSignIn";
import { ErrorText } from "./ErrorText";
import { TextInput } from "./TextInput";
import { loadSiteConfig, siteConfigNow } from "./siteConfig";
import { webAddress } from "./webAddress";

const LAST_SERVER_KEY = "smaltino.last-server";

export function Login({
  error,
  again,
  unread,
  onSignedIn,
  back,
  onBack,
  onForget,
  onReadAgain,
}: {
  error?: string;
  /**
   * The account whose server ended its sign-in but kept its device: the form signs in again
   * as that device, its server and name given (`Client.loginAgain`).
   */
  again?: SignInAgain;
  /**
   * The account that could not be brought back from what was kept of it (`Unread`): its
   * server and name, when known, are given to sign in as a new device in its place.
   */
  unread?: Unread;
  onSignedIn: (client: Client) => void;
  /** The account to go back to, when this is for adding one, or for signing in again. */
  back?: KeptAccount;
  onBack?: () => void;
  /** Lets go of the account that was to sign in again, or that could not be brought back, instead. */
  onForget?: () => void;
  /** Reads what was kept of the account that could not be brought back again ("Try again"). */
  onReadAgain?: () => void;
}) {
  // The server used here before, else the one whoever hosts this copy of the app suggests
  // (config.json beside the page: siteConfig.ts), else none. For an account that was kept but
  // could not be read, neither: it may be another account's, and the password would go there.
  const [homeserver, setHomeserver] = useState(() => {
    if (again) return again.homeserver;
    if (unread) return unread.homeserver ?? "";
    return localStorage.getItem(LAST_SERVER_KEY) ?? siteConfigNow()?.defaultServer ?? "";
  });
  // Whether the field has been typed in: a suggestion that comes later leaves it as it is.
  const typed = useRef(false);
  const [username, setUsername] = useState(again?.userId ?? unread?.userId ?? "");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState(error);
  // The sign-in under way at the server's page: `waiting` for as long as it can be cancelled
  // (until the browser has come back), `active` until it has ended.
  const [waiting, setWaiting] = useState<AbortController>();
  const [cancelled, setCancelled] = useState(false); // By the user, until something else is done here.
  const active = useRef<AbortController>(undefined);
  useEffect(() => () => active.current?.abort(), []);
  // Signing in with a QR code that a device signed in already scans.
  const [byQr, setByQr] = useState(false);

  // How the server that is typed signs people in, once it has said; asked when the field
  // is left, and for a server that was filled in from last time.
  const [ways, setWays] = useState<{ of: string; ways: SignInWays }>();
  // (An object for each time it is asked: an answer still on its way when the field was
  // edited is let be, also where the same name has been typed again since.)
  const asked = useRef<{ server: string }>(undefined);
  function editServer(value: string) {
    typed.current = true;
    setCancelled(false);
    if (value.trim() !== homeserver.trim()) {
      asked.current = undefined;
      setWays(undefined);
    }
    setHomeserver(value);
  }
  function askWays() {
    askWaysOf(homeserver.trim());
  }
  function askWaysOf(server: string) {
    if (!server || asked.current?.server === server) return;
    const request = { server };
    asked.current = request;
    signInWays(server).then(
      (found) => asked.current === request && setWays({ of: server, ways: found }),
      // A server that cannot be asked now is asked again at the next try; the form stays as it is.
      () => asked.current === request && (asked.current = undefined),
    );
  }
  useEffect(askWays, []); // eslint-disable-line react-hooks/exhaustive-deps
  // The host's suggestion, where it was not read yet when the form opened (it is asked for as
  // the page loads: main.tsx), and nothing came before it: filled in when it comes, as long as
  // nothing has been typed meanwhile.
  useEffect(() => {
    if (homeserver !== "" || again || unread || siteConfigNow()) return;
    let current = true;
    loadSiteConfig().then(({ defaultServer }) => {
      if (!current || typed.current || !defaultServer) return;
      setHomeserver(defaultServer);
      askWaysOf(defaultServer);
    });
    return () => {
      current = false;
    };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  const known = ways && ways.of === homeserver.trim() ? ways.ways : undefined;
  // At the server's own page, where the server offers nothing else.
  const throughBrowser = known !== undefined && (known.browser || known.sso);
  // (An account that signed in at the server's page signs in again there.)
  const inBrowser = (throughBrowser && !known.password) || again?.oauth === true;
  // An account can be made there too, where the server says so; not on the way back to an
  // account that is here already.
  const mayCreate = !again && !unread && known?.browser === true && known.create;
  // Whether there is enough to sign in with: a server, and a name and a password where they
  // are typed here. Until then the button cannot be pressed, and looks it, as on Android and iOS.
  const complete = homeserver.trim() !== "" && (inBrowser || (username.trim() !== "" && password !== ""));

  /**
   * Signs in at the server's page, in a window opened for it by this click; or, with `create`,
   * makes an account there, which signs in with it.
   */
  async function signInInBrowser(create = false) {
    if (busy || active.current || (create && !mayCreate)) return;
    const controller = new AbortController();
    active.current = controller;
    setCancelled(false);
    setWaiting(controller);
    setBusy(true);
    setProblem(undefined);
    // Opened at once, while the browser still knows it was asked for: later it would be stopped as unasked.
    const opened = window.open("about:blank", "_blank");
    // The page has the window, to send it to the server; the server's pages (or those of
    // whoever it signs people in with) have no hold on the page that opened it.
    if (opened) opened.opener = null;
    // The window goes with the sign-in, at once. Not always, though: the pages of a server that
    // keep themselves apart from the page that opened them (Cross-Origin-Opener-Policy) are out
    // of its reach, and the form says to close the window where it is still there.
    const close = () => opened?.close();
    controller.signal.addEventListener("abort", close, { once: true });
    try {
      // The newer way where the server has it; the older one where that is all there is.
      const sso = again?.oauth ? false : known?.browser !== true;
      const client = await Client.loginInBrowser(homeserver.trim(), { sso, again, create }, (url) => {
        // The server's page: an address on the web, and nothing that runs where it is opened.
        const page = webAddress(url);
        if (!page) throw new Error(t("The server gave an address that is not a web page: {address}", { address: url }));
        // (The user closed it before the server's address was there.)
        if (opened?.closed) controller.abort();
        else if (opened) opened.location.href = page;
        else location.assign(page);
      }, controller.signal, () => setWaiting(undefined));
      localStorage.setItem(LAST_SERVER_KEY, homeserver.trim());
      onSignedIn(client);
    } catch (e) {
      active.current = undefined;
      setWaiting(undefined);
      setBusy(false);
      if (controller.signal.aborted) {
        setCancelled(true);
      } else {
        setProblem(e instanceof Error ? e.message : String(e));
        close();
      }
    } finally {
      controller.signal.removeEventListener("abort", close);
    }
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (busy || !complete) return;
    if (inBrowser) return signInInBrowser();
    setCancelled(false);
    setBusy(true);
    setProblem(undefined);
    try {
      const client = again ? await Client.loginAgain(again, password) : await Client.login(homeserver.trim(), username.trim(), password);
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
        <h1>Smaltino</h1>
        <TextInput
          label={t("Server")}
          name="homeserver"
          inputMode="url"
          value={homeserver}
          onChange={editServer}
          onBlur={askWays}
          placeholder="example.org"
          autoCapitalize="none"
          autoCorrect="off"
          spellCheck={false}
          readOnly={again !== undefined || busy}
          required
        />
        {(!inBrowser || again) && (
          <TextInput
            label={t("Username")}
            name="username"
            value={username}
            onChange={setUsername}
            autoComplete="username"
            autoCapitalize="none"
            autoCorrect="off"
            spellCheck={false}
            // (Signing in again is as this account and none other.)
            readOnly={again !== undefined}
            required
          />
        )}
        {inBrowser ? (
          <p className="muted small">{t("This server has its own sign-in page. It opens in a window of its own; your password is typed there, not here.")}</p>
        ) : (
          <TextInput
            label={t("Password")}
            kind="password"
            name="password"
            value={password}
            onChange={setPassword}
            autoComplete="current-password"
            required
          />
        )}
        {problem && <ErrorText text={problem} assertive />}
        {cancelled && (
          <p role="status" className="muted small">
            {t("Cancelled in Smaltino. Close the server's window if it is still open.")}
          </p>
        )}
        <button className="filled" type="submit" disabled={busy || !complete}>
          {busy ? (inBrowser || waiting ? t("Waiting for you to sign in at the server's page…") : t("Signing in…")) : inBrowser ? t("Sign in at {server}", { server: homeserver.trim() }) : t("Sign in")}
        </button>
        {waiting && (
          <button type="button" className="link" onClick={() => waiting.abort()}>
            {t("Cancel")}
          </button>
        )}
        {/* Read again, where it may be read now: its databases could not be opened for a while, say. */}
        {onReadAgain && (
          <button type="button" className="link" disabled={busy} onClick={onReadAgain}>
            {t("Try again")}
          </button>
        )}
        {throughBrowser && known.password && !again?.oauth && (
          <button type="button" className="link" disabled={busy} onClick={() => signInInBrowser()}>
            {t("Sign in at the server's own page instead")}
          </button>
        )}
        {/* (A server with no such page, or that lets nobody make an account, is offered none.) */}
        {mayCreate && (
          <button type="button" className="outlined" disabled={busy} onClick={() => signInInBrowser(true)}>
            {t("Create account")}
          </button>
        )}
        {/* With a QR code: where the server signs in through OAuth 2.0, which that needs (as a
            new device: not to sign in again). */}
        {known?.browser && !again && (
          <button type="button" className="link" disabled={busy} onClick={() => {
            setCancelled(false);
            setByQr(true);
          }}>
            {t("Sign in with a QR code")}
          </button>
        )}
        {onForget && (
          <button type="button" className="link" disabled={busy} onClick={onForget}>
            {t("Sign out instead")}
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
