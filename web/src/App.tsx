import { t } from "./i18n";
import { useEffect, useState } from "react";
import { Chat } from "./Chat";
import { accounts, adding, Client, NotRestored, setAdding, signInAgain, type SignInAgain, switchTo, type Unread, unreadList } from "./core";
import { Login } from "./Login";
import { LoadingView } from "./Loading";
import { claimTab, takeOverTab } from "./tab";
import { stopWebPush } from "./webPush";

type Stage =
  | { name: "starting" }
  | { name: "elsewhere" }
  // `again`: the account on screen is to sign in again as its device (`SignInAgain`);
  // `unread`: it could not be brought back from what was kept of it (`Unread`).
  | { name: "signed-out"; error?: string; again?: SignInAgain; unread?: Unread }
  // Signed in: the rooms at once, but for a device that has just signed in (`fresh`), which is
  // confirmed first (ConfirmDevice.tsx). The community rules are not asked for here: the stores
  // require that of a chat app, so only the store builds ask (iOS, Android's Google Play
  // build). The rules are the server's and its community's; About links them (projectSite.ts).
  | { name: "signed-in"; client: Client; fresh: boolean };

/**
 * The client this page is signing out of, from the moment the user asked. The server refuses
 * its token as soon as it has the sign-out, and a request of the client's that it answers
 * after that (one that set out beside the sign-out: the account's email addresses, asked for
 * as its profile opens) makes the core say that the device was signed out. That is no news
 * here, and the page goes on with the sign-out as asked: to the next account, if there is
 * one, rather than to the form saying this device was signed out (Android waits for its own
 * sign-out in the same case, Account.kt; iOS stops listening first, Account.swift).
 */
let signingOut: Client | undefined;

/** Signs out from the page: this browser is no longer woken for the account, and the page starts again. */
async function signOut(client: Client) {
  signingOut = client;
  try {
    await stopWebPush(client).catch(() => undefined);
    await client.logout();
  } catch (error) {
    // Still signed in here: what the server says of the session counts again.
    signingOut = undefined;
    throw error;
  }
  location.reload();
}

/** The session, once this tab is the one that may use it; "elsewhere" while another tab is. */
async function start(taking: "if-free" | "over"): Promise<Client | undefined | "elsewhere"> {
  if (taking === "over") await takeOverTab();
  else if (!(await claimTab())) return "elsewhere";
  return Client.restore();
}

/** Something to tell the user on the sign-in form after the page has been loaded again. */
const NOTICE_KEY = "smaltino.notice";

function takeNotice(): string | undefined {
  const notice = sessionStorage.getItem(NOTICE_KEY) ?? undefined;
  sessionStorage.removeItem(NOTICE_KEY);
  return notice;
}

// One start per page load, also when React runs effects twice in development.
let starting: ReturnType<typeof start> | undefined;

export function App() {
  const [stage, setStage] = useState<Stage>({ name: "starting" });

  function follow(started: ReturnType<typeof start>, current: () => boolean) {
    started.then(
      (client) => {
        if (!current()) return;
        if (client === "elsewhere") setStage({ name: "elsewhere" });
        else if (client) setStage({ name: "signed-in", client, fresh: false });
        else {
          const waiting = signInAgain();
          // Signing in as the same device locks the server field. Without its server,
          // keep this account and offer the editable recovery form instead.
          const again = waiting?.homeserver.trim() ? waiting : undefined;
          const unread: Unread | undefined = waiting && !again ? { userId: waiting.userId, lost: true } : unreadList();
          const notice =
            takeNotice() ??
            (again ? t("Sign in again to go on. This device keeps its messages and keys.") : unread && t("A sign-in kept on this device could not be read. Sign in again."));
          setStage({ name: "signed-out", error: notice, again, unread });
        }
      },
      (error) => {
        if (!current()) return;
        if (!(error instanceof NotRestored)) return setStage({ name: "signed-out", error: String(error) });
        // What was kept of the account could not be brought back: it stays as it is, to be
        // tried again, or let go of as the user chooses.
        console.warn("a kept session could not be brought back:", error.cause);
        setStage({ name: "signed-out", error: t("A sign-in kept on this device could not be read. Sign in again."), unread: error.unread });
      },
    );
  }

  useEffect(() => {
    let current = true;
    follow((starting ??= start("if-free")), () => current);
    return () => {
      current = false;
    };
  }, []);

  switch (stage.name) {
    case "starting":
      return (
        <main aria-busy="true">
          <LoadingView words={t("Starting…")} />
        </main>
      );
    case "elsewhere":
      return (
        <main className="center">
          <div className="login">
            <h1>Smaltino</h1>
            <p>
              {t("Smaltino is open in another tab or window of this browser. It works in one place at a time, because both would be writing to the same local data.")}
            </p>
            <button className="filled"
              onClick={() => {
                setStage({ name: "starting" });
                follow((starting = start("over")), () => true);
              }}
            >
              {t("Use it here")}
            </button>
          </div>
        </main>
      );
    case "signed-out": {
      const { again, unread } = stage;
      // Come here to add an account, there is a way back to the one that was on screen; or
      // to sign in again as one, or for one that could not be brought back, to another
      // account of this browser.
      const other = again?.userId ?? unread?.userId;
      const back = other ? accounts().find((account) => account.userId !== other) : adding() ? accounts()[0] : undefined;
      return (
        <Login
          error={stage.error}
          again={again}
          unread={unread}
          // (Signed in again as its device, an account goes on as it was.)
          onSignedIn={(client) => setStage({ name: "signed-in", client, fresh: !again })}
          back={back}
          onBack={() => {
            if (back) switchTo(back.userId);
            setAdding(false);
            location.reload();
          }}
          onForget={
            (again &&
              (async () => {
                // (Where Chat keeps the room that was open: `openKey` there.)
                localStorage.removeItem(`smaltino.open-room.${again.userId}`);
                await Client.forgetSignInAgain(again);
                location.reload();
              })) ||
            (unread &&
              (async () => {
                if (unread.userId) localStorage.removeItem(`smaltino.open-room.${unread.userId}`);
                await Client.forgetUnread(unread);
                location.reload();
              }))
          }
          // Read again, as a new start of the page does: where it may be read now.
          onReadAgain={unread && !unread.lost ? () => location.reload() : undefined}
        />
      );
    }
    case "signed-in":
      return (
        <Chat
          client={stage.client}
          fresh={stage.fresh}
          onSignOut={() => signOut(stage.client)}
          onSignedOut={async () => {
            // (Or by the sign-out asked for here, which goes on by itself: `signingOut`.)
            if (signingOut === stage.client) return;
            // Ended from somewhere else: there is nothing to tell the server.
            await stage.client.forget();
            sessionStorage.setItem(NOTICE_KEY, t("This device was signed out. Sign in again to go on."));
            // The form says so, also where other accounts stay; with the way back to them.
            if (accounts().length > 0) setAdding(true);
            location.reload();
          }}
          onSignInAgain={async () => {
            if (signingOut === stage.client) return;
            // Ended but for the device: the same form, for this account, after the reload.
            await stage.client.setAside();
            location.reload();
          }}
        />
      );
  }
}
