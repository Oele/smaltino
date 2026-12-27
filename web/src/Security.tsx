import { chooseFont, chosenFont, type FontUse, TYPEFACES } from "./fonts";
import { type Appearance, chooseAppearance, chosenAppearance, darkOnly, showTheme, shownTheme, type Theme, watchLook } from "./appearance";
import { ACCENTS, type Sample, THEMES } from "./themes";
import { chooseEffects, effectsOn } from "./effects";
import { chooseDeveloperMode, useDeveloperMode } from "./developer";
import { chooseUnreadCounts, useUnreadCounts } from "./unreadCounts";
import { accounts, setAdding, switchTo } from "./core";
import { chooseLanguage, chosenLanguage, type Language, LANGUAGES, t, tx, locale } from "./i18n";
import { LEAVING_ACCOUNT, suspendedWords, useSuspended } from "./account";
import { type FormEvent, Fragment, type HTMLAttributes, type ReactNode, useContext, useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { OwnPicture } from "./OwnPicture";
import type { Client, Device, EmailAddresses, Hearing, Notifying, Person, Privacy, Security, ShowMedia, SignOutRisk, Status, Verification } from "./core";
import { PictureRulesContext } from "./pictures";
import { ShortcutsDialog } from "./Shortcuts";
import { type TextSize, chooseTextSize, chosenTextSize } from "./textSize";
import { EmojiPicker } from "./EmojiPicker";
import { statusLine, useStatus } from "./presence";
import { versionLabel } from "./update";
import { LinkDeviceDialog, QrCode } from "./QrSignIn";
import { Button } from "./Button";
import { ConfirmDialog, Dialog } from "./Dialog";
import { Icon, type IconName } from "./Icon";
import { Banner } from "./Banner";
import { dateOf, localpart } from "./format";
import { ListRow } from "./ListRow";
import { NotMe, ReplacedBanner, ReplacedNote, useAccountPage } from "./Replaced";
import { CONTACT_ADDRESS, HELP_PAGE, RULES_PAGE } from "./projectSite";
import { IgnoredPeopleRow } from "./IgnoredPeople";
import { LicencesRow, PRIVACY_PAGE } from "./Licences";
import { ProblemReportRow } from "./ProblemReport";
import { canOpenMatrixLinks, openMatrixLinksHere } from "./outsideLink";
import { SectionHeader } from "./SectionHeader";
import { chooseSendSmaller, readFile, sendSmaller } from "./media";
import { canMakeVideosSmaller } from "./video";
import { sealedPreviews, setSealedPreviews } from "./LinkCard";
import { sealedMaps, setSealedMaps } from "./map";
import {
  chooseNotificationShows,
  type NotificationShows,
  notificationShows,
  type NotifyState,
  notifyState,
  onNotifyChange,
  turnOffNotifications,
  turnOnNotifications,
} from "./notify";
import { chooseSilent, type SoundKind, useSilent } from "./notificationSounds";
import {
  browserPushes,
  checkWebPush,
  leaveWebPush,
  onPushing,
  type PushCheck,
  type PushTest,
  pushing,
  testWebPush,
  webPushBuilt,
} from "./webPush";
import { Unfold } from "./Unfold";
import { PAGE_NAMES, SettingsList } from "./SettingsList";
import { leaveSettings, type SettingsPage, type SettingsPlace } from "./settingsPlace";
import { useNarrow } from "./pickerSize";
import { ErrorText, errorWords } from "./ErrorText";
import { EmptyState } from "./EmptyState";
import { LoadingInline, LoadingRows } from "./Loading";
import { TextInput } from "./TextInput";
import { loadAnew } from "./sendOrder";
import { webAddress } from "./webAddress";
import { Chip, ChipSet, Segmented, Select } from "./Choices";

/** How many placeholder rows stand for the devices while they come. */
const DEVICES_WAITING = 3;

/**
 * What, if anything, the user should do about the safety of the account right now, with its
 * drawing. (An identity replaced on another device asks something first: Replaced.tsx.)
 */
function advice(security: Security): { text: string; action: string; icon: IconName } | undefined {
  // (Not asked for what cannot be done: the one way that is left.)
  if (security.device === "unverified" && nothingConfirms(security))
    return { text: t("This account has no recovery key, and no other device that can confirm this one."), action: t("Start over"), icon: "unverified" };
  if (security.device === "unverified" || (security.device === "verified" && security.recovery === "incomplete"))
    return { text: t("Confirm it is you to read your message history on this device."), action: t("Verify"), icon: "unverified" };
  if (security.device === "verified" && security.recovery === "disabled")
    return { text: t("If you lose this device now, your message history is lost with it."), action: t("Set up recovery"), icon: "key" };
  return undefined;
}

/**
 * A banner over the list while something about the account's safety needs doing: something to act
 * on; and over the list of the settings. `onOpen` opens the settings' page of it, or that of the
 * devices where the user says that the account's new identity is not theirs.
 */
export function SecurityBanner({ security, onOpen }: { security: Security; onOpen: (at: "security" | "devices") => void }) {
  const needed = advice(security);
  if (security.replaced) {
    return (
      <Unfold>
        <ReplacedBanner replaced={security.replaced} onYes={() => onOpen("security")} onNo={() => onOpen("devices")} />
      </Unfold>
    );
  }
  return (
    <Unfold>
      {needed && <Banner tone="warning" text={needed.text} icon={needed.icon} className="security-advice" actions={[{ label: needed.action, main: true, onClick: () => onOpen("security") }]} />}
    </Unfold>
  );
}

/** Who is signed in, as the server has them, and as they change it here. */
interface Own {
  person?: Person;
  /** Why the server did not say. */
  problem?: string;
  changed: (changes: Partial<Person>) => void;
}

function useOwn(client: Client): Own {
  const [person, setPerson] = useState<Person>();
  const [problem, setProblem] = useState<string>();
  useEffect(() => {
    let current = true;
    client.profile().then(
      (own) => current && setPerson(own),
      (e) => current && setProblem(String(e)),
    );
    return () => {
      current = false;
    };
  }, [client]);
  return { person, problem, changed: (changes) => setPerson((old) => old && { ...old, ...changes }) };
}

/** The user's own name and picture, both changeable. */
function Profile({ client, own }: { client: Client; own: Own }) {
  const { person } = own;
  // Suspended: the profile cannot be changed; said under it (account.tsx).
  const suspended = useSuspended();
  const [name, setName] = useState("");
  const [naming, setNaming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  const picker = useRef<HTMLInputElement>(null);

  async function change(action: () => Promise<Partial<Person>>) {
    setBusy(true);
    setProblem(undefined);
    try {
      own.changed(await action());
    } catch (e) {
      setProblem(errorWords(e));
    } finally {
      setBusy(false);
    }
  }

  function saveName(event: FormEvent) {
    event.preventDefault();
    const chosen = name.trim();
    if (!chosen) return;
    setNaming(false);
    void change(async () => {
      await client.setDisplayName(chosen);
      return { display_name: chosen };
    });
  }

  function savePicture(file: File | undefined) {
    if (!file) return;
    void change(async () => {
      const { mime, bytes } = await readFile(client, file);
      return { avatar_url: await client.setAvatar(mime, bytes) };
    });
  }

  const shownName = person?.display_name ?? localpart(client.userId);
  // As on Android: the picture, and beside it the name over the Matrix ID, with the two
  // ways to change them; the name in a dialog of its own.
  return (
    <>
      <div className="profile">
        <OwnPicture client={client} id={client.userId} url={person?.avatar_url} name={shownName} />
        <div className="profile-text">
          <span className="profile-name">{shownName}</span>
          <span className="muted small">{client.userId}</span>
          <span className="profile-actions">
            <button
              type="button"
              className="link"
              onClick={() => {
                setName(person?.display_name ?? "");
                setNaming(true);
              }}
              disabled={busy || !person || suspended}
            >
              {t("Change name")}
            </button>
            <button type="button" className="link" onClick={() => picker.current?.click()} disabled={busy || !person || suspended}>
              {t("Change picture")}
            </button>
          </span>
          {suspended && <ErrorText text={suspendedWords()} />}
        </div>
        <input
          ref={picker}
          type="file"
          accept="image/*"
          hidden
          onChange={(e) => {
            savePicture(e.target.files?.[0]);
            e.target.value = "";
          }}
        />
      </div>
      {naming && (
        <Dialog title={t("Your name")} onClose={() => setNaming(false)}>
          <form className="stack" onSubmit={saveName}>
            <TextInput label={t("Name")} value={name} onChange={setName} placeholder={localpart(client.userId)} autoFocus />
            <span className="dialog-actions">
              <Button kind="text" onClick={() => setNaming(false)}>
                {t("Cancel")}
              </Button>
              <Button kind="text" type="submit" disabled={!name.trim()}>
                {t("Save")}
              </Button>
            </span>
          </form>
        </Dialog>
      )}
      {(problem ?? own.problem) && <ErrorText text={problem ?? own.problem ?? ""} assertive />}
    </>
  );
}

/** Statuses offered to choose from, as Element and Slack offer some: or one's own. */
const SUGGESTED_STATUSES: [emoji: string, text: () => string][] = [
  ["📅", () => t("In a meeting")],
  ["🏠", () => t("Working from home")],
  ["🚆", () => t("Travelling")],
  ["🤒", () => t("Off sick")],
  ["🌴", () => t("On holiday")],
];

/**
 * A status of one's own (MSC4426): an emoji and a few words beside one's name, for all who
 * share a room with one. Set from suggestions or written, and taken away.
 */
function OwnStatus({ client }: { client: Client }) {
  const known = useStatus(client, client.userId);
  // What was set here, until the server says it back.
  const [mine, setMine] = useState<Status | null>();
  useEffect(() => setMine(undefined), [known]);
  const status = mine !== undefined ? mine : known;
  const [editing, setEditing] = useState(false);
  const [problem, setProblem] = useState<string>();
  // (A status is part of the profile, which a suspended account cannot change: account.tsx.)
  const suspended = useSuspended();
  const save = (now: Status | null) => {
    setProblem(undefined);
    client.setStatus(now).then(
      () => {
        setMine(now);
        setEditing(false);
      },
      (e) => setProblem(errorWords(e)),
    );
  };
  return (
    <div className="own-status">
      <span className="setting-text">
        <span className="setting-title">{t("Status")}</span>
        <span className={status ? "" : "muted"}>{statusLine(status) ?? t("No status")}</span>
      </span>
      <span className="profile-actions">
        <button type="button" className="link" onClick={() => setEditing(true)} disabled={status === undefined || suspended}>
          {status ? t("Change status") : t("Set a status")}
        </button>
        {status && (
          <button type="button" className="link" onClick={() => save(null)} disabled={suspended}>
            {t("Clear status")}
          </button>
        )}
      </span>
      {problem && !editing && <ErrorText text={problem} assertive />}
      {editing && <StatusDialog userId={client.userId} was={status ?? null} problem={problem} onSave={save} onClose={() => setEditing(false)} />}
    </div>
  );
}

function StatusDialog({
  userId,
  was,
  problem,
  onSave,
  onClose,
}: {
  /** The account whose status it is, whose emoji picked most often the picker offers. */
  userId: string;
  was: Status | null;
  problem?: string;
  onSave: (status: Status) => void;
  onClose: () => void;
}) {
  const [emoji, setEmoji] = useState(was?.emoji ?? "💬");
  const [text, setText] = useState(was?.text ?? "");
  const [picking, setPicking] = useState<DOMRect>();
  return (
    <Dialog title={t("Your status")} onClose={onClose}>
      <form
        className="stack status-form"
        onSubmit={(e) => {
          e.preventDefault();
          if (text.trim()) onSave({ emoji, text: text.trim() });
        }}
      >
        {/* Suggestion chips, as on Android. */}
        <ChipSet as="ul" className="status-suggestions" label={t("Suggestions")}>
          {SUGGESTED_STATUSES.map(([suggested, words]) => (
            <li key={suggested}>
              <Chip
                kind="suggestion"
                onClick={() => {
                  setEmoji(suggested);
                  setText(words());
                }}
              >
                {suggested} {words()}
              </Chip>
            </li>
          ))}
        </ChipSet>
        <span className="status-fields">
          <button type="button" className="status-emoji" aria-label={t("Emoji: {emoji}", { emoji })} onClick={(e) => setPicking(e.currentTarget.getBoundingClientRect())}>
            {emoji}
          </button>
          <TextInput
            label={t("Status")}
            value={text}
            onChange={setText}
            limit={80}
            autoFocus
            placeholder={t("What are you up to?")}
            supporting={t("Everyone who shares a room with you can see your status. It is not encrypted.")}
          />
        </span>
        {problem && <ErrorText text={problem} assertive />}
        <span className="dialog-actions">
          <Button kind="text" onClick={onClose}>
            {t("Cancel")}
          </Button>
          <Button kind="text" type="submit" disabled={!text.trim()}>
            {t("Save")}
          </Button>
        </span>
      </form>
      {picking && (
        <EmojiPicker
          anchor={picking}
          userId={userId}
          onPick={(chosen) => {
            setEmoji(chosen);
            setPicking(undefined);
          }}
          onClose={() => setPicking(undefined)}
        />
      )}
    </Dialog>
  );
}

/**
 * The account itself, as Element has it: its password changed and the account deleted,
 * each after the password; or, for an account that signs in at its server's own page, the
 * way to that page, where those are done.
 */
function AccountItself({ client }: { client: Client }) {
  const page = useAccountPage(client);
  const [changing, setChanging] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [said, setSaid] = useState<string>();
  if (page === undefined) return <LoadingInline />;
  // (A card of rows, or of words and a button where the server's page does it all.)
  return (
    <>
      <Part title={t("Account")} rows={!page} className="account-itself">
        {page ? (
          <>
            <p className="muted small">{t("Your account is managed at your server's own page: its password, its sessions, and deleting it.")}</p>
            <a className="button-link" href={webAddress(page)} target="_blank" rel="noreferrer noopener">
              {t("Manage account")}
            </a>
          </>
        ) : (
          <>
            <ListRow className="outset" leading={{ icon: "key" }} headline={t("Change password")} onClick={() => setChanging(true)} />
            <ListRow className="outset" leading={{ icon: "delete" }} headline={t("Delete account")} danger onClick={() => setDeleting(true)} />
          </>
        )}
        {said && (
          <p className="muted small" role="status">
            {said}
          </p>
        )}
      </Part>
      <EmailAddressList client={client} />
      {changing && (
        <ChangePassword
          client={client}
          onDone={(changed) => {
            setChanging(false);
            if (changed) setSaid(t("Password changed."));
          }}
        />
      )}
      {deleting && <DeleteAccount client={client} onCancel={() => setDeleting(false)} />}
    </>
  );
}

/**
 * The account's email addresses, as Element lists them: each with a way to take it off, and
 * a way to add one, where the server lets them be changed. Nothing is shown where there is
 * neither.
 */
function EmailAddressList({ client }: { client: Client }) {
  const [emails, setEmails] = useState<EmailAddresses>();
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<string>();
  const [said, setSaid] = useState<string>();
  const [problem, setProblem] = useState<string>();
  const load = () =>
    client.emailAddresses().then(setEmails, (e: unknown) => setProblem(errorWords(e)));
  useEffect(() => {
    void load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [client]);
  // Not had yet: a spinner after a moment; not had at all: said, with the way to ask again.
  if (!emails) {
    return problem ? (
      <ErrorText
        text={problem}
        onRetry={() => {
          setProblem(undefined);
          void load();
        }}
      />
    ) : (
      <LoadingInline />
    );
  }
  if (!emails.can_change && emails.addresses.length === 0) return problem ? <ErrorText text={problem} assertive /> : null;
  return (
    <>
      <Part title={t("Email addresses")} rows className="email-addresses">
        {emails.addresses.length > 0 ? (
          <ul className="emails outset" aria-label={t("Email addresses")}>
            {emails.addresses.map((address) => (
              <li key={address}>
                <ListRow
                  headline={address}
                  wrap
                  trailing={
                    emails.can_change
                      ? {
                          control: (
                            <button type="button" className="link danger" aria-label={t("Remove {address}", { address })} onClick={() => setRemoving(address)}>
                              {t("Remove")}
                            </button>
                          ),
                        }
                      : undefined
                  }
                />
              </li>
            ))}
          </ul>
        ) : (
          <EmptyState className="outset" text={t("No email address is on your account yet.")} />
        )}
        {emails.can_change && <ListRow className="outset" leading={{ icon: "plus" }} headline={t("Add an email address")} onClick={() => setAdding(true)} />}
        {said && (
          <p className="muted small" role="status">
            {said}
          </p>
        )}
        {problem && <ErrorText text={problem} assertive />}
      </Part>
      {adding && (
        <AddEmail
          client={client}
          onDone={(added) => {
            setAdding(false);
            if (added) {
              setSaid(t("{address} is on your account now.", { address: added }));
              void load();
            }
          }}
        />
      )}
      {removing && (
        <ConfirmDialog
          title={t("Remove this email address?")}
          text={t("{address} will no longer be on your account.", { address: removing })}
          action={t("Remove")}
          busyAction={t("Removing…")}
          onConfirm={async () => {
            await client.removeEmail(removing);
            setRemoving(undefined);
            setSaid(t("{address} was removed.", { address: removing }));
            await load();
          }}
          onCancel={() => setRemoving(undefined)}
        />
      )}
    </>
  );
}

/**
 * An email address added: the server mails a code to it, which is given here (or the link
 * in the mail is opened instead), and the password says it is the user.
 */
function AddEmail({ client, onDone }: { client: Client; onDone: (added?: string) => void }) {
  const [address, setAddress] = useState("");
  const [mailed, setMailed] = useState(false);
  const [code, setCode] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  const [again, setAgain] = useState(false);
  const attempt = (work: Promise<void>, then: () => void) => {
    setBusy(true);
    setProblem(undefined);
    work.then(
      () => {
        setBusy(false);
        then();
      },
      (e: unknown) => {
        setProblem(errorWords(e));
        setBusy(false);
      },
    );
  };
  return (
    <Dialog title={t("Add an email address")} onClose={() => onDone()}>
      {!mailed ? (
        <form
          className="stack"
          onSubmit={(e) => {
            e.preventDefault();
            attempt(client.sendEmailCode(address), () => setMailed(true));
          }}
        >
          <TextInput
            label={t("Email address")}
            type="email"
            value={address}
            onChange={setAddress}
            autoComplete="email"
            autoFocus
            supporting={t("Your server mails a code to it, to be sure it is yours.")}
          />
          {problem && <ErrorText text={problem} assertive />}
          <span className="dialog-actions">
            <button type="button" className="link" onClick={() => onDone()}>
              {t("Cancel")}
            </button>
            <button type="submit" className="link" disabled={busy || !address.includes("@")}>
              {busy ? t("Sending…") : t("Send code")}
            </button>
          </span>
        </form>
      ) : (
        <form
          className="stack"
          onSubmit={(e) => {
            e.preventDefault();
            attempt(client.addEmail(address, code.trim() || null, password), () => onDone(address.trim()));
          }}
        >
          <p>{t("A mail is on its way to {address}. Give the code from it here, or open the link in it and leave the code empty.", { address: address.trim() })}</p>
          <TextInput kind="code" label={t("Code from the mail")} value={code} onChange={setCode} autoComplete="one-time-code" autoFocus />
          <TextInput kind="password" label={t("Password")} value={password} onChange={setPassword} autoComplete="current-password" />
          {again && (
            <p className="muted small" role="status">
              {t("Another mail is on its way.")}
            </p>
          )}
          {problem && <ErrorText text={problem} assertive />}
          <span className="dialog-actions">
            <button type="button" className="link start" disabled={busy} onClick={() => attempt(client.sendEmailCode(address), () => setAgain(true))}>
              {t("Send again")}
            </button>
            <button type="button" className="link" onClick={() => onDone()}>
              {t("Cancel")}
            </button>
            <button type="submit" className="link" disabled={busy || !password}>
              {busy ? t("Adding…") : t("Add")}
            </button>
          </span>
        </form>
      )}
    </Dialog>
  );
}

/** The account's password, changed after the one it has now; the new one given twice. */
function ChangePassword({ client, onDone }: { client: Client; onDone: (changed: boolean) => void }) {
  const [old, setOld] = useState("");
  const [password, setPassword] = useState("");
  const [again, setAgain] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  const differ = again !== "" && again !== password;
  return (
    <Dialog title={t("Change password")} onClose={() => onDone(false)}>
      <form
        className="stack"
        onSubmit={(e) => {
          e.preventDefault();
          setBusy(true);
          setProblem(undefined);
          client.changePassword(old, password).then(
            () => onDone(true),
            (e) => {
              setProblem(errorWords(e));
              setBusy(false);
            },
          );
        }}
      >
        <TextInput kind="password" label={t("Current password")} value={old} onChange={setOld} autoComplete="current-password" autoFocus />
        <TextInput kind="password" label={t("New password")} value={password} onChange={setPassword} autoComplete="new-password" />
        {/* Under the field it is about, as its supporting words. */}
        <TextInput
          kind="password"
          label={t("New password again")}
          value={again}
          onChange={setAgain}
          autoComplete="new-password"
          error={differ ? t("The two new passwords are not the same.") : undefined}
        />
        {problem && <ErrorText text={problem} assertive />}
        <span className="dialog-actions">
          <button type="button" className="link" onClick={() => onDone(false)}>
            {t("Cancel")}
          </button>
          <button type="submit" className="link" disabled={busy || !old || !password || password !== again}>
            {busy ? t("Saving…") : t("Change password")}
          </button>
        </span>
      </form>
    </Dialog>
  );
}

/**
 * The account deleted for good, after its password and once more asked. Afterwards the
 * session is no more, and the page goes back to signing in by itself.
 */
function DeleteAccount({ client, onCancel }: { client: Client; onCancel: () => void }) {
  const [password, setPassword] = useState("");
  const [erase, setErase] = useState(false);
  return (
    <ConfirmDialog
      title={t("Delete your account?")}
      text={t("This cannot be undone: nobody can sign in to it again, and its name cannot be used again. What you sent stays with those who received it.")}
      action={t("Delete account")}
      busyAction={t("Deleting…")}
      onConfirm={() => client.deleteAccount(password, erase)}
      onCancel={onCancel}
    >
      <TextInput kind="password" label={t("Password")} value={password} onChange={setPassword} autoComplete="current-password" />
      {/* A box the whole row ticks, in line with the dialog's title. */}
      <ListRow
        className="outset"
        density="compact"
        wrap
        leading={{ check: { checked: erase, onChange: setErase } }}
        headline={t("Also ask the server to forget what you sent")}
      />
    </ConfirmDialog>
  );
}

/** Someone this account is verifying with: another person, as against another device of its own. */
export interface PersonParty {
  user_id: string;
  name: string;
}

/**
 * Whom a verification is with, as far as its stage says: only the first stages name the
 * other side, so whoever shows the flow remembers this until it ends.
 */
export function partyOf(verification: Verification): { person?: PersonParty } | undefined {
  if (verification.stage !== "requested" && verification.stage !== "waiting") return undefined;
  if (verification.is_self) return {};
  return { person: { user_id: verification.user_id, name: verification.user_name ?? localpart(verification.user_id) } };
}

/**
 * A line in the sidebar while someone wants to compare emoji: a new sign-in asking a
 * verified device, a verified device offering to a new one, or another person.
 */
export function VerificationBanner({
  verification,
  verified,
  onOpen,
}: {
  verification: Verification;
  /** Whether this device is verified itself. */
  verified: boolean;
  onOpen: () => void;
}) {
  const text =
    verification.stage !== "requested"
      ? undefined
      : !verification.is_self
        ? t("{name} asks to verify with you.", { name: verification.user_name ?? localpart(verification.user_id) })
        : verified
          ? t("Another device asks to be verified.")
          : t("Another device offers to verify this one.");
  return (
    <Unfold>
      {text && <Banner tone="info" text={text} icon="verified" className="verification-asked" actions={[{ label: t("Respond"), main: true, onClick: onOpen }]} />}
    </Unfold>
  );
}

/** Comparing emoji with another person, from the request to the outcome. */
export function PersonVerificationDialog({
  client,
  verification,
  person,
  onClose,
}: {
  client: Client;
  verification: Verification;
  person: PersonParty;
  onClose: () => void;
}) {
  // Closing the dialog in the middle of a verification calls it off.
  function close() {
    if (verification.stage !== "idle") void client.endVerification();
    onClose();
  }
  return (
    <Dialog title={t("Verify {name}", { name: person.name })} onClose={close}>
      <p className="muted small">{person.user_id}</p>
      <Comparison client={client} verification={verification} verified person={person} />
    </Dialog>
  );
}

/** From this width on (in rem) the settings show their list of subjects beside the page that is open. */
const LIST_BESIDE = 56;

/**
 * The settings: a list of subjects (SettingsList.tsx), each with a page of its own. Beside each other
 * on a wide window; on a narrow one the list, and over it the page, with a way back. Where one is in
 * them is the page's address (settingsPlace.ts). Verifying this device and a recovery key that was
 * just made take the place of all of it while they last.
 */
export function SettingsDialog({
  client,
  security,
  verification,
  muted,
  place,
  onGo,
  onBack,
  onClose,
  onSignOut,
}: {
  client: Client;
  security: Security;
  verification: Verification;
  /** How many rooms are muted, where the whole list of rooms is known. */
  muted?: number;
  /** Which page is open, if one is; and at which setting of it (`sought`). */
  place: SettingsPlace;
  onGo: (page: SettingsPage) => void;
  /** From a page back to the list. */
  onBack: () => void;
  onClose: () => void;
  /** Signs this account out of this browser. */
  onSignOut: () => void;
}) {
  // Once a key has been made it stays on screen until the user says it is saved, whatever
  // the state changes to in the meantime.
  const [newKey, setNewKey] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  // Signing out is always asked first, with what it would cost where messages can be lost.
  // Recovery set up from that question brings it back once the key is saved.
  const [question, setQuestion] = useState<SignOutRisk>();
  const [weighing, setWeighing] = useState(false);
  const [settingUp, setSettingUp] = useState(false);

  async function askToSignOut() {
    setWeighing(true);
    setProblem(undefined);
    try {
      setQuestion(await client.signOutRisk());
    } catch (e) {
      setProblem(errorWords(e));
    } finally {
      setWeighing(false);
    }
  }

  function savedKey() {
    if (!settingUp) return onClose();
    setNewKey(undefined);
    setSettingUp(false);
    void askToSignOut();
  }

  async function createKey() {
    setBusy(true);
    setProblem(undefined);
    try {
      setNewKey(await client.newRecoveryKey());
    } catch (e) {
      setProblem(errorWords(e));
    } finally {
      setBusy(false);
    }
  }

  const own = useOwn(client);
  const quiet = !newKey && verification.stage === "idle";
  const wide = !useNarrow(LIST_BESIDE);
  // Beside the list a page is always open. The first is what asks for attention: Security while
  // this device is not vouched for or nothing would bring the messages back, else who is signed in.
  const [first] = useState<SettingsPage>(() => (advice(security) ? "security" : "account"));
  const page = place.page ?? (wide ? first : undefined);
  // (Set up on the way to signing out only as long as one stays with it.)
  useEffect(() => {
    if (page !== "security") setSettingUp(false);
  }, [page]);
  // On the way to starting over, from what to do where somebody else replaced the account's
  // identity (Replaced.tsx): the Security page asks about it at once.
  const [startingOver, setStartingOver] = useState(false);
  let safety;
  if (newKey) {
    safety = <NewKey recoveryKey={newKey} onSaved={savedKey} />;
  } else if (verification.stage !== "idle") {
    safety = <Comparison client={client} verification={verification} verified={security.device === "verified"} />;
  } else if (security.device === "unknown" || security.recovery === "unknown") {
    safety = <LoadingInline words={t("Checking this device…")} />;
  } else if (security.device === "unverified" || security.recovery === "incomplete") {
    safety = (
      <>
        {security.replaced && <ReplacedNote replaced={security.replaced} onNotMe={() => onGo("devices")} />}
        <Recover client={client} security={security} startOver={startingOver} onAsked={() => setStartingOver(false)} />
      </>
    );
  } else if (security.recovery === "disabled") {
    safety = (
      <div className="stack">
        <p>
          {t("Your messages are end-to-end encrypted, and the keys to them are only on this device. A recovery key lets you get your message history back on a new device, and proves there that it is you.")}
        </p>
        <button className="filled" onClick={createKey} disabled={busy}>
          {busy ? t("Creating…") : t("Create recovery key")}
        </button>
      </div>
    );
  } else {
    safety = (
      <div className="stack">
        <p role="status">
          {security.backing_up ? t("This device is verified, and your message keys are backed up.") : t("This device is verified.")}
        </p>
        <p className="muted small">
          {t("Lost your recovery key? You can make a new one here. The old key stops working.")}
        </p>
        <ListRow className="outset" leading={{ icon: "key" }} headline={busy ? t("Creating…") : t("Create a new recovery key")} disabled={busy} onClick={createKey} />
      </div>
    );
  }

  const pages: Record<SettingsPage, () => ReactNode> = {
    account: () => (
      <>
        <Part>
          <Profile client={client} own={own} />
        </Part>
        <Part>
          <OwnStatus client={client} />
        </Part>
        <Accounts client={client} />
        <AccountItself client={client} />
      </>
    ),
    devices: () => (
      <>
        {/* (While the account's identity is in question this device lets no other in: its devices alone.) */}
        {!security.replaced && (
          <Part rows>
            <LinkDevice client={client} />
          </Part>
        )}
        <Part rows>
          <Devices
            client={client}
            security={security}
            onStartOver={() => {
              setStartingOver(true);
              onGo("security");
            }}
          />
        </Part>
      </>
    ),
    security: () => <Part>{safety}</Part>,
    notifications: () => (
      <>
        <Part rows>
          <NotificationSwitch />
          <NotificationSounds />
          <PushStatus client={client} />
        </Part>
        <Part rows>
          <HearingSettings client={client} />
        </Part>
      </>
    ),
    // What others, and servers, learn of the user.
    privacy: () => (
      <>
        <Part rows>
          <PrivacySwitches client={client} />
        </Part>
        <Part rows>
          <PreviewSwitch />
          <MapSwitch />
        </Part>
        <Part rows>
          <IgnoredPeopleRow client={client} />
        </Part>
      </>
    ),
    // What the user sees and sends.
    conversations: () => (
      <>
        <Part rows>
          <PictureChoices client={client} sought={place.sought === "pictures"} />
          <SmallerSwitch />
        </Part>
        <Part rows>
          <UnreadCountsSwitch />
          <EffectsSwitch />
          <AdultRoomsSwitch client={client} />
        </Part>
        {canOpenMatrixLinks() && (
          <Part rows>
            <MatrixLinksSetting />
          </Part>
        )}
      </>
    ),
    appearance: () => (
      <Part rows>
        <AppearanceChoice client={client} />
        <TextSizeChoice />
        <FontChoice use="interface" title={t("Typeface of the interface")} />
        <FontChoice use="chat" title={t("Typeface of conversations")} />
      </Part>
    ),
    language: () => (
      <Part>
        <LanguageChoice />
      </Part>
    ),
    about: () => (
      <>
        <Part rows className="about">
          <Fact label={t("Account")} value={client.userId} />
          <Fact label={t("This device")} value={client.deviceId} />
          <Fact label={t("Version")} value={versionLabel} />
          <ProblemReportRow client={client} />
          {/* Where to turn, as both app stores ask an app to say in it; the same on Android and iOS. */}
          <LinkRow icon="mail" label={t("Contact")} value={CONTACT_ADDRESS} href={`mailto:${CONTACT_ADDRESS}`} />
          <LinkRow icon="help" label={t("Help")} value={<>smaltino.org/<wbr />help</>} href={HELP_PAGE} />
          <LinkRow icon="book" label={t("Community rules")} value={<>smaltino.org/<wbr />terms</>} href={RULES_PAGE} />
          <LinkRow icon="lock" label={t("Privacy policy")} value={<>smaltino.org/<wbr />privacy</>} href={PRIVACY_PAGE} />
          <LicencesRow />
        </Part>
        <Part rows>
          <KeysButton />
        </Part>
        <Part rows>
          <DeveloperSwitch />
        </Part>
      </>
    ),
  };

  // Beside the list: another page begins at its top, and where what led to it is gone with the
  // page before (a row there), its title has the focus. (On a narrow window Dialog sees to it.)
  const heading = useRef<HTMLHeadingElement>(null);
  const shown = useRef(page);
  useLayoutEffect(() => {
    if (shown.current === page) return;
    shown.current = page;
    if (document.activeElement === document.body || document.activeElement === null) heading.current?.focus();
  }, [page]);
  const title = !quiet ? PAGE_NAMES.security : wide || page === undefined ? t("Settings") : PAGE_NAMES[page];
  // (A page anew for each subject: none begins with what was open in another.)
  const opened = page && (
    <section className="settings-page account-parts" aria-label={PAGE_NAMES[page]} data-page={page}>
      {wide && (
        <h2 ref={heading} tabIndex={-1}>
          {PAGE_NAMES[page]}
        </h2>
      )}
      {pages[page]()}
    </section>
  );
  const list = (
    <SettingsList
      client={client}
      security={security}
      person={own.person}
      muted={muted}
      here={wide ? page : undefined}
      advice={<SecurityBanner security={security} onOpen={onGo} />}
      onGo={onGo}
      onSignOut={() => void askToSignOut()}
      signingOut={weighing}
    />
  );
  return (
    <Dialog
      title={title}
      name={t("Settings")}
      className={wide && quiet ? "settings beside" : "settings"}
      page={wide ? undefined : (page ?? "list")}
      back={quiet && !wide && page ? { label: t("Back to {name}", { name: t("Settings") }), onClick: onBack } : undefined}
      onClose={onClose}
    >
      {problem && <ErrorText text={problem} assertive />}
      {/* While a new key is shown or emoji are compared, that is all there is here. */}
      {!quiet ? (
        safety
      ) : wide ? (
        <div className="settings-panes">
          {list}
          <Fragment key={page}>{opened}</Fragment>
        </div>
      ) : (
        <Fragment key={page}>{opened ?? list}</Fragment>
      )}
      {quiet && question && (
        <SignOutQuestion
          client={client}
          risk={question}
          onSignOut={onSignOut}
          onSetUpRecovery={() => {
            setQuestion(undefined);
            setSettingUp(true);
            onGo("security");
          }}
          onCancel={() => setQuestion(undefined)}
        />
      )}
    </Dialog>
  );
}

/**
 * One part of a page of the settings, as Android's: a header over a card with what belongs
 * together, in the primary colour as a group of settings has it, its words in line with the
 * card's; without a title, the card alone. A card of rows (`rows`) has them touch, 8px from its
 * top and bottom, each reaching out over the card's padding (`outset`); another spaces what is
 * in it (styles.css, "The account dialog").
 */
function Part({ title, rows, className, children, ...card }: { title?: string; rows?: boolean; children: ReactNode } & HTMLAttributes<HTMLElement>) {
  const section = (
    <section {...card} className={["group", rows && "rows", className].filter(Boolean).join(" ")}>
      {children}
    </section>
  );
  if (title === undefined) return section;
  // (The page spaces its parts: the header has no room of its own above it.)
  return (
    <div className="account-part">
      <SectionHeader title={title} tone="primary" atTop />
      {section}
    </div>
  );
}

/** What is known, as Android's settings say what a device is: a row of what it is and its value, which can be selected and copied. */
function Fact({ label, value }: { label: string; value: string }) {
  return <ListRow className="outset" headline={label} supporting={value} wrap />;
}

/**
 * A row that leads out of the app, to a page of the project's site or a mail to it: a link
 * (a mail program opens for `mailto:`, a page in a tab of its own), with what it is and where.
 * (An address of a page breaks after its "/" where it needs two lines, at 200 % text: not in
 * the middle of "help".)
 */
function LinkRow({ icon, label, value, href }: { icon: IconName; label: string; value: ReactNode; href: string }) {
  const page = !href.startsWith("mailto:");
  return (
    <a className="link-row" href={href} target={page ? "_blank" : undefined} rel={page ? "noopener noreferrer" : undefined}>
      <ListRow className="outset" leading={{ icon }} headline={label} supporting={value} trailing={{ meta: <Icon name="open" /> }} />
    </a>
  );
}

const TRUST = { verified: t("Verified"), unverified: t("Not verified"), unknown: t("No encryption") };

/**
 * The account's sign-ins, in three groups: this one, those the account vouches for, and the
 * others; verifying a new one, and signing out the ones chosen, all at once.
 */
/** Letting a new device in by a QR code shown here, which it scans. */
function LinkDevice({ client }: { client: Client }) {
  const [linking, setLinking] = useState(false);
  // In development builds and those built for the tests only, a code "scanned" from a new device
  // can be handed in, as a phone would scan it: the tests let one browser let another in that way.
  const [scanned, setScanned] = useState<Uint8Array>();
  useEffect(() => {
    if (!(import.meta.env.DEV || import.meta.env.VITE_SMALTINO_VERSION === "test-built")) return;
    const hook = window as unknown as { smaltinoScanQr?: (code: number[]) => void };
    hook.smaltinoScanQr = (code) => {
      setScanned(Uint8Array.from(code));
      setLinking(true);
    };
    return () => {
      delete hook.smaltinoScanQr;
    };
  }, []);
  return (
    <div className="link-device">
      <ListRow
        className="outset"
        wrap
        headline={t("Link a new device")}
        supporting={t("Sign in on another device by scanning a code shown here, verified at once. Your server must allow signing in with a QR code.")}
        trailing={{
          control: (
            <button className="filled" type="button" onClick={() => setLinking(true)}>
              {t("Show a code")}
            </button>
          ),
        }}
      />
      {linking && (
        <LinkDeviceDialog
          client={client}
          scanned={scanned}
          onClose={() => {
            setLinking(false);
            setScanned(undefined);
          }}
        />
      )}
    </div>
  );
}

/** `onStartOver`: to starting over with a new identity, on the Security page. */
function Devices({ client, security, onStartOver }: { client: Client; security: Security; onStartOver: () => void }) {
  const [devices, setDevices] = useState<Device[]>();
  // From what to do where somebody else replaced the account's identity (Replaced.tsx).
  const [changing, setChanging] = useState(false);
  const [said, setSaid] = useState<string>();
  // The other devices chosen to be signed out together.
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  useEffect(() => client.onDevices(setDevices), [client]);
  if (devices === undefined) return <LoadingRows className="outset" count={DEVICES_WAITING} words={t("Loading devices…")} />;
  const others = devices.filter((d) => !d.is_current);
  // The device the account's identity was probably replaced on stands first, by itself.
  const replaced = security.replaced ?? undefined;
  const suspect = others.find((d) => d.id === replaced?.device_id);
  const rest = others.filter((d) => d !== suspect);
  // (One that went meanwhile, signed out elsewhere, is no longer among the chosen.)
  const picked = others.filter((d) => chosen.has(d.id)).map((d) => d.id);
  const choose = (ids: string[], on: boolean) =>
    setChosen((was) => {
      const now = new Set(was);
      for (const id of ids) {
        if (on) now.add(id);
        else now.delete(id);
      }
      return now;
    });
  const mayVerify = security.device === "verified";
  // (Others are counted, and those not verified can all be chosen at once.)
  const group = (title: string, list: string, shown: Device[], kind?: "counted" | "all") =>
    shown.length > 0 && (
      <section className="device-group" aria-label={title}>
        <SectionHeader className="outset" title={title} count={kind ? shown.length : undefined} tone="primary" />
        {kind === "all" && (
          // All of them at once, a box as each has, over theirs: the way to be rid of every
          // sign-in nothing vouches for.
          <ListRow
            className="outset select-all"
            headline={t("Select all")}
            leading={{ check: { checked: shown.every((d) => chosen.has(d.id)), onChange: (on) => choose(shown.map((d) => d.id), on) } }}
          />
        )}
        <ul className="outset" aria-label={list}>
          {shown.map((device) => (
            <li key={device.id}>
              <DeviceRow
                client={client}
                device={device}
                mayVerify={mayVerify}
                chosen={device.is_current ? undefined : chosen.has(device.id)}
                onChoose={(on) => choose([device.id], on)}
              />
            </li>
          ))}
        </ul>
      </section>
    );
  return (
    <div className="devices">
      {replaced && <NotMe client={client} replaced={replaced} suspect={suspect} onChangePassword={() => setChanging(true)} onStartOver={onStartOver} />}
      {said && (
        <p className="muted small" role="status">
          {said}
        </p>
      )}
      {suspect && group(t("Where it was probably done"), t("Where it was probably done"), [suspect])}
      {group(t("This device"), t("This device"), devices.filter((d) => d.is_current))}
      {group(t("Verified"), t("Verified devices"), rest.filter((d) => d.trust === "verified"), "counted")}
      {group(t("Not verified"), t("Devices not verified"), rest.filter((d) => d.trust !== "verified"), "all")}
      {others.length === 0 && <EmptyState className="outset" text={t("No other devices are signed in.")} />}
      {picked.length > 0 && <SignOut client={client} ids={picked} onDone={() => setChosen(new Set())} />}
      {changing && (
        <ChangePassword
          client={client}
          onDone={(changed) => {
            setChanging(false);
            if (changed) setSaid(t("Password changed."));
          }}
        />
      )}
    </div>
  );
}

/**
 * The devices chosen to be signed out, all at once: how many, and the way to, in the error
 * colour; asked in a dialog, with the account's password, which the server wants for it (as
 * on Android: it was a filled red button under a field in the page).
 */
function SignOut({ client, ids, onDone }: { client: Client; ids: string[]; onDone: () => void }) {
  const [asking, setAsking] = useState(false);
  const [password, setPassword] = useState("");
  const one = ids.length === 1;
  const what = one ? t("Sign out 1 device") : t("Sign out {n} devices", { n: ids.length });
  return (
    <div className="signing-out" role="group" aria-label={t("Sign out")}>
      <span>{one ? t("1 device selected") : t("{n} devices selected", { n: ids.length })}</span>
      <Button
        kind="text"
        danger
        onClick={() => {
          setPassword("");
          setAsking(true);
        }}
      >
        {what}
      </Button>
      {asking && (
        <ConfirmDialog
          title={what}
          action={t("Sign out")}
          busyAction={t("Signing out…")}
          ready={password !== ""}
          onConfirm={() =>
            client.signOutDevices(ids, password).then(() => {
              setAsking(false);
              onDone();
            })
          }
          onCancel={() => setAsking(false)}
        >
          <TextInput
            kind="password"
            label={one ? t("Your password, to sign this device out") : t("Your password, to sign these devices out")}
            autoComplete="current-password"
            value={password}
            onChange={setPassword}
            autoFocus
          />
        </ConfirmDialog>
      )}
    </div>
  );
}

/**
 * One of the account's sign-ins: whether the account vouches for it (green) or not (red), and
 * verifying it. `chosen` is whether it is chosen to be signed out; none for this device.
 */
function DeviceRow({
  client,
  device,
  mayVerify,
  chosen,
  onChoose,
}: {
  client: Client;
  device: Device;
  mayVerify: boolean;
  chosen?: boolean;
  onChoose: (on: boolean) => void;
}) {
  const [problem, setProblem] = useState<string>();
  const name = device.name ?? t("Unnamed device");
  const good = device.trust === "verified";
  // A device that is itself vouched for can vouch for a new one.
  const verifiable = !device.is_current && mayVerify && device.trust === "unverified";
  // Its name, whether the account vouches for it as a mark under that, and its ID and when it
  // was last seen; its box (none for this device, which signs out on the profile), and
  // "Verify" at its end.
  return (
    <>
      <ListRow
        className="device"
        headline={name}
        mark={{ icon: good ? "verified" : "unverified", text: TRUST[device.trust], tone: good ? "good" : "error" }}
        supporting={
          <>
            {device.id}
            {device.last_seen != null && ` · ${t("last seen")} ${dateOf(device.last_seen).toLocaleString(locale)}`}
          </>
        }
        supportingLines={2}
        leading={chosen === undefined ? undefined : { check: { checked: chosen, onChange: onChoose, label: t("Select: {name}", { name }) } }}
        trailing={
          verifiable
            ? {
                // Outlined, as verifying a person is (it was a text button).
                control: (
                  <Button
                    kind="outlined"
                    aria-label={t("Verify: {name}", { name })}
                    onClick={() => {
                      setProblem(undefined);
                      client.requestVerificationOf(device.id).catch((e: unknown) => setProblem(errorWords(e)));
                    }}
                  >
                    {t("Verify")}
                  </Button>
                ),
              }
            : undefined
        }
      />
      {problem && <ErrorText text={problem} assertive className="device-problem" />}
    </>
  );
}

/**
 * What the user tells others, on every smaltino device of the account: how far they have
 * read (else only to their own devices), and whether they are online.
 */
function PrivacySwitches({ client }: { client: Client }) {
  const [privacy, setPrivacy] = useState<Privacy>();
  const [problem, setProblem] = useState<string>();
  useEffect(() => {
    let current = true;
    client.privacy().then(
      (known) => current && setPrivacy(known),
      (e) => current && setProblem(errorWords(e)),
    );
    return () => {
      current = false;
    };
  }, [client]);
  if (!privacy) return problem ? <ErrorText text={problem} /> : <LoadingInline />;
  const change = (now: Privacy) => {
    const before = privacy;
    setPrivacy(now);
    setProblem(undefined);
    client.setPrivacy(now).catch((e) => {
      setPrivacy(before);
      setProblem(errorWords(e));
    });
  };
  return (
    <div className="setting-part">
      <SettingSwitch
        className="read-receipts"
        title={t("Read receipts")}
        means={
          privacy.read_receipts
            ? t("On: others in a room see how far you have read.")
            : t("Off: others do not see how far you have read. You still see how far they have, and your other devices still know.")
        }
        on={privacy.read_receipts}
        onChange={(on) => change({ ...privacy, read_receipts: on })}
      />
      <SettingSwitch
        className="online-status"
        title={t("Online status")}
        means={
          privacy.presence
            ? t("On: people you share a room with see when you are online, and when you were last active.")
            : t("Off: you appear offline to others.")
        }
        on={privacy.presence}
        onChange={(on) => change({ ...privacy, presence: on })}
      />
      <SettingSwitch
        className="typing-notices"
        title={t("Send typing notifications")}
        means={privacy.typing_notices ? t("On: others in a room see when you are typing.") : t("Off: others do not see when you are typing. You still see when they are.")}
        on={privacy.typing_notices}
        onChange={(on) => change({ ...privacy, typing_notices: on })}
      />
      {problem && <ErrorText text={problem} assertive />}
    </div>
  );
}

/**
 * Hiding pictures from strangers, kept with the account (as Element X lets one): when
 * pictures and videos in conversations show by themselves, and whether invitations show
 * pictures.
 */
function PictureChoices({ client, sought }: { client: Client; sought: boolean }) {
  const rules = useContext(PictureRulesContext);
  const [problem, setProblem] = useState<string>();
  // Opened at it (`sought`): in sight, and its choice in focus, once. (After the dialog's own
  // effect has opened it, and given the focus to its first button: effects run inside out.)
  const part = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!sought) return;
    const frame = requestAnimationFrame(() => {
      part.current?.scrollIntoView({ block: "center" });
      part.current?.querySelector<HTMLElement>('[role="radio"][tabindex="0"]')?.focus({ preventScroll: true });
    });
    return () => cancelAnimationFrame(frame);
  }, [sought]);
  const act = (what: Promise<unknown>) => {
    setProblem(undefined);
    what.catch((e) => setProblem(errorWords(e)));
  };
  const choices: [ShowMedia, string][] = [
    ["always", t("Always")],
    ["private_rooms", t("In private rooms")],
    ["never", t("Never")],
  ];
  return (
    <>
      <div className="setting-choice pictures-choice" ref={part}>
        <SectionHeader className="outset" title={t("Show pictures and videos")} tone="primary" />
        <p className="muted small">
          {rules.media === "always"
            ? t("Others' pictures and videos show by themselves.")
            : rules.media === "private_rooms"
              ? t("Others' pictures and videos show by themselves in rooms not anyone may join; elsewhere each shows when you ask.")
              : t("Others' pictures and videos show when you ask, each by itself.")}
        </p>
        {/* (While nothing is kept, the one shown chosen is the default: chosen again, it is kept,
            and the offer of the choice goes: MediaOffer.tsx.) */}
        <Segmented
          label={t("Show pictures and videos")}
          value={rules.media}
          options={choices}
          onChange={(media) => act(client.setMediaShown(media))}
          again={!rules.media_chosen}
        />
      </div>
      <SettingSwitch
        className="invite-pictures"
        title={t("Pictures in invitations")}
        means={rules.invite_pictures ? t("On: an invitation shows the picture of the room and of who invited you.") : t("Off: an invitation shows initials, not pictures, which someone you do not know could choose.")}
        on={rules.invite_pictures}
        onChange={(on) => act(client.setInvitePictures(on))}
      />
      {problem && <ErrorText text={problem} assertive />}
    </>
  );
}

