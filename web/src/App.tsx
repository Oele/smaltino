import { t } from "./i18n";
import { useEffect, useState } from "react";
import { Chat } from "./Chat";
import { accounts, adding, Client, setAdding, signInAgain, type SignInAgain, switchTo } from "./core";
import { Login } from "./Login";
import { LoadingView } from "./Loading";
import { claimTab, takeOverTab } from "./tab";
import { stopWebPush } from "./webPush";

type Stage =
  | { name: "starting" }
  | { name: "elsewhere" }
  // `again`: the account on screen is to sign in again as its device (`SignInAgain`).
  | { name: "signed-out"; error?: string; again?: SignInAgain }
  | { name: "signed-in"; client: Client };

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
        else if (client) setStage({ name: "signed-in", client });
        else {
          const again = signInAgain();
          const notice = takeNotice() ?? (again && t("Sign in again to go on. This device keeps its messages and keys."));
          setStage({ name: "signed-out", error: notice, again });
        }
      },
      (error) => current() && setStage({ name: "signed-out", error: String(error) }),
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
            <h1>smaltino</h1>
            <p>
              {t("smaltino is open in another tab or window of this browser. It works in one place at a time, because both would be writing to the same local data.")}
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
      const again = stage.again;
      // Come here to add an account, there is a way back to the one that was on screen; or
      // to sign in again as one, to another account of this browser.
      const back = again ? accounts().find((account) => account.userId !== again.userId) : adding() ? accounts()[0] : undefined;
      return (
        <Login
          error={stage.error}
          again={again}
          onSignedIn={(client) => setStage({ name: "signed-in", client })}
          back={back}
          onBack={() => {
            if (back) switchTo(back.userId);
            setAdding(false);
            location.reload();
          }}
          onForget={
            again &&
            (async () => {
              // (Where Chat keeps the room that was open: `openKey` there.)
              localStorage.removeItem(`smaltino.open-room.${again.userId}`);
              await Client.forgetSignInAgain(again);
              location.reload();
            })
          }
        />
      );
    }
    case "signed-in":
      return (
        <Chat
          client={stage.client}
          onSignOut={async () => {
            // This browser is no longer to be woken for the account.
            await stopWebPush(stage.client).catch(() => undefined);
            await stage.client.logout();
            location.reload();
          }}
          onSignedOut={async () => {
            // Ended from somewhere else: there is nothing to tell the server.
            await stage.client.forget();
            sessionStorage.setItem(NOTICE_KEY, t("This device was signed out. Sign in again to go on."));
            // The form says so, also where other accounts stay; with the way back to them.
            if (accounts().length > 0) setAdding(true);
            location.reload();
          }}
          onSignInAgain={async () => {
            // Ended but for the device: the same form, for this account, after the reload.
            await stage.client.setAside();
            location.reload();
          }}
        />
      );
  }
}
