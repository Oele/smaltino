import { t } from "./i18n";
import { useEffect, useState } from "react";
import { Chat } from "./Chat";
import { accounts, adding, Client, setAdding } from "./core";
import { Login } from "./Login";
import { LoadingView } from "./Loading";
import { claimTab, takeOverTab } from "./tab";
import { stopWebPush } from "./webPush";

type Stage =
  | { name: "starting" }
  | { name: "elsewhere" }
  | { name: "signed-out"; error?: string }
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
        else setStage(client ? { name: "signed-in", client } : { name: "signed-out", error: takeNotice() });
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
    case "signed-out":
      return (
        <Login
          error={stage.error}
          onSignedIn={(client) => setStage({ name: "signed-in", client })}
          // Come here to add an account: there is a way back to the one that was on screen.
          back={adding() ? accounts()[0] : undefined}
          onBack={() => {
            setAdding(false);
            location.reload();
          }}
        />
      );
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
          onSignedOut={() => {
            // Ended from somewhere else: there is nothing to tell the server.
            stage.client.forget();
            sessionStorage.setItem(NOTICE_KEY, t("This device was signed out. Sign in again to go on."));
            location.reload();
          }}
        />
      );
  }
}
