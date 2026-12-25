import { useLayoutEffect, useRef, useState } from "react";
import { LEAVING_ACCOUNT } from "./account";
import { Button } from "./Button";
import type { Client } from "./core";
import { Dialog } from "./Dialog";
import { ErrorText } from "./ErrorText";
import { t } from "./i18n";
import { ListRow } from "./ListRow";
import { LoadingInline } from "./Loading";
import { versionLabel } from "./update";

/** Accept only the core's bounded status log. Never include a worker error or a browser URL. */
function reportText(log: unknown): string | null {
  if (typeof log !== "string") return null;
  const [heading, ...lines] = log.split("\n");
  if (heading !== "Sync log" || !lines[0]?.startsWith("0s ") || lines.length > 32) return null;
  let previous = 0;
  for (const line of lines) {
    const match = /^(\d+)s (idle|running|offline|stopped|error|signed-out|sign-in-again)$/.exec(line);
    const elapsed = Number(match?.[1]);
    if (!Number.isSafeInteger(elapsed) || elapsed < previous) return null;
    previous = elapsed;
  }
  return `Smaltino Web ${versionLabel}\n${log}`;
}

export function ProblemReportRow({ client }: { client: Client }) {
  const [opened, setOpened] = useState<{ client: Client; report?: string | null }>();
  useLayoutEffect(() => {
    const close = () => setOpened(undefined);
    close();
    window.addEventListener(LEAVING_ACCOUNT, close);
    window.addEventListener("pagehide", close);
    return () => {
      window.removeEventListener(LEAVING_ACCOUNT, close);
      window.removeEventListener("pagehide", close);
    };
  }, [client]);

  // Each click owns one snapshot. Closing or switching accounts invalidates its reply.
  function open() {
    const request = { client };
    setOpened(request);
    const show = (report: string | null) => setOpened((now) => now === request ? { client, report } : now);
    client.diagnosticLog().then((log) => show(reportText(log)), () => show(null));
  }
  return (
    <>
      <ListRow className="outset" leading={{ icon: "report" }} headline={t("Report a problem")} trailing="chevron" onClick={open} />
      {opened?.client === client && <ProblemReport report={opened.report} onClose={() => setOpened(undefined)} />}
    </>
  );
}

/** Read one snapshot on opening. Copy or share only what was shown, even if sync has changed since. */
function ProblemReport({ report, onClose }: { report: string | null | undefined; onClose: () => void }) {
  const [copy, setCopy] = useState<"ready" | "busy" | "copied" | "failed">("ready");
  const [unshared, setUnshared] = useState(false);
  const preview = useRef<HTMLPreElement>(null);

  async function copyLog() {
    if (!report || copy === "busy") return;
    setCopy("busy");
    try {
      await navigator.clipboard.writeText(report);
      setCopy("copied");
    } catch {
      const field = preview.current;
      if (!field?.closest("dialog")?.open) return;
      setCopy("failed");
      field.focus();
      window.getSelection()?.selectAllChildren(field);
    }
  }

  // Through what the browser or the device offers for it, where it offers something: the user picks with whom.
  function share() {
    if (!report) return;
    setUnshared(false);
    navigator.share({ title: t("Report a problem"), text: report }).catch((e: unknown) => {
      // (Put away again by the user: nothing to say. And nothing is copied that was not asked for.)
      if (!(e instanceof DOMException && e.name === "AbortError")) setUnshared(true);
    });
  }

  return (
    <Dialog title={t("Report a problem")} onClose={onClose}>
      <p>{t("Only the app version and recent sync status changes are included. Nothing is sent automatically.")}</p>
      {report === undefined && <LoadingInline />}
      {report === null && <ErrorText text={t("Something went wrong")} assertive />}
      {report && (
        <div className="source">
          <pre ref={preview} tabIndex={0}>{report}</pre>
          {copy === "failed" && <ErrorText text={t("The text could not be copied.")} assertive />}
          {unshared && <ErrorText text={t("Something went wrong")} assertive />}
          <div className="dialog-actions" aria-live="polite">
            <Button kind="text" icon="copy" disabled={copy === "busy"} onClick={copyLog}>
              {copy === "copied" ? t("Copied") : t("Copy log")}
            </Button>
            {typeof navigator.share === "function" && (
              <Button kind="text" icon="share" onClick={share}>
                {t("Share")}
              </Button>
            )}
          </div>
        </div>
      )}
    </Dialog>
  );
}
