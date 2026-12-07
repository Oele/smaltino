import { t } from "./i18n";
import { useEffect, useState } from "react";
import type { Client, Person } from "./core";
import { localpart } from "./format";
import { ListRow } from "./ListRow";
import { EmptyState } from "./EmptyState";
import { ErrorText } from "./ErrorText";
import { LoadingInline } from "./Loading";
import { TextInput } from "./TextInput";

const FULL_ID = /^@[^:\s]+:\S+$/;

/**
 * A field for finding someone: type a name to search the server's directory, or a full
 * Matrix ID (@name:server) to look that exact person up.
 */
export function PeoplePicker({
  client,
  label,
  exclude = [],
  includeSelf,
  autoFocus,
  onPick,
}: {
  client: Client;
  label: string;
  exclude?: string[];
  /** The sender filter can also search the signed-in account; the directory omits it. */
  includeSelf?: Person;
  autoFocus?: boolean;
  onPick: (person: Person) => void;
}) {
  const [query, setQuery] = useState("");
  const [result, setResult] = useState<{ client: Client; text: string; people: Person[]; failed?: boolean }>();
  const text = query.trim();
  const exactSelf = text === includeSelf?.user_id;
  const search = text.length >= 2 && !exactSelf;

  useEffect(() => {
    if (!search) return;
    let current = true;
    // Wait for a pause in typing before asking the server.
    const timer = setTimeout(async () => {
      try {
        let found: Person[];
        if (FULL_ID.test(text)) {
          const person = await client.findPerson(text);
          found = person ? [person] : [];
        } else {
          found = await client.searchPeople(text.replace(/^@/, ""));
        }
        if (current) setResult({ client, text, people: found });
      } catch {
        if (current) setResult({ client, text, people: [], failed: true });
      }
    }, 250);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [client, text, search]);

  const latest = search && result?.client === client && result.text === text ? result : undefined;
  const needle = text.toLowerCase();
  const selfMatch = includeSelf && !exclude.includes(includeSelf.user_id) && needle.length >= 2 &&
    (includeSelf.user_id.toLowerCase().includes(needle) || includeSelf.display_name?.toLowerCase().includes(needle));
  const shown = (latest?.people ?? []).filter((p) => !exclude.includes(p.user_id) && !(selfMatch && p.user_id === includeSelf.user_id));
  // The local profile is ready even while the directory is answering.
  if (selfMatch) shown.unshift(includeSelf);
  return (
    <div className="picker">
      <TextInput
        label={label}
        value={query}
        onChange={setQuery}
        placeholder={t("Name or @user:server")}
        autoCapitalize="none"
        autoCorrect="off"
        spellCheck={false}
        autoFocus={autoFocus}
      />
      <div aria-live="polite">
        {search && !latest && <LoadingInline words={t("Searching…")} />}
        {latest && !latest.failed && !latest.people.length && !shown.length && (
          <EmptyState text={FULL_ID.test(text) ? t("Nobody has that address.") : t("Nobody found. Try their full address, like @name:server.")} />
        )}
        {latest?.failed && <ErrorText text={t("The search failed. Try again.")} />}
      </div>
      {/* Each found is a row of two lines, its picture in line with the field's edge. */}
      {shown.length > 0 && (
        <ul className="people outset">
          {shown.map((person) => {
            const name = person.display_name ?? localpart(person.user_id);
            return (
              <li key={person.user_id}>
                <ListRow
                  headline={name}
                  supporting={person.user_id}
                  leading={{ avatar: { client, id: person.user_id, url: person.avatar_url, name } }}
                  onClick={() => {
                    onPick(person);
                    setQuery("");
                  }}
                />
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
