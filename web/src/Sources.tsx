import { t } from "./i18n";
import { useEffect, useState } from "react";
import type { AccountDataSource, Client, EventSource, RoomSources, StateSource, Timeline } from "./core";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { ErrorText } from "./ErrorText";
import { ListRow } from "./ListRow";
import { LoadingRows, LoadingView } from "./Loading";
import { DetailsList } from "./MediaDetails";
import { SectionHeader } from "./SectionHeader";

// Developer mode (developer.ts), read-only: what a message and a room are made of, as JSON,
// to read and to copy, as Element's "View source" and /devtools have it. What each holds is
// the core's to say (sources.rs); the same pages are on Android (ui/Sources.kt) and iOS
// (Sources.swift), in the same words.

/** A block of JSON as it came: its lines kept, broken at the block's edge, selectable, with a button that copies it. */
function SourceBlock({ label, json }: { label?: string; json: string }) {
  const [copied, setCopied] = useState(false);
  const [problem, setProblem] = useState<string>();
  return (
    <section className="source" aria-label={label}>
      <div className="source-head">
        {label && <h3>{label}</h3>}
        <Button
          kind="text"
          icon="copy"
          onClick={() =>
            navigator.clipboard.writeText(json).then(
              () => {
                setProblem(undefined);
                setCopied(true);
              },
              () => setProblem(t("The text could not be copied.")),
            )
          }
        >
          {copied ? t("Copied") : t("Copy")}
        </Button>
      </div>
      {/* (Reached by the keyboard as well, to scroll it.) */}
      <pre tabIndex={0}>{json}</pre>
      {problem && <ErrorText text={problem} assertive />}
    </section>
  );
}

/**
 * A message's source, from "View source" among what can be done with it: its event ID, who
 * sent it and the room's ID, then the event as the server sent it, and for an encrypted one
 * that this device could read, the event as decrypted.
 */
export function EventSourceDialog({ timeline, id, onClose }: { timeline: Timeline; id: string; onClose: () => void }) {
  const [source, setSource] = useState<EventSource>();
  const [problem, setProblem] = useState<string>();
  useEffect(() => {
    let current = true;
    timeline.eventSource(id).then(
      (found) => current && setSource(found),
      (e) => current && setProblem(e instanceof Error ? e.message : String(e)),
    );
    return () => {
      current = false;
    };
  }, [timeline, id]);
  return (
    <Dialog title={t("View source")} onClose={onClose}>
      {problem && <ErrorText text={problem} assertive />}
      {!source && !problem && <LoadingView />}
      {source && (
        <>
          <DetailsList
            lines={[
              [t("Event ID"), source.event_id],
              [t("Sender"), source.sender],
              [t("Room ID"), source.room_id],
            ]}
          />
          <SourceBlock label={t("As the server sent it")} json={source.original} />
          {source.decrypted && <SourceBlock label={t("Decrypted")} json={source.decrypted} />}
        </>
      )}
    </Dialog>
  );
}

/** One piece of state or of account data, opened: what it is, and all of it. */
type Opened = { title: string; subtitle?: string; json: string };

/** A state event's kinds, each with the events of that kind (by state key, as the core has them). */
function byKind(state: StateSource[]): [string, StateSource[]][] {
  const kinds = new Map<string, StateSource[]>();
  for (const one of state) kinds.set(one.event_type, [...(kinds.get(one.event_type) ?? []), one]);
  return [...kinds];
}

/**
 * The room's developer tools, a page of its info: its ID, version and creator; its state,
 * by kind (a kind with several events opens the list of their state keys), and the account
 * data, the room's and the account's, by kind; each opens its JSON. Asked for once as the
 * page opens (the state of the server, the account data as sync brought it), and again by
 * "Try again" after a failure.
 */
export function DeveloperPage({ client, roomId }: { client: Client; roomId: string }) {
  const [sources, setSources] = useState<RoomSources>();
  const [problem, setProblem] = useState<string>();
  const [asked, setAsked] = useState(0);
  const [kind, setKind] = useState<StateSource[]>();
  const [opened, setOpened] = useState<Opened>();
  useEffect(() => {
    let current = true;
    setSources(undefined);
    setProblem(undefined);
    client.roomSources(roomId).then(
      (found) => current && setSources(found),
      (e) => current && setProblem(e instanceof Error ? e.message : String(e)),
    );
    return () => {
      current = false;
    };
  }, [client, roomId, asked]);
  if (problem) return <ErrorText text={problem} onRetry={() => setAsked((n) => n + 1)} />;
  if (!sources) return <LoadingRows className="outset" count={3} words={t("Loading…")} />;
  const openState = (one: StateSource) => setOpened({ title: one.event_type, subtitle: one.state_key || undefined, json: one.json });
  const accountData = (title: string, data: AccountDataSource[]) => (
    <>
      <SectionHeader title={title} count={data.length} level={4} />
      {data.length === 0 && <p className="muted source-none">{t("None")}</p>}
      {data.map((one) => (
        <ListRow key={one.event_type} headline={one.event_type} trailing="chevron" onClick={() => setOpened({ title: one.event_type, json: one.json })} />
      ))}
    </>
  );
  return (
    <section className="developer" aria-label={t("Developer tools")}>
      <DetailsList
        lines={[
          [t("Room ID"), sources.room_id],
          [t("Room version"), sources.version],
          [t("Creator"), sources.creator ?? t("None")],
        ]}
      />
      {/* (Reaching over the panel's padding, as its other lists do.) */}
      <nav className="outset" aria-label={t("Room state")}>
        <SectionHeader title={t("Room state")} count={sources.state.length} level={4} />
        {byKind(sources.state).map(([type, events]) => (
          <ListRow
            key={type}
            headline={type}
            supporting={events.length > 1 ? t("{n} events", { n: events.length }) : events[0]!.state_key || undefined}
            trailing="chevron"
            onClick={() => (events.length > 1 ? setKind(events) : openState(events[0]!))}
          />
        ))}
      </nav>
      <nav className="outset" aria-label={t("Account data in this room")}>
        {accountData(t("Account data in this room"), sources.room_account_data)}
      </nav>
      <nav className="outset" aria-label={t("Account data")}>
        {accountData(t("Account data"), sources.account_data)}
      </nav>
      {kind && (
        <Dialog title={kind[0]!.event_type} onClose={() => setKind(undefined)}>
          <nav className="outset" aria-label={kind[0]!.event_type}>
            {kind.map((one) => (
              <ListRow key={one.state_key} density="compact" headline={one.state_key || " "} trailing="chevron" onClick={() => openState(one)} />
            ))}
          </nav>
        </Dialog>
      )}
      {opened && (
        <Dialog title={opened.title} onClose={() => setOpened(undefined)}>
          {opened.subtitle && <DetailsList lines={[[t("State key"), opened.subtitle]]} />}
          <SourceBlock json={opened.json} />
        </Dialog>
      )}
    </section>
  );
}
