import { createContext, useContext, useState } from "react";
import { Banner } from "./Banner";
import { Button } from "./Button";
import type { AccountState } from "./core";
import { Dialog } from "./Dialog";
import { t } from "./i18n";
import { Icon } from "./Icon";

/** Said on the window as another account is chosen, before push is let go of and the page loads anew: what is open for this one closes. */
export const LEAVING_ACCOUNT = "smaltino-leaving-account";

/*
 * An account that the server's admin locked or suspended (the core's `restricted.rs`), as
 * Android's ui/Restricted.kt and iOS's Restricted.swift show it.
 *
 * - Locked: nothing but signing out works until the lock is lifted. The app shows that in place
 *   of everything else, with the server's words where they say more, and a way to sign out.
 *   Nothing signs out by itself: the device keeps its session, and goes on where it was once
 *   the core sees the lock lifted.
 * - Suspended: reading, leaving, taking back one's own messages, verifying and signing out
 *   still work. A banner over the list says so, the composer's place says it in every
 *   conversation, and what would be refused (reacting, joining, inviting, changing the profile)
 *   is not offered, or answered with the same words.
 */

/** What the server lets the account do, from `Client.onAccountState`. */
export const AccountStateContext = createContext<AccountState>({ state: "usable" });

/** Whether the account is suspended: what others would see is not offered then. */
export function useSuspended(): boolean {
  return useContext(AccountStateContext).state === "suspended";
}

/** What is said where something is held back because the account is suspended. */
export function suspendedWords(): string {
  return t("Your account is suspended: you can read, but not send");
}

/** The banner over the room list while the account is suspended; in the composer's place with `placement="foot"`. */
export function SuspendedBanner({ placement = "top" }: { placement?: "top" | "foot" }) {
  return <Banner tone="warning" icon="lock" text={suspendedWords()} placement={placement} className="account-suspended" />;
}

/**
 * Everything the app shows while the account is locked: what happened, the server's words
 * where it gave some of its own, and the one thing that works, signing out (asked once more
 * first: what this device holds of encrypted messages goes with it).
 */
export function AccountLocked({ reason, onSignOut }: { reason: string | null; onSignOut: () => void }) {
  const [asking, setAsking] = useState(false);
  const [leaving, setLeaving] = useState(false);
  return (
    <main className="center account-locked">
      <div className="login" role="status">
        <span className="empty-state-icon" aria-hidden="true">
          <Icon name="lock" />
        </span>
        <h1>{t("Your account is locked")}</h1>
        <p>{t("The server's administrator has locked your account. This device keeps everything it holds, and goes on by itself once the account is unlocked.")}</p>
        {reason && <p className="locked-reason">{t("The server says: {reason}", { reason })}</p>}
        <Button kind="filled" onClick={() => setAsking(true)}>
          {t("Sign out")}
        </Button>
      </div>
      {asking && (
        <Dialog title={t("Sign out?")} role="alertdialog" onClose={() => setAsking(false)}>
          <div className="stack">
            <p>{t("Encrypted messages may not be readable when you sign in again, unless you have your recovery key.")}</p>
            <span className="dialog-actions">
              <Button kind="text" disabled={leaving} onClick={() => setAsking(false)}>
                {t("Cancel")}
              </Button>
              <Button
                kind="text"
                danger
                disabled={leaving}
                onClick={() => {
                  setLeaving(true);
                  onSignOut();
                }}
              >
                {leaving ? t("Signing out…") : t("Sign out")}
              </Button>
            </span>
          </div>
        </Dialog>
      )}
    </main>
  );
}