/**
 * Whether the server's room directory shows rooms marked as for adults (NSFW, 18+ and the
 * like in their name, topic or address: the core's directory.rs): off unless chosen, kept
 * with the account.
 */
function AdultRoomsSwitch({ client }: { client: Client }) {
  const [shown, setShown] = useState<boolean>();
  const [problem, setProblem] = useState<string>();
  useEffect(() => {
    let current = true;
    void client.adultRoomsShown().then((known) => current && setShown(known));
    return () => {
      current = false;
    };
  }, [client]);
  if (shown === undefined) return <LoadingInline />;
  return (
    <>
      <SettingSwitch
        className="adult-rooms"
        title={t("Show rooms marked as adult in the directory")}
        means={
          shown
            ? t("On: the server's room directory also shows rooms marked as for adults.")
            : t("Off: rooms with NSFW, 18+ or the like in their name, topic or address are left out of the server's room directory.")
        }
        on={shown}
        onChange={(on) => {
          setShown(on);
          setProblem(undefined);
          client.setAdultRoomsShown(on).catch((e) => {
            setShown(!on);
            setProblem(errorWords(e));
          });
        }}
      />
      {problem && <ErrorText text={problem} assertive />}
    </>
  );
}

/** How large the text is, everywhere: as it comes, or larger. */
function TextSizeChoice() {
  const [chosen, setChosen] = useState(chosenTextSize);
  const choices: [TextSize, string][] = [
    ["normal", t("Normal")],
    ["larger", t("Larger")],
    ["largest", t("Largest")],
  ];
  return (
    <div className="setting-choice text-size-choice">
      <SectionHeader className="outset" title={t("Text size")} tone="primary" />
      <Segmented
        label={t("Text size")}
        value={chosen}
        options={choices}
        onChange={(size) => {
          chooseTextSize(size);
          setChosen(size);
        }}
      />
    </div>
  );
}

