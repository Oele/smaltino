import { useLayoutEffect, useRef, useState } from "react";
import { LEAVING_ACCOUNT } from "./account";
import type { Client } from "./core";
import { ErrorText } from "./ErrorText";
import { t } from "./i18n";
import { shareLink } from "./projectSite";
import { webAddress } from "./webAddress";

/**
 * The link to someone: their Matrix ID and nothing else, never the words, the address or the
 * room of the mention they were opened from. The ID is one part of the link, with a slash or a
 * percent sign in it escaped. None for what is no ID.
 */
function personLink(userId: string): string | undefined {
  const server = /^@[^:\s\p{Cc}\p{Cs}]+:((?:[a-z0-9.-]+|\[[a-f0-9:.]+\])(?::\d+)?)$/iu.exec(userId)?.[1];
  if (!server || !webAddress(`https://${server}`) || new TextEncoder().encode(userId).length > 255) return undefined;
  const id = encodeURIComponent(userId).replaceAll("%40", "@").replaceAll("%3A", ":")
    .replace(/[!'()*]/g, (c) => "%" + c.charCodeAt(0).toString(16).toUpperCase());
  return `https://matrix.to/#/${id}`;
}

/**
 * Sharing someone: the link to them handed to what the browser or the device offers for it, or
 * copied where it offers nothing, which its label then says. Leaving them, or the account, ends
 * it: nothing is copied after that. As on Android (`PersonLinkRow`) and iOS (`PersonSharing`).
 */
export function usePersonShare(client: Client, userId: string) {
  const url = personLink(userId);
  const [status, setStatus] = useState<"busy" | "copied" | "failed">();
  const under = useRef<AbortController>(undefined);
  useLayoutEffect(() => {
    const cancel = () => {
      under.current?.abort();
      under.current = undefined;
      setStatus(undefined);
    };
    window.addEventListener(LEAVING_ACCOUNT, cancel);
    window.addEventListener("pagehide", cancel);
    return () => {
      window.removeEventListener(LEAVING_ACCOUNT, cancel);
      window.removeEventListener("pagehide", cancel);
      cancel();
    };
  }, [client, url]);
  if (!url) return undefined;
  const native = typeof navigator.share === "function" && (!navigator.canShare || navigator.canShare({ url }));
  function share() {
    if (under.current || !url) return;
    const request = new AbortController();
    under.current = request;
    setStatus("busy");
    void shareLink(url, request.signal).then((result) => {
      if (under.current !== request) return;
      under.current = undefined;
      setStatus(result);
    });
  }
  return { share, icon: native ? "share" as const : "link" as const, label: native ? t("Share") : t("Copy link"), status };
}

/** What came of it, where the link was copied, or could not be: under the way to share. */
export function PersonShared({ status }: { status?: "busy" | "copied" | "failed" }) {
  if (status === "failed") return <ErrorText text={t("The link could not be copied.")} assertive />;
  return status === "copied" ? <span className="muted small" role="status">{t("Link copied.")}</span> : null;
}
