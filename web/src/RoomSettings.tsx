import { t } from "./i18n";
import { useCallback, useEffect, useId, useState } from "react";
import { useSuspended } from "./account";
import type { Client, History, Joining, Levels, Role, RoomSettings } from "./core";
import { Button } from "./Button";
import { ConfirmDialog } from "./Dialog";
import { ListRow } from "./ListRow";
import { SectionHeader } from "./SectionHeader";
import { ErrorText } from "./ErrorText";
import { LoadingView } from "./Loading";
import { TextInput } from "./TextInput";
import { Select } from "./Choices";

const JOINING: [Joining, string][] = [
  ["invited", t("Only people who are invited")],
  ["anyone", t("Anyone who has the address or finds the room")],
  ["asking", t("Anyone may ask; someone in the room lets them in")],
];

/** Who may join, of a space: in words that do not speak of a room. */
const SPACE_JOINING: [Joining, string][] = [
  ["invited", t("Only people who are invited")],
  ["anyone", t("Anyone who has the address or finds the space")],
  ["asking", t("Anyone may ask; someone in the space lets them in")],
];

/**
 * The choices of who may join that the room is offered (the core says which: those for the
 * members of a space where there is a space to name and the room's version knows the rule),
 * the one it has among them, each with the space it names.
 */
function joiningChoices(settings: RoomSettings, isSpace: boolean): [Joining, string][] {
  const space = settings.joining_space ?? "";
  const all: [Joining, string][] = [
    ...(isSpace ? SPACE_JOINING : JOINING),
    ["space_members", t("Members of {space}", { space })],
    ["asking_or_space_members", t("Members of {space}; anyone else may ask", { space })],
  ];
  return all.filter(([value]) => settings.joining_choices.includes(value) || settings.joining === value);
}

const HISTORY: [History, string][] = [
  ["since_joined", t("Members, from when they joined")],
  ["since_invited", t("Members, from when they were invited")],
  ["everything", t("Members, all of it")],
  ["anyone", t("Anyone, without being in the room")],
];

const ROLES: [Role, string][] = [
  ["member", t("Everyone")],
  ["moderator", t("Moderators and admins")],
  ["admin", t("Admins only")],
];

/** What describes a room, each of which can take a role of its own. */
const DESCRIBING: [keyof Levels, string][] = [
  ["name", t("Change name")],
  ["topic", t("Change topic")],
  ["avatar", t("Change picture")],
];

/** (`describe` stands for the three above, as long as one role goes for all of them.) */
const LEVELS: [keyof Levels | "describe", string][] = [
  ["say", t("Write messages")],
  ["invite", t("Invite people")],
  ["remove", t("Remove people")],
  ["ban", t("Ban people")],
  ["delete", t("Delete what others wrote")],
  ["describe", t("Change name, topic and picture")],
  ["settings", t("Change these settings")],
];

/** Nobody writes in a space: what goes for messages says nothing there. */
const OF_MESSAGES = ["say", "delete"];

/**
 * The two pages a room's settings are on, as Element X has them: who may come in and read,
 * its address, encryption and version ("security"); and what it takes to do each thing ("roles").
 */
export type SettingsPart = "security" | "roles";

/**
 * How a room is run: who may come in, who may read what was said before, its address,
 * encryption ("Security & privacy"); or what it takes to do each thing ("Roles &
 * permissions"), as `part` says. Each choice is made at once; what the user may not change
 * is shown and cannot be touched. A space has no messages: what is about those is left out.
 */