function UnreadCountsSwitch() {
  const on = useUnreadCounts();
  return (
    <SettingSwitch
      className="unread-counts"
      title={t("Show unread counts")}
      means={t("Turn off to show dots in the conversation list.")}
      on={on}
      onChange={chooseUnreadCounts}
    />
  );
}

/** The keyboard shortcuts, listed (as Ctrl+/ lists them anywhere). */
function KeysButton() {
  const [showing, setShowing] = useState(false);
  return (
    <>
      <ListRow className="outset" leading={{ icon: "keyboard" }} headline={t("Keyboard shortcuts")} onClick={() => setShowing(true)} />
      {showing && <ShortcutsDialog onClose={() => setShowing(false)} />}
    </>
  );
}

/** Whether places sent in encrypted rooms are drawn on a map, which shows OpenStreetMap roughly where they are. */
function MapSwitch() {
  const [on, setOn] = useState(sealedMaps);
  return (
    <SettingSwitch
      className="maps"
      title={t("Maps in encrypted rooms")}
      means={
        on
          ? t("On: a place sent in an encrypted room is shown on a map. OpenStreetMap, which draws the map, then learns roughly where it is.")
          : t("Off: a place sent in an encrypted room is shown in words, with a way to open it on a map. Other rooms always show the map.")
      }
      on={on}
      onChange={(now) => {
        setSealedMaps(now);
        setOn(now);
      }}
    />
  );
}

