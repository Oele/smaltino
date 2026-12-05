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
  autoFocus,
  onPick,
}: {
  client: Client;
  label: string;
  exclude?: string[];
  autoFocus?: boolean;
  onPick: (person: Person) => void;
}) {
  const [query, setQuery] = useState("");
  const [people, setPeople] = useState<Person[]>([]);
  const [status, setStatus] = useState<"idle" | "searching" | "none" | "error">("idle");

  useEffect(() => {
    const text = query.trim();
    if (text.length < 2) {
      setPeople([]);
      setStatus("idle");
      return;
    }
    let current = true;
    setStatus("searching");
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
        if (!current) return;
        setPeople(found);
        setStatus(found.length ? "idle" : "none");
      } catch {
        if (current) setStatus("error");
      }
    }, 250);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [client, query]);

  const shown = people.filter((p) => !exclude.includes(p.user_id));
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
        {status === "searching" && <LoadingInline words={t("Searching…")} />}
        {status === "none" && (
          <EmptyState text={FULL_ID.test(query.trim()) ? t("Nobody has that address.") : t("Nobody found. Try their full address, like @name:server.")} />
        )}
        {status === "error" && <ErrorText text={t("The search failed. Try again.")} />}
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
