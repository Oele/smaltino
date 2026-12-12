import { useEffect, useState } from "react";
import { Button } from "./Button";
import type { Client, Person } from "./core";
import { Dialog } from "./Dialog";
import { EmptyState } from "./EmptyState";
import { ErrorText } from "./ErrorText";
import { t } from "./i18n";
import { ListRow } from "./ListRow";
import { LoadingInline } from "./Loading";

/**
 * The way to the people the user ignores, among the privacy settings, as Element's "Blocked
 * users": a row that opens them, each with a way to stop ignoring them. As on Android and iOS.
 */
export function IgnoredPeopleRow({ client }: { client: Client }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <ListRow className="outset ignored-people" leading={{ icon: "person" }} headline={t("Ignored people")} trailing="chevron" onClick={() => setOpen(true)} />
      {open && <IgnoredPeopleDialog client={client} onClose={() => setOpen(false)} />}
    </>
  );
}

/**
 * Who the user ignores (the account's `m.ignored_user_list`), by name and Matrix ID, read
 * when it opens and again after each one is let go: the core waits for the change to come
 * back before it answers, so the list asked then holds it.
 */
function IgnoredPeopleDialog({ client, onClose }: { client: Client; onClose: () => void }) {
  const [people, setPeople] = useState<Person[]>();
  const [busy, setBusy] = useState<string>();
  const [problem, setProblem] = useState<string>();
  const said = (e: unknown) => (e instanceof Error ? e.message : String(e));

  useEffect(() => {
    let current = true;
    client.ignoredPeople().then(
      (found) => current && setPeople(found),
      (e) => current && setProblem(said(e)),
    );
    return () => {
      current = false;
    };
  }, [client]);

  async function stopIgnoring(userId: string) {
    setBusy(userId);
    setProblem(undefined);
    try {
      await client.setIgnored(userId, false);
      setPeople(await client.ignoredPeople());
    } catch (e) {
      setProblem(said(e));
    } finally {
      setBusy(undefined);
    }
  }

  let list;
  if (people === undefined) {
    list = !problem && <LoadingInline />;
  } else if (people.length === 0) {
    list = <EmptyState text={t("You are not ignoring anyone.")} live />;
  } else {
    list = (
      <ul className="outset" aria-label={t("Ignored people")}>
        {people.map((person) => {
          const name = person.display_name ?? person.user_id;
          return (
            <li key={person.user_id}>
              <ListRow
                leading={{ avatar: { client, id: person.user_id, url: person.avatar_url, name } }}
                headline={name}
                supporting={person.display_name ? person.user_id : undefined}
                trailing={{
                  control: (
                    <Button kind="text" aria-label={t("Stop ignoring {name}", { name })} disabled={busy !== undefined} onClick={() => void stopIgnoring(person.user_id)}>
                      {t("Stop ignoring")}
                    </Button>
                  ),
                }}
              />
            </li>
          );
        })}
      </ul>
    );
  }
  return (
    <Dialog title={t("Ignored people")} onClose={onClose}>
      <p>{t("You do not see what the people you ignore write, and they cannot invite you. They are not told.")}</p>
      {problem && <ErrorText text={problem} assertive />}
      {list}
    </Dialog>
  );
}