/** Whether links from encrypted rooms get previews too, which shows those links to the homeserver. */
function PreviewSwitch() {
  const [on, setOn] = useState(sealedPreviews);
  return (
    <SettingSwitch
      className="previews"
      title={t("Link previews in encrypted rooms")}
      means={
        on
          ? t("On: your homeserver fetches the page of every link, also from encrypted rooms, and so learns those links.")
          : t("Off: your homeserver is not asked about links in encrypted rooms, and does not learn them; a preview their sender sent along still shows. Other rooms always have previews.")
      }
      on={on}
      onChange={(now) => {
        setSealedPreviews(now);
        setOn(now);
      }}
    />
  );
}

/**
 * Links to rooms, messages and people open in the app; `matrix:` links from other sites and
 * apps too, once this browser may open them here (outsideLink.ts), which this asks it for. A
 * browser does not say whether it was allowed. Where none can be asked (Safari), there is
 * nothing to set, and this is left out (`canOpenMatrixLinks`). As Android's "Matrix links", which says how matrix.to's links come there.
 */
function MatrixLinksSetting() {
  const title = useId();
  // Whether the browser was asked, and whether it refused at once.
  const [asked, setAsked] = useState<"asked" | "refused">();
  return (
    <div className="setting-part matrix-links" role="group" aria-labelledby={title}>
      <ListRow
        className="outset"
        wrap
        headline={<span id={title}>{t("Matrix links")}</span>}
        supporting={t("Links to rooms, messages and people open in Smaltino. Links from other sites and apps that begin with matrix: open here too once this browser lets Smaltino open them.")}
      />
      <ListRow
        className="outset"
        leading={{ icon: "link" }}
        headline={t("Open matrix: links in Smaltino")}
        onClick={() => setAsked(openMatrixLinksHere() ? "asked" : "refused")}
      />
      {asked === "asked" && (
        <p className="muted push-test-result" role="status">
          {t("If the browser asks whether Smaltino may open matrix: links, allow it.")}
        </p>
      )}
      {asked === "refused" && <ErrorText text={t("That did not work.")} />}
    </div>
  );
}