export function RoomSettingsSection({
  client,
  roomId,
  part = "security",
  space = false,
  onOpenRoom,
}: {
  client: Client;
  roomId: string;
  part?: SettingsPart;
  /** Whether it is a space. */
  space?: boolean;
  onOpenRoom?: (roomId: string) => void;
}) {
  const [settings, setSettings] = useState<RoomSettings>();
  const [problem, setProblem] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [address, setAddress] = useState("");
  const [encrypting, setEncrypting] = useState(false);
  const [upgrading, setUpgrading] = useState(false);
  const [resetting, setResetting] = useState(false);
  const [advanced, setAdvanced] = useState(false);
  const suspended = useSuspended();
  const levels = useId();
  const advancedHead = useId();
  const joiningHead = useId();
  const historyHead = useId();
  const load = useCallback(
    () =>
      client.roomSettings(roomId).then((now) => {
        setSettings(now);
        setAddress(now.address ?? "");
      }),
    [client, roomId],
  );
  useEffect(() => {
    load().catch((e) => setProblem(e instanceof Error ? e.message : String(e)));
  }, [load]);
  // And whatever the room says of them later: changed by someone else, or first known where the
  // room was only just made. (An address being typed stays.)
  useEffect(() => {
    let before: string | undefined;
    return client.onRoomSettings(roomId, (now) => {
      const address = now.address ?? "";
      const known = before;
      before = address;
      setSettings(now);
      setAddress((typed) => (typed === (known ?? "") ? address : typed));
    });
  }, [client, roomId]);
  /**
   * What was just chosen, shown as chosen while the server is asked: a radio or a select
   * showed the choice before it until the server had answered.
   */
  const [asked, setAsked] = useState<Partial<Pick<RoomSettings, "joining" | "history" | "levels">>>({});
  // One change at a time, and the settings are read again after each.
  const change = (what: Promise<void>, chosen: typeof asked = {}) => {
    setBusy(true);
    setAsked(chosen);
    setProblem(undefined);
    what
      .then(load)
      .catch((e) => {
        setProblem(e instanceof Error ? e.message : String(e));
        return load().catch(() => undefined);
      })
      .finally(() => {
        setBusy(false);
        setAsked({});
      });
  };
  if (!settings) {
    // Not had at all: said, with the way to ask again; until then a spinner.
    const again = () => {
      setProblem(undefined);
      load().catch((e) => setProblem(e instanceof Error ? e.message : String(e)));
    };
    return problem ? <ErrorText text={problem} onRetry={again} /> : <LoadingView />;
  }
  const typed = address.trim();
  const shown = { ...settings, ...asked };
  if (part === "roles") {
    const fixed = busy || !settings.may_set_levels;
    // Each a select (Choices.tsx): three values, each a few words, in a form.
    const choice = (what: string, label: string, sets: (keyof Levels)[]) => {
      const [now, ...others] = new Set(sets.map((one) => shown.levels[one]));
      const same = now !== undefined && others.length === 0;
      return (
        <Select
          key={what}
          label={label}
          value={same ? now : ""}
          // Roles that differ are chosen one by one, under "Advanced": one for all of them
          // would undo what was chosen there.
          options={same ? ROLES.map(([value, name]) => ({ value, label: name })) : [{ value: "", label: t("Different roles") }]}
          disabled={fixed || !same}
          onChange={(role) => {
            const levels = { ...settings.levels, ...Object.fromEntries(sets.map((one) => [one, role])) };
            change(client.setLevels(roomId, settings.levels, levels), { levels });
          }}
        />
      );
    };
    return (
      <div className="room-settings" aria-busy={busy}>
        {problem && <ErrorText text={problem} assertive />}
        {/* Who may do what, under its header in the primary, as a group of settings has it. */}
        <fieldset disabled={fixed} aria-labelledby={levels}>
          <SectionHeader className="outset" id={levels} title={t("Who may…")} tone="primary" atTop />
          {LEVELS.filter(([what]) => !space || !OF_MESSAGES.includes(what)).map(([what, label]) =>
            choice(what, label, what === "describe" ? DESCRIBING.map(([one]) => one) : [what]),
          )}
        </fieldset>
        {/* (Beside the fields, not in them: also who may change nothing opens it, to look.) */}
        <SectionHeader className="outset" id={advancedHead} title={t("Advanced")} tone="primary" expanded={advanced} onFold={() => setAdvanced((open) => !open)} />
        {advanced && (
          <fieldset disabled={fixed} aria-labelledby={advancedHead}>
            {DESCRIBING.map(([what, label]) => choice(what, label, [what]))}
          </fieldset>
        )}
        {!space && settings.may_set_levels && !suspended && (
          <ListRow className="outset" wrap leading={{ icon: "again" }} headline={t("Reset permissions")} disabled={busy} onClick={() => setResetting(true)} />
        )}
        {resetting && (
          <ConfirmDialog
            title={t("Reset permissions?")}
            text={t("Everyone will be able to write and invite people. The other actions shown here will require a moderator or admin. People keep their roles.")}
            action={t("Reset permissions")}
            lockWhileBusy
            onConfirm={() =>
              client.resetLevels(roomId).then(() => {
                setResetting(false);
                change(Promise.resolve());
              })
            }
            onCancel={() => setResetting(false)}
          />
        )}
      </div>
    );
  }
  return (
    <div className="room-settings" aria-busy={busy}>
      {problem && <ErrorText text={problem} assertive />}
      {/* Who may join and who may read what was said: each choice a sentence, so radio rows
          under their header, all of them seen at once, as on iOS (and Export's period on all
          three); a menu would hide them. The arrows go through them, choosing, as radios do. */}
      <fieldset className="choices" disabled={busy || !settings.may_set_joining} aria-labelledby={joiningHead}>
        <SectionHeader className="outset" id={joiningHead} title={t("Who may join")} tone="primary" atTop />
        {joiningChoices(settings, space).map(([value, label]) => (
          <Choice
            key={value}
            name={joiningHead}
            checked={shown.joining === value}
            disabled={busy || !settings.may_set_joining}
            onChoose={() => change(client.setJoining(roomId, value), { joining: value })}
            label={label}
          />
        ))}
        {/* (A rule set elsewhere is said, and cannot be chosen here.) */}
        {settings.joining === "other" && <Choice name={joiningHead} checked={shown.joining === "other"} disabled onChoose={() => undefined} label={t("A rule of another kind, set elsewhere")} />}
      </fieldset>
      {!space && <fieldset className="choices" disabled={busy || !settings.may_set_history} aria-labelledby={historyHead} aria-describedby={`${historyHead}-holds`}>
        <SectionHeader className="outset" id={historyHead} title={t("Who may read what was said before")} tone="primary" />
        {HISTORY.map(([value, label]) => (
          <Choice
            key={value}
            name={historyHead}
            checked={shown.history === value}
            disabled={busy || !settings.may_set_history}
            onChoose={() => change(client.setHistory(roomId, value), { history: value })}
            label={label}
          />
        ))}
        <p id={`${historyHead}-holds`} className="muted small">
          {t("A change holds for what is said from now on.")}
        </p>
      </fieldset>}
      <form
        className="room-address"
        onSubmit={(e) => {
          e.preventDefault();
          change(client.setAddress(roomId, typed || undefined));
        }}
      >
        <TextInput
          label={t("Address")}
          value={address}
          onChange={setAddress}
          placeholder={t("#name:your.server")}
          disabled={busy || !settings.may_set_address}
          aria-label={space ? t("Address") : t("Room address")}
        />
        {settings.may_set_address && typed !== (settings.address ?? "") && (
          // Not why the page is there: outlined, as on Android.
          <Button kind="outlined" type="submit" disabled={busy}>
            {typed ? t("Save address") : t("Remove address")}
          </Button>
        )}
      </form>
      {/* A box the whole row ticks, reaching out over the page's padding: its box in line with the field. */}
      <ListRow
        className="outset"
        wrap
        leading={{ check: { checked: settings.listed, onChange: (listed) => change(client.setListed(roomId, listed)) } }}
        disabled={busy || !settings.may_set_address}
        headline={t("Listed in the server's room directory")}
      />
      {!space && <div className="room-encryption">
        {settings.encrypted ? (
          <p>{t("Encrypted end to end. That cannot be switched off.")}</p>
        ) : !settings.may_encrypt ? (
          <p>{t("Not encrypted.")}</p>
        ) : (
          <>
            <p>{t("Not encrypted.")}</p>
            <ListRow className="outset" leading={{ icon: "lock" }} headline={t("Switch encryption on…")} disabled={busy} onClick={() => setEncrypting(true)} />
          </>
        )}
      </div>}
      {/* Asked in a dialog, as upgrading is and as on Android and iOS (it was asked in the page,
          its answer first and filled). It cannot be undone, but takes nothing away: a plain
          answer. */}
      {encrypting && settings.may_encrypt && !settings.encrypted && (
        <ConfirmDialog
          title={t("Switch encryption on?")}
          text={t("It cannot be switched off again, and what was said before stays unencrypted.")}
          action={t("Switch on")}
          danger={false}
          onConfirm={() =>
            client.encryptRoom(roomId).then(() => {
              setEncrypting(false);
              change(Promise.resolve());
            })
          }
          onCancel={() => setEncrypting(false)}
        />
      )}
      {/* Its version, and the way to a newer one for those who may: a new room in its place. */}
      {!space && <div className="room-version">
        {settings.version && <p>{t("Room version {version}.", { version: settings.version })}</p>}
        {settings.upgrade_to && settings.may_upgrade && (
          <ListRow
            className="outset"
            leading={{ icon: "upgrade" }}
            headline={t("Upgrade to version {version}…", { version: settings.upgrade_to })}
            disabled={busy}
            onClick={() => setUpgrading(true)}
          />
        )}
      </div>}
      {/* Asked in a dialog, as on Android and iOS; a plain answer, as it takes nothing away. */}
      {upgrading && settings.upgrade_to && settings.may_upgrade && (
        <ConfirmDialog
          title={t("Upgrade this room?")}
          text={t("Upgrade to version {version}? A new room is made in its place, and its members are invited to it. This room stays, with what was said in it, and leads to the new one.", { version: settings.upgrade_to })}
          action={t("Upgrade")}
          danger={false}
          onConfirm={() =>
            client.upgradeRoom(roomId).then((newRoom) => {
              setUpgrading(false);
              onOpenRoom?.(newRoom);
            })
          }
          onCancel={() => setUpgrading(false)}
        />
      )}
    </div>
  );
}

/** One of a few, each a sentence: a list row with its choice at its start, its words in full. */
function Choice({ name, checked, disabled, onChoose, label }: { name: string; checked: boolean; disabled: boolean; onChoose: () => void; label: string }) {
  return <ListRow className="outset" wrap leading={{ radio: { name, checked, onChange: onChoose } }} disabled={disabled} headline={label} />;
}