/** Whether pictures are made smaller before they are sent, and videos larger than 720p (where the browser can). */
function SmallerSwitch() {
  const [on, setOn] = useState(sendSmaller);
  const [videosToo, setVideosToo] = useState(false);
  useEffect(() => {
    let current = true;
    void canMakeVideosSmaller().then((can) => current && setVideosToo(can));
    return () => {
      current = false;
    };
  }, []);
  return (
    <SettingSwitch
      className="send-smaller"
      title={t("Send pictures smaller")}
      means={
        on
          ? t("Photos are sent at most 2048 pixels wide or high: sooner there, and with less data. What the camera wrote into them, such as where they were taken, is left out.") +
            (videosToo ? " " + t("Videos larger than 720p go as 720p.") : "")
          : t("Off: pictures are sent at their full size. What the camera wrote into them, such as where they were taken, is still left out.")
      }
      on={on}
      onChange={(now) => {
        chooseSendSmaller(now);
        setOn(now);
      }}
    />
  );
}

/** Whether messages may play their effects (confetti and the like) over the conversation. */
function EffectsSwitch() {
  const [on, setOn] = useState(effectsOn);
  return (
    <SettingSwitch
      className="effects"
      title={t("Effects")}
      means={t("A message with 🎉, 🎆, ❄️, 💝, 🎈 or 🫧 plays confetti, fireworks, snow, hearts, balloons or bubbles over the conversation as it arrives. Also with /confetti, /fireworks, /snow, /hearts, /balloons and /bubbles. Never where the device asks for less motion.")}
      on={on}
      onChange={(now) => {
        chooseEffects(now);
        setOn(now);
      }}
    />
  );
}

/** The page can ring for calls even if desktop notifications are unavailable. */
function NotificationSounds() {
  const title = useId();
  return (
    <div className="setting-part" role="group" aria-labelledby={title}>
      <SectionHeader id={title} className="outset" title={t("Sounds")} tone="primary" />
      {notifyState() !== "unsupported" && <SoundChoice kind="message" label={t("Message sound")} />}
      <SoundChoice kind="call" label={t("Call ringtone")} />
      <p className="muted small">{t("These choices apply to all accounts in this browser. Your browser may still play notification sounds.")}</p>
    </div>
  );
}

function SoundChoice({ kind, label }: { kind: SoundKind; label: string }) {
  const quiet = useSilent(kind);
  // Only the most recent click can finish this control's save or report its failure.
  const [save, setSave] = useState<{ requested: boolean } | "failed">();
  const pending = typeof save === "object";
  return (
    <div className="setting-choice" aria-busy={pending}>
      <SectionHeader className="outset" level={4} title={label} />
      <Segmented
        label={label}
        value={pending ? save.requested : quiet}
        options={[[false, t("Default")], [true, t("Silent")]]}
        onChange={(now) => {
          const choice = { requested: now };
          setSave(choice);
          void chooseSilent(kind, now).then(
            () => setSave((current) => current === choice ? undefined : current),
            () => setSave((current) => current === choice ? "failed" : current),
          );
        }}
      />
      {save === "failed" && <ErrorText assertive text={t("That did not work.")} />}
    </div>
  );
}

/** Whether this browser shows a desktop notification for what arrives while one is elsewhere. */
function NotificationSwitch() {
  const [state, setState] = useState<NotifyState>(notifyState);
  // Whether the homeserver wakes this browser with no tab of smaltino open (Web Push).
  const [woken, setWoken] = useState(() => !!pushing());
  useEffect(() => onPushing(() => setWoken(!!pushing())), []);
  if (state === "unsupported") return null;
  return (
    <div className="setting-part">
      <SettingSwitch
        className="notifications"
        title={t("Notifications")}
      means={
        state === "on"
          ? woken
            ? t("This browser notifies you of new messages and invitations while you are doing something else, also when Smaltino is closed.")
            : t("This browser notifies you of new messages and invitations while you are doing something else.")
          : state === "blocked"
            ? t("This browser blocks notifications from this site. You can allow them in the browser's settings for this site.")
            : t("Off: nothing is announced.")
      }
      on={state === "on"}
        disabled={state === "blocked"}
        onChange={(now) => (now ? void turnOnNotifications().then(setState) : setState(turnOffNotifications()))}
      />
      <NotificationShowsChoice />
    </div>
  );
}

/**
 * How much a notification shows in this browser, as Signal and WhatsApp let one choose: who
 * wrote, where and what; who and where only; or nothing but that something came. As on
 * Android and iOS, for their device.
 */
function NotificationShowsChoice() {
  const [shows, setShows] = useState<NotificationShows>(notificationShows);
  const choices: [NotificationShows, string][] = [
    ["all", t("Everything")],
    ["names", t("Name only")],
    ["nothing", t("Nothing")],
  ];
  return (
    <div className="setting-choice notification-shows">
      <SectionHeader className="outset" title={t("Show in notifications")} tone="primary" />
      <p className="muted small">
        {shows === "all"
          ? t("Notifications in this browser say who wrote, where, and what.")
          : shows === "names"
            ? t("Notifications in this browser say who wrote and where, but not what.")
            : t("Notifications in this browser say only “New message” or “Incoming call”.")}
      </p>
      <Segmented
        label={t("Show in notifications")}
        value={shows}
        options={choices}
        onChange={(now) => {
          setShows(now);
          void chooseNotificationShows(now);
        }}
      />
    </div>
  );
}

/**
 * Whether this browser is woken through push (Web Push), said plainly, or why not; and a
 * test that sends a notification the way the homeserver does, through the gateway and the
 * browser's push service, to see it arrive. As on Android and iOS (PushStatus there).
 */
function PushStatus({ client }: { client: Client }) {
  const [state, setState] = useState<NotifyState>(notifyState);
  useEffect(() => onNotifyChange(() => setState(notifyState())), []);
  // What the homeserver says, looked at again whenever notifications are switched.
  const [check, setCheck] = useState<PushCheck>();
  const asking = state === "on" && webPushBuilt() && browserPushes();
  const [looked, setLooked] = useState(0);
  const [test, setTest] = useState<PushTest>();
  useEffect(() => {
    // (What came of a test before notifications were switched off says nothing after.)
    if (!asking) return setTest(undefined);
    let current = true;
    setCheck(undefined);
    void checkWebPush(client).then((found) => current && setCheck(found));
    return () => {
      current = false;
    };
  }, [client, asking, looked]);
  const [testing, setTesting] = useState(false);
  const title = useId();
  if (state === "unsupported") return null;
  // There is a subscription to send a test to.
  const testable = asking && (check?.found === "works" || check?.found === "not-known" || check?.found === "unknown");
  const send = () => {
    setTesting(true);
    setTest(undefined);
    void testWebPush(client).then((result) => {
      setTest(result);
      setTesting(false);
      // A subscription made anew: what the homeserver says of it.
      if (result.came === "refused") setLooked((n) => n + 1);
    });
  };
  return (
    <div className="setting-part push-status" role="group" aria-labelledby={title}>
      {/* What it is and what was found, as what is known is shown; then the test, a row that does something. */}
      <ListRow className="outset" wrap headline={<span id={title}>{t("Push")}</span>} supporting={<span aria-live="polite">{pushFound(state, check)}</span>} />
      {testable && (
        <ListRow
          className="outset"
          leading={{ icon: "send" }}
          headline={testing ? t("Sending a test notification…") : t("Send a test notification")}
          disabled={testing}
          onClick={send}
        />
      )}
      {asking && test && (
        <p className="muted push-test-result" role="status">
          {came(test)}
        </p>
      )}
    </div>
  );
}

/** Whether push works here, or why not, said in the settings. */
function pushFound(state: NotifyState, check: PushCheck | undefined): string {
  if (!webPushBuilt()) return t("This version of Smaltino has no push: notifications come only while a tab of Smaltino is open.");
  if (!browserPushes()) return t("This browser has no push: notifications come only while a tab of Smaltino is open.");
  if (state === "blocked") return t("No push while this browser blocks notifications from this site.");
  if (state !== "on") return t("Notifications are off, so the homeserver does not wake this browser.");
  switch (check?.found) {
    case undefined:
      return t("Looking whether push works…");
    case "works":
      return t("Push works: the homeserver wakes this browser through its push service when something arrives, also while Smaltino is closed.");
    case "not-known":
      return t("The homeserver does not know this browser, so it cannot wake it. Smaltino tells it again at its next start.");
    case "unknown":
      return t("The homeserver could not be asked whether it knows this browser.");
    case "no-gateway":
      return t("The push gateway could not be reached: {why}", { why: check.why });
    case "no-subscription":
      return t("No push in this browser: its push service gave Smaltino no subscription ({why}). Notifications come only while a tab of Smaltino is open.", {
        why: check.why,
      });
  }
}

/** What came of a test notification, said in the settings. */
function came(test: PushTest): string {
  switch (test.came) {
    case "arrived":
      return t("It arrived after {seconds} s: push works in this browser.", { seconds: (test.ms / 1000).toFixed(1) });
    case "refused":
      return t("The push gateway refused this browser's subscription: its push service no longer knows it. Smaltino has made a new one; try again in a moment.");
    case "unreachable":
      return t("The push gateway could not be reached: {why}", { why: test.why });
    case "never":
      return t("The push gateway took it, and nothing arrived within half a minute: this browser's push service did not deliver it.");
    case "no-subscription":
      return t("There is no subscription to send it to.");
  }
}

/**
 * What the user hears of across the account, kept on the server so that it holds on every
 * device (as Element has it): every message or only mentions and keywords, apart for
 * conversations of two and for groups; messages to everyone in a room; invitations; and
 * keywords of their own. A room's own choice, behind the dots on its row, goes before it.
 */
function HearingSettings({ client }: { client: Client }) {
  const [hearing, setHearing] = useState<Hearing>();
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  const [word, setWord] = useState("");
  const say = (e: unknown) => setProblem(errorWords(e));
  // As it changes too: from another device, and when this one's first sync brings what the
  // account holds (opened before that, it showed what a device comes with).
  useEffect(() => client.onHearing(setHearing), [client]);
  const change = (doing: Promise<Hearing>) => {
    setBusy(true);
    setProblem(undefined);
    return doing
      .then(setHearing, say)
      .finally(() => setBusy(false));
  };
  if (!hearing) return problem ? <ErrorText text={problem} className="setting-part" /> : <LoadingInline className="setting-part" />;
  const choice = (oneToOne: boolean, title: string) => {
    const now = oneToOne ? hearing.one_to_one : hearing.groups;
    return (
      <div className="setting-part setting-choice hearing-default">
        <SectionHeader className="outset" title={title} tone="primary" />
        {/* Choice chips, as on Android: the words are long for a device's width. */}
        <ChipSet label={title} radio>
          {(
            [
              ["all", t("All messages")],
              ["mentions", t("Mentions and keywords")],
            ] as [Notifying, string][]
          ).map(([how, name]) => (
            <Chip key={how} kind="choice" radio chosen={now === how} disabled={busy} onClick={() => now !== how && void change(client.setDefaultHearing(oneToOne, how))}>
              {name}
            </Chip>
          ))}
        </ChipSet>
      </div>
    );
  };
  return (
    <>
      {choice(true, t("Conversations of two"))}
      {choice(false, t("Groups"))}
      <div className="setting-part">
        <SettingSwitch
          className="room-mentions"
        title={t("Messages to everyone (@room)")}
        means={hearing.room_mentions ? t("A message to everyone in a room is heard of, as a mention is.") : t("Off: a message to everyone in a room is heard of as any other.")}
        on={hearing.room_mentions}
        disabled={busy}
          onChange={(on) => void change(client.setRoomMentionsHeard(on))}
        />
      </div>
      <div className="setting-part">
        <SettingSwitch
          className="invitations"
        title={t("Invitations")}
        means={hearing.invitations ? t("An invitation to a room is heard of.") : t("Off: invitations come without a notification.")}
        on={hearing.invitations}
        disabled={busy}
          onChange={(on) => void change(client.setInvitationsHeard(on))}
        />
      </div>
      <div className="setting-part setting-choice keywords">
        <SectionHeader className="outset" title={t("Keywords")} tone="primary" />
        <p className="muted small">{t("Words that are heard of wherever they are said, as a mention is.")}</p>
        {hearing.keywords.length > 0 && (
          // Input chips, each with the × that takes it out.
          <ChipSet as="ul" label={t("Keywords")}>
            {hearing.keywords.map((keyword) => (
              <li key={keyword}>
                <Chip kind="input" removeLabel={t("Remove {name}", { name: keyword })} disabled={busy} onRemove={() => void change(client.removeKeyword(keyword))}>
                  {keyword}
                </Chip>
              </li>
            ))}
          </ChipSet>
        )}
        <form
          className="row"
          onSubmit={(e) => {
            e.preventDefault();
            void change(client.addKeyword(word)).then(() => setWord(""));
          }}
        >
          <TextInput value={word} onChange={setWord} placeholder={t("A word of your own")} aria-label={t("New keyword")} />
          <button className="filled" type="submit" disabled={busy || !word.trim()}>
            {t("Add")}
          </button>
        </form>
        {problem && <ErrorText text={problem} assertive />}
      </div>
    </>
  );
}

/** Developer mode: "View source" on messages and "Developer tools" in a room's info, read-only (Sources.tsx). Off unless switched on. */
function DeveloperSwitch() {
  const on = useDeveloperMode();
  return (
    <SettingSwitch
      className="developer-mode"
      title={t("Developer mode")}
      means={t("Adds View source to what can be done with a message, and Developer tools to a room's info: the events as the server sent them, to read and to copy. Nothing is changed there.")}
      on={on}
      onChange={chooseDeveloperMode}
    />
  );
}

/**
 * A setting that is on or off, as on Android: a row of its name over what it means as it
 * stands, all of it, with Material's switch at its end, which a click anywhere on the row turns
 * (ListRow). The row is the switch, named by the setting alone and described by what it means.
 */
function SettingSwitch({
  className,
  title,
  means,
  on,
  disabled,
  onChange,
}: {
  className: string;
  title: string;
  means: string;
  on: boolean;
  disabled?: boolean;
  onChange: (on: boolean) => void;
}) {
  return <ListRow className={`outset ${className}`} headline={title} supporting={means} wrap disabled={disabled} trailing={{ switch: { on, onChange } }} />;
}

/** Whether nothing can confirm this device: no recovery key, and no other device that could. */
export function nothingConfirms(security: Security): boolean {
  return security.recovery === "disabled" && security.other_device === false;
}

/**
 * The ways to verify this device: the account's recovery key, or another device of it. With
 * `onTry`, as the step after signing in has it (ConfirmDevice.tsx), told when the key is tried;
 * starting over with a new identity is left to the settings there. `startOver`: asks
 * about that at once, for who comes from an identity that is not theirs (Replaced.tsx), and
 * tells `onAsked` when that is over. An account without a recovery key is not asked for one,
 * and one without another device that could confirm this one is not sent to it.
 */
export function Recover({
  client,
  security,
  onTry,
  startOver = false,
  onAsked,
}: {
  client: Client;
  security: Security;
  onTry?: () => void;
  startOver?: boolean;
  onAsked?: () => void;
}) {
  const signingIn = onTry !== undefined;
  const noKey = security.recovery === "disabled";
  const nothing = nothingConfirms(security);
  const [key, setKey] = useState("");
  const [resetting, setResetting] = useState(startOver);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();

  async function submit(event: FormEvent) {
    event.preventDefault();
    onTry?.();
    setBusy(true);
    setProblem(undefined);
    try {
      // On success the security state changes and the dialog shows the verified view.
      await client.recover(key);
    } catch (e) {
      setProblem(errorWords(e));
    } finally {
      setBusy(false);
    }
  }

  // (The dialog for starting over stands beside the form, not in it: a form in a form would
  // send both.)
  return (
    <>
    <form className="stack" onSubmit={submit}>
      <p>
        {signingIn
          ? t("Confirm it is you to read your message history on this device.")
          : t("This device is not verified yet. Until it is, it cannot read your earlier messages, and other people see a warning next to what you send from it.")}
      </p>
      {/* Hidden as a password is, until its eye shows it, over three lines as it was written down. */}
      {!noKey && (
        <TextInput
          kind="password"
          shownLines={3}
          reveal={{ show: t("Show recovery key"), hide: t("Hide recovery key") }}
          monospace
          label={t("Recovery key")}
          value={key}
          onChange={setKey}
          placeholder="EsTc 5oNy …"
          autoCapitalize="none"
          autoCorrect="off"
          autoComplete="off"
          spellCheck={false}
          autoFocus
          supporting={t("You got it when you set up recovery, here or in another Matrix app such as Element. It may be called a security key there.")}
        />
      )}
      {problem && <ErrorText text={problem} assertive />}
      {!noKey && (
        <button className="filled" type="submit" disabled={busy || key.trim() === ""}>
          {busy ? t("Checking…") : t("Verify this device")}
        </button>
      )}
      {/* The other ways, each a row that does something, as on Android. */}
      <p className={noKey ? undefined : "muted small"}>
        {nothing
          ? t("This account has no recovery key, and no other device that can confirm this one.")
          : noKey
            ? t("This account has no recovery key. Confirm this device with another one you are signed in on.")
            : t("No recovery key at hand, but signed in somewhere else?")}
      </p>
      {!nothing && (
        <ListRow
          className="outset"
          leading={{ icon: "device" }}
          headline={t("Verify with another device")}
          onClick={() => client.requestVerification().catch((e) => setProblem(errorWords(e)))}
        />
      )}
      {!signingIn && (
        <>
          {!nothing && <p className="muted small">{noKey ? t("No other device left?") : t("Neither of those?")}</p>}
          <ListRow className="outset" leading={{ icon: "again" }} headline={t("Start over with a new identity")} danger onClick={() => setResetting(true)} />
        </>
      )}
    </form>
    {resetting && (
      <ResetIdentity
        client={client}
        notTheirs={startOver}
        onDone={() => {
          setResetting(false);
          onAsked?.();
        }}
      />
    )}
    </>
  );
}

/**
 * Starting over with a new identity, for when no recovery key and no other device is left:
 * what it means, asked once more, and then what the server wants to allow it (the password,
 * or an approval at its own page). Once done, this device is verified, and the account has
 * no recovery key until a new one is made. Or, `notTheirs`, for when somebody else replaced the
 * account's identity: what it means is then something else.
 */
function ResetIdentity({ client, notTheirs, onDone }: { client: Client; notTheirs: boolean; onDone: () => void }) {
  const [step, setStep] = useState<"asking" | "password" | { approve: string }>("asking");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  const say = (e: unknown) => setProblem(errorWords(e));
  // Given up, at any step: what waits is let go of, and sync goes on.
  const cancel = () => {
    if (step !== "asking") void client.cancelIdentityReset();
    onDone();
  };
  const run = (doing: () => Promise<void>) => {
    setBusy(true);
    setProblem(undefined);
    doing()
      .catch(say)
      .finally(() => setBusy(false));
  };

  if (step === "asking") {
    return (
      <ConfirmDialog
        title={t("Start over with a new identity?")}
        text={
          notTheirs
            ? t("Do this once nobody else is signed in to your account. Your other devices then have to be verified again, and people who verified you are told that your identity changed and asked to verify you again.")
            : t("Only when your recovery key is lost and no other device of yours is signed in. Encrypted messages from before stay unreadable here, and people who verified you are told that your identity changed and asked to verify you again.")
        }
        action={t("Start over")}
        onConfirm={async () => {
          const asked = await client.resetIdentity();
          if (asked.type === "done") onDone();
          else setStep(asked.type === "password" ? "password" : { approve: asked.url });
        }}
        onCancel={cancel}
      />
    );
  }
  return (
    <Dialog title={t("Start over with a new identity")} onClose={cancel}>
      <form
        className="stack"
        onSubmit={(e) => {
          e.preventDefault();
          run(async () => {
            await client.confirmIdentityReset(step === "password" ? password : undefined);
            onDone();
          });
        }}
      >
        {step === "password" ? (
          <>
            <p>{t("Your server asks for your password to allow this.")}</p>
            <TextInput kind="password" label={t("Password")} value={password} onChange={setPassword} autoComplete="current-password" autoFocus />
          </>
        ) : (
          <>
            <p>{t("Your server asks you to allow this on its own page. Open it, allow the reset there, and come back.")}</p>
            <button type="button" className="outlined" disabled={!webAddress(step.approve)} onClick={() => void window.open(webAddress(step.approve), "_blank", "noopener,noreferrer")}>
              {t("Open the server's page")}
            </button>
          </>
        )}
        {problem && <ErrorText text={problem} assertive />}
        <span className="dialog-actions">
          <button type="button" className="link" onClick={cancel}>
            {t("Cancel")}
          </button>
          <button type="submit" className="link" disabled={busy || (step === "password" && !password)}>
            {busy ? (step === "password" ? t("Checking…") : t("Waiting for your approval…")) : step === "password" ? t("Continue") : t("I have allowed it")}
          </button>
        </span>
      </form>
    </Dialog>
  );
}

/**
 * In development builds and those built for the tests only: a verification code "scanned" by
 * this browser can be handed in, as a camera would read it, while there is one to scan. As
 * `LinkDevice` does.
 */
function useScanned(client: Client, wanted: boolean) {
  useEffect(() => {
    if (!(import.meta.env.DEV || import.meta.env.VITE_SMALTINO_VERSION === "test-built") || !wanted) return;
    const hook = window as unknown as { smaltinoScanQr?: (code: number[]) => void };
    const before = hook.smaltinoScanQr;
    hook.smaltinoScanQr = (code) => void client.scanVerificationCode(Uint8Array.from(code));
    return () => {
      hook.smaltinoScanQr = before;
    };
  }, [client, wanted]);
}

/** What to do with the code on screen, and with the other side's where there is one to scan. */
function codeWords(shows: boolean, scans: boolean, person?: PersonParty): string {
  if (person) {
    const who = { name: person.name };
    if (shows && scans) return t("Have {name} scan this code, or scan the one on their device.", who);
    return shows ? t("Have {name} scan this code with their device.", who) : t("Scan the code on {name}'s device.", who);
  }
  if (shows && scans) return t("Scan this code with your other device, or scan the one it shows.");
  return shows ? t("Scan this code with your other device.") : t("Scan the code your other device shows.");
}

/**
 * The steps of verifying another device of the same account, or `person`: by a code that one
 * shows and the other scans, or by comparing emoji.
 */
export function Comparison({
  client,
  verification,
  verified,
  person,
}: {
  client: Client;
  verification: Verification;
  /** Whether this device is verified itself: then it is the one vouching for the other. */
  verified: boolean;
  person?: PersonParty;
}) {
  const [problem, setProblem] = useState<string>();
  const run = (action: () => Promise<void>) => () => {
    setProblem(undefined);
    action().catch((e) => setProblem(errorWords(e)));
  };
  const cancel = (
    <button className="link start" onClick={run(() => client.endVerification())}>
      {t("Cancel")}
    </button>
  );

  useScanned(client, verification.stage === "choosing" && verification.can_scan);

  let body;
  switch (verification.stage) {
    case "choosing":
      body = (
        <>
          <p role="status">{codeWords(verification.code !== null, verification.can_scan, person)}</p>
          {verification.code && (
            <div className="qr-step">
              <QrCode code={verification.code} label={t("QR code to verify with")} />
            </div>
          )}
          {person && <p className="muted small">{t("Not in the same place? Compare emoji over a call.")}</p>}
          <span className="dialog-actions">
            <Button kind="text" onClick={run(() => client.endVerification())}>
              {t("Cancel")}
            </Button>
            <Button kind="outlined" onClick={run(() => client.compareEmojiInstead())}>
              {t("Compare emoji instead")}
            </Button>
          </span>
        </>
      );
      break;
    case "we_scanned":
      body = (
        <>
          <p role="status">
            <strong>{t("It worked.")}</strong>{" "}
            {person ? t("{name} can now confirm that on their device.", { name: person.name }) : t("Now confirm that on your other device.")}
          </p>
          {cancel}
        </>
      );
      break;
    case "they_scanned":
      body = (
        <>
          <p role="status">
            {person
              ? t("The code was scanned. Does {name}'s device say that it worked?", { name: person.name })
              : t("The code was scanned. Does your other device say that it worked?")}
          </p>
          <span className="dialog-actions">
            <Button kind="text" onClick={run(() => client.denyCodeScanned())}>
              {t("No")}
            </Button>
            <Button kind="filled" onClick={run(() => client.confirmCodeScanned())}>
              {t("Yes")}
            </Button>
          </span>
        </>
      );
      break;
    case "finishing":
      body = (
        <>
          <LoadingInline words={person ? t("Waiting for {name}'s device…", { name: person.name }) : t("Waiting for your other device…")} />
          {cancel}
        </>
      );
      break;
    case "requested":
      body = (
        <>
          {person ? (
            <p>
              {tx("{name} asks to verify with you, from their device {device}. Accept if you expect this from them.", {
                name: <strong>{person.name}</strong>,
                device: <strong>{verification.device_name ?? verification.device_id}</strong>,
              })}
            </p>
          ) : verified ? (
            <p>
              {tx("A device signed in to your account asks to be verified: {device} ({id}). Accept only if that is you, signing in somewhere just now.", {
                device: <strong>{verification.device_name ?? t("unnamed")}</strong>,
                id: verification.device_id,
              })}
            </p>
          ) : (
            <p>
              {tx("A verified device of your account offers to verify this one: {device} ({id}). Accept if you asked for that there just now.", {
                device: <strong>{verification.device_name ?? t("unnamed")}</strong>,
                id: verification.device_id,
              })}
            </p>
          )}
          {/* The way out first, the main answer last at the line's end, as in a dialog. */}
          <span className="dialog-actions">
            <Button kind="text" onClick={run(() => client.endVerification())}>
              {person ? t("Not now") : t("That is not me")}
            </Button>
            <Button kind="filled" onClick={run(() => client.acceptVerification())}>
              {t("Accept")}
            </Button>
          </span>
        </>
      );
      break;
    case "waiting":
      // (Waiting for the other side: words beside a spinner, as for anything on its way.)
      body = person ? (
        <>
          <LoadingInline words={t("Waiting for {name} to accept. The request shows in their Matrix app, in the conversation with you.", { name: person.name })} />
          {cancel}
        </>
      ) : verified ? (
        <>
          <LoadingInline words={t("Accept the request on the device you are verifying. It shows there within moments.")} />
          {cancel}
        </>
      ) : (
        <>
          <LoadingInline
            words={t("Open Smaltino, Element or another Matrix app on a device where you are signed in and verified, and accept the request that appears there.")}
          />
          <p className="muted small">
            {t("Nothing appearing there?")}{" "}
            <button className="link" onClick={run(() => client.requestVerification())}>
              {t("Ask again")}
            </button>
          </p>
          {cancel}
        </>
      );
      break;
    case "starting":
      body = (
        <>
          {/* (The other side may have to begin: Element X asks for that once more after accepting.) */}
          <LoadingInline
            words={
              person
                ? t("Waiting for {name}. Their app may ask them to start comparing first.", { name: person.name })
                : t("Waiting for your other device. It may ask you to start comparing first.")
            }
          />
          {cancel}
        </>
      );
      break;
    case "comparing":
      body = (
        <>
          <p>
            {person
              ? t("Do you and {name} see these, in the same order? Compare over a call, or in person.", { name: person.name })
              : t("Do both devices show these, in the same order?")}
          </p>
          {verification.emoji.length > 0 ? (
            <ol className="emoji" aria-label={t("Emoji to compare")}>
              {verification.emoji.map((e, i) => (
                <li key={i}>
                  <span className="symbol" aria-hidden="true">
                    {e.symbol}
                  </span>
                  {e.description}
                </li>
              ))}
            </ol>
          ) : (
            <output className="secret" aria-label={t("Numbers to compare")}>
              {verification.numbers.join(" · ")}
            </output>
          )}
          <span className="dialog-actions">
            <Button kind="text" onClick={run(() => client.rejectVerification())}>
              {t("They do not match")}
            </Button>
            <Button kind="filled" onClick={run(() => client.confirmVerification())}>
              {t("They match")}
            </Button>
          </span>
        </>
      );
      break;
    case "confirmed":
      body = (
        <>
          <LoadingInline words={person ? t("Waiting for {name} to confirm on their side…", { name: person.name }) : t("Waiting for you to confirm on the other device…")} />
          {cancel}
        </>
      );
      break;
    case "done":
      body = (
        <>
          <p role="status">
            {person ? t("Done: you and {name} have verified each other.", { name: person.name }) : t("Done: the two devices have verified each other.")}
          </p>
          <button className="filled" onClick={run(() => client.endVerification())}>{t("Continue")}</button>
        </>
      );
      break;
    case "cancelled":
      body = (
        <>
          <p role="status">
            {verification.by_us
              ? t("The verification was called off here.")
              : person
                ? t("The verification was called off by {name}.", { name: person.name })
                : t("The verification was called off on the other device.")}
            {verification.reason && ` ${verification.reason}.`}
          </p>
          <button className="filled" onClick={run(() => client.endVerification())}>{t("Close")}</button>
        </>
      );
      break;
    default:
      body = null;
  }
  return (
    <div className="stack">
      {body}
      {problem && <ErrorText text={problem} assertive />}
    </div>
  );
}

function NewKey({ recoveryKey, onSaved }: { recoveryKey: string; onSaved: () => void }) {
  const [copied, setCopied] = useState(false);
  return (
    <div className="stack">
      <p>
        {t("This is your recovery key. Keep it somewhere safe, such as a password manager: it is shown only this once, and anyone who has it can read your messages.")}
      </p>
      <output className="secret" aria-label={t("Recovery key")}>
        {recoveryKey}
      </output>
      <span className="actions">
        <button
          className="link"
          onClick={() =>
            navigator.clipboard.writeText(recoveryKey).then(
              () => setCopied(true),
              () => setCopied(false),
            )
          }
        >
          {copied ? t("Copied") : t("Copy")}
        </button>
      </span>
      <button className="filled" onClick={onSaved}>{t("I have saved it")}</button>
    </div>
  );
}

/**
 * Asked before signing out, always (chosen on 26 December 2026; the same on Android and iOS), and
 * once. Where nothing can be lost, only whether to, with the account's name; where messages can
 * be, what it would cost, as Element and Element X ask: on the account's only device without
 * recovery, that the encrypted messages are lost for good; with another device left, that they
 * stay readable there only; with recovery, whether the user has the key, which can be checked
 * here without leaving.
 */
export function SignOutQuestion({
  client,
  risk,
  onSignOut,
  onSetUpRecovery,
  onCancel,
}: {
  client: Client;
  risk: SignOutRisk;
  onSignOut: () => void;
  /** Sets up recovery first; left out where that cannot be done (the step after signing in). */
  onSetUpRecovery?: () => void;
  onCancel: () => void;
}) {
  const [leaving, setLeaving] = useState(false);
  // The key: being typed in once asked for, and what the last check of it said.
  const [checking, setChecking] = useState(false);
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [right, setRight] = useState<boolean>();
  const [problem, setProblem] = useState<string>();

  async function check(event: FormEvent) {
    event.preventDefault();
    if (!checking || busy || right === true || key.trim() === "") return;
    setBusy(true);
    setProblem(undefined);
    setRight(undefined);
    try {
      setRight(await client.checkRecoveryKey(key));
    } catch (e) {
      setProblem(errorWords(e));
    } finally {
      setBusy(false);
    }
  }

  function leave() {
    setLeaving(true);
    onSignOut();
  }

  const [title, text] = {
    last_device: [
      t("Sign out without recovery?"),
      t("This is your account's only device, and there is no recovery key. If you sign out, your encrypted messages are lost for good: no device can read them again."),
    ],
    other_devices: [
      t("Sign out?"),
      t("There is no recovery key, so your encrypted messages stay readable on your other devices only."),
    ],
    key_needed: [t("Do you have your recovery key?"), t("You need it to read your encrypted messages when you sign in again.")],
    nothing_encrypted: [t("Sign out?"), t("You are signing out of {account} on this device.", { account: client.userId })],
  }[risk] as [string, string];
  const signOut = (
    <button type="button" className={risk === "last_device" ? "link danger" : "link"} disabled={leaving} onClick={leave}>
      {leaving ? t("Signing out…") : risk === "last_device" ? t("Sign out anyway") : t("Sign out")}
    </button>
  );
  return (
    <Dialog title={title} onClose={onCancel} role="alertdialog">
      <form className="stack" onSubmit={check}>
        <p>{text}</p>
        {checking && (
          <TextInput
            // A new field masks the key again when it is checked. Keep Enter for checking even when shown.
            key={busy ? "checking" : "key"}
            kind="password"
            reveal={{ show: t("Show recovery key"), hide: t("Hide recovery key") }}
            monospace
            label={t("Recovery key")}
            value={key}
            onChange={(value) => {
              setKey(value);
              setRight(undefined);
            }}
            placeholder="EsTc 5oNy …"
            autoCapitalize="none"
            autoCorrect="off"
            autoComplete="off"
            spellCheck={false}
            autoFocus
            disabled={busy}
            readOnly={right === true}
          />
        )}
        {right === true && <p role="status">{t("That is your recovery key.")}</p>}
        {right === false && (
          <p className="error" role="alert">
            {t("That is not your recovery key.")}
          </p>
        )}
        {problem && (
          <p className="error" role="alert">
            {problem}
          </p>
        )}
        <span className="dialog-actions">
          {risk === "last_device" && onSetUpRecovery ? (
            <button type="button" className="link" onClick={onSetUpRecovery}>
              {t("Set up recovery")}
            </button>
          ) : (
            <button type="button" className="link" onClick={onCancel}>
              {t("Cancel")}
            </button>
          )}
          {/* Asks for the key first, then checks what was typed (Enter does that too). */}
          {risk === "key_needed" && right !== true && (
            <button
              type={checking ? "submit" : "button"}
              className="link"
              disabled={busy || (checking && key.trim() === "")}
              onClick={checking ? undefined : () => setChecking(true)}
            >
              {busy ? t("Checking…") : t("Check my key")}
            </button>
          )}
          {signOut}
        </span>
      </form>
    </Dialog>
  );
}

/**
 * The language the app speaks: the browser's, or one chosen here. A choice loads the page
 * again, since every text on it was written in the language it was loaded in.
 */
function LanguageChoice() {
  const chosen = chosenLanguage();
  const choices: [Language | undefined, string][] = [[undefined, t("As the browser has it")], ...LANGUAGES];
  // As choice chips, one of them chosen, as on Android.
  return (
    <ChipSet label={t("Language")} radio>
      {choices.map(([code, name]) => (
        <Chip key={code ?? ""} kind="choice" radio chosen={chosen === code} onClick={() => chosen !== code && chooseLanguage(code)}>
          {name}
        </Chip>
      ))}
    </ChipSet>
  );
}

/** Whether the page would be dark in `theme`, as light or dark is chosen here now. */
function wouldBeDark(theme: string, appearance: Appearance): boolean {
  if (darkOnly(theme) || appearance === "dark" || appearance === "black") return true;
  return appearance === "system" && window.matchMedia("(prefers-color-scheme: dark)").matches;
}

/** A theme's ground with its accent on it, small, as the settings show each theme and accent. */
function Swatch({ sample, round }: { sample: Sample; round?: boolean }) {
  return (
    <span className={["swatch", round && "round"].filter(Boolean).join(" ")} style={{ background: sample.ground }} aria-hidden="true">
      <span className="swatch-accent" style={{ background: sample.accent }} />
    </span>
  );
}

/** smaltino's accents by their names in the user's language (themes.ts has them by id). */
const ACCENT_NAMES: Record<string, string> = {
  gold: t("Gold"),
  orange: t("Orange"),
  rose: t("Rose"),
  purple: t("Purple"),
  blue: t("Blue"),
  teal: t("Teal"),
  green: t("Green"),
};

/**
 * How the app looks: the theme (smaltino's own, or one of the known colour schemes), kept with
 * the account; smaltino's accent, with it; and light or dark, or as the browser has it, kept in
 * this browser (one of four as Material's segmented buttons; black is smaltino's only). A
 * scheme that comes in dark only offers no light or dark, rather than a choice that would
 * change nothing: its row says so, and so does the place of the choice. The same as on
 * Android and iOS.
 */
function AppearanceChoice({ client }: { client: Client }) {
  const [chosen, setChosen] = useState(chosenAppearance);
  const [theme, setTheme] = useState<Theme>(shownTheme);
  const [problem, setProblem] = useState<string>();
  // As it changes on another device, too.
  useEffect(() => watchLook(() => setTheme(shownTheme())), []);
  const choose = (now: Theme) => {
    const before = shownTheme();
    setProblem(undefined);
    showTheme(now);
    client.setThemeChoice(now).catch((e) => {
      showTheme(before);
      setProblem(errorWords(e));
    });
  };
  const named = THEMES.find((offered) => offered.id === theme.theme && offered.id !== "smaltino");
  const choices: [Appearance, string][] = [
    ["system", t("System")],
    ["light", t("Light")],
    ["dark", t("Dark")],
    ...(named ? [] : ([["black", t("Black")]] as [Appearance, string][])),
  ];
  // Black is dark in a known scheme.
  const shown = named && chosen === "black" ? "dark" : chosen;
  const dark = wouldBeDark(theme.theme, chosen);
  return (
    <>
      <div className="setting-choice theme-choice">
        <SectionHeader className="outset" title={t("Theme")} tone="primary" />
        <div role="radiogroup" aria-label={t("Theme")} className="outset">
          {THEMES.map((offered) => {
            const darkHere = wouldBeDark(offered.id, chosen);
            const accent = offered.id === "smaltino" ? ACCENTS.find((one) => one.id === theme.accent) : undefined;
            const sample = accent ? accent.sample : offered.sample;
            return (
              <ListRow
                key={offered.id}
                className={`theme-${offered.id}`}
                wrap
                leading={{ radio: { checked: (named?.id ?? "smaltino") === offered.id, onChange: () => choose({ theme: offered.id, accent: theme.accent }), name: "theme" } }}
                headline={offered.name}
                supporting={offered.id === "smaltino" ? t("Light, dark and black") : offered.light ? t("Light and dark") : t("Dark only")}
                trailing={{ meta: <Swatch sample={darkHere || !sample.light ? sample.dark : sample.light} /> }}
              />
            );
          })}
        </div>
        <p className="muted small">{t("Every device of your account shows the theme chosen here; light or dark is chosen on each device.")}</p>
        {problem && <ErrorText text={problem} assertive />}
      </div>
      {!named && (
        <div className="setting-choice accent-choice">
          <SectionHeader className="outset" title={t("Accent colour")} tone="primary" />
          <div role="radiogroup" aria-label={t("Accent colour")} className="swatches">
            {ACCENTS.map((accent) => (
              <button
                key={accent.id}
                type="button"
                role="radio"
                aria-checked={theme.accent === accent.id}
                aria-label={ACCENT_NAMES[accent.id] ?? accent.name}
                title={ACCENT_NAMES[accent.id] ?? accent.name}
                className={`accent-${accent.id}`}
                onClick={() => theme.accent !== accent.id && choose({ theme: "smaltino", accent: accent.id })}
              >
                <Swatch sample={dark ? accent.sample.dark : accent.sample.light} round />
              </button>
            ))}
          </div>
        </div>
      )}
      <div className="setting-choice appearance-choice">
        <SectionHeader className="outset" title={t("Appearance")} tone="primary" />
        {named && !named.light ? (
          <p className="muted small">{t("{name} comes in dark only.", { name: named.name })}</p>
        ) : (
          <Segmented
            label={t("Appearance")}
            value={shown}
            options={choices}
            onChange={(appearance) => {
              chooseAppearance(appearance);
              setChosen(appearance);
            }}
          />
        )}
      </div>
    </>
  );
}

/** One of the two typefaces that can be chosen: for the interface, or for what is said and written. */
function FontChoice({ use, title }: { use: FontUse; title: string }) {
  const [chosen, setChosen] = useState(() => chosenFont(use));
  return (
    <div className="setting-choice">
      <SectionHeader className="outset" title={title} tone="primary" />
      {/* Each shown in itself, as on Android: the name of a typeface is its own sample. Named
          by the header above it. */}
      <Select
        aria-label={title}
        value={chosen}
        style={{ fontFamily: TYPEFACES.find((face) => face.id === chosen)?.family }}
        options={TYPEFACES.map((face) => ({ value: face.id, label: face.name, style: { fontFamily: face.family } }))}
        onChange={(id) => {
          chooseFont(use, id);
          setChosen(id);
        }}
      />
    </div>
  );
}

/**
 * The other accounts this browser is signed in to, and the way to a further one. One
 * account is on screen at a time; going to another loads the page again as that one.
 */
function Accounts({ client }: { client: Client }) {
  const others = accounts().filter((account) => !account.active);
  // Only the account on screen notifies: this browser is no longer woken for this one.
  const leave = async () => {
    window.dispatchEvent(new Event(LEAVING_ACCOUNT));
    await leaveWebPush(client).catch(() => undefined);
    // (The page loads anew, at its address: for the other account not in the settings.)
    await leaveSettings();
  };
  // A card of rows under its header, as on Android.
  return (
    <Part title={t("Accounts")} rows>
      {others.length > 0 && (
        // Each a row of two lines, as someone with their address is, reaching over the card's
        // padding so that its picture stands at the edge of what else is in the card. (The
        // picture is the letter in its colour: the browser holds no picture of an account
        // that is not on screen, and asking the account on screen for one would tell its
        // server which other accounts share this browser.)
        <ul className="accounts outset" aria-label={t("Other accounts")}>
          {others.map((account) => (
            <li key={account.userId}>
              <ListRow
                density="two-line"
                headline={account.name ?? account.userId}
                supporting={account.name ? account.userId : undefined}
                leading={{ avatar: { client, id: account.userId, url: null, name: account.name ?? localpart(account.userId) } }}
                trailing={{
                  control: (
                    <button
                      type="button"
                      className="link"
                      aria-label={t("Switch to {name}", { name: account.name ?? account.userId })}
                      onClick={async () => {
                        await leave();
                        switchTo(account.userId);
                        loadAnew();
                      }}
                    >
                      {t("Switch")}
                    </button>
                  ),
                }}
              />
            </li>
          ))}
        </ul>
      )}
      <p className="muted small">{t("You can be signed in to several accounts here. One is shown at a time, and only that one notifies you.")}</p>
      <ListRow
        className="outset"
        leading={{ icon: "invite" }}
        headline={t("Add account")}
        onClick={async () => {
          await leave();
          setAdding(true);
          loadAnew();
        }}
      />
    </Part>
  );
}
