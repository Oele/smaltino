import { t } from "./i18n";
import { useId, useRef, useState } from "react";
import type { Client, EventBody, ExportedEvent, ExportProgress } from "./core";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { ListRow } from "./ListRow";
import { SectionHeader } from "./SectionHeader";
import { dateOf, dayOf, localpart, narration } from "./format";
import { degrees } from "./map";
import { ErrorText } from "./ErrorText";
import { TextInput } from "./TextInput";

// Exporting a conversation, from its start (as Element offers it): as text, written here in
// the user's language and time, or as JSON as the core describes messages. Saved as a file.
// As on Android, which asks where to save it.

/** A moment as it is written in an export: date and time of day, here. */
function stamp(timestamp: number): string {
  const at = dateOf(timestamp);
  const two = (n: number) => String(n).padStart(2, "0");
  return `${at.getFullYear()}-${two(at.getMonth() + 1)}-${two(at.getDate())} ${two(at.getHours())}:${two(at.getMinutes())}`;
}

/** What a kind of file is called in an export. */
function mediaName(body: Extract<EventBody, { type: "media" }>): string {
  if (body.voice) return t("Voice message");
  switch (body.media) {
    case "image":
      return t("Picture");
    case "video":
      return t("Video");
    case "audio":
      return t("Sound");
    default:
      return t("File");
  }
}

/** What an event says, in one or more lines of text; nothing for what is not shown in a conversation. */
function said(event: ExportedEvent, name: string): string | undefined {
  const body = event.body;
  switch (body.type) {
    case "text":
    case "notice":
      return `${name}: ${body.text}`;
    case "emote":
      return `* ${name} ${body.text}`;
    case "media": {
      const words = body.text && body.text !== body.filename ? ` ${body.text}` : "";
      return `${name}: [${mediaName(body)}: ${body.filename}]${words}`;
    }
    case "gallery":
      return `${name}: ${[...body.files.flatMap((file) => (file.type === "media" ? [`[${mediaName(file)}: ${file.filename}]`] : [])), body.text].filter(Boolean).join(" ")}`;
    case "location": {
      const what = body.description ?? (body.sender_was_there ? t("Location") : t("Place"));
      return `${name}: [${what}]${body.place ? ` ${degrees(body.place.latitude, body.place.longitude)}` : ""}`;
    }
    case "live_location":
      return `${name}: [${t("Live location")}]${body.place ? ` ${degrees(body.place.latitude, body.place.longitude)}` : ""}`;
    case "poll":
      return `${name}: [${t("Poll: {question}", { question: body.question })}] ${body.answers.map((answer) => answer.text).join(" / ")}`;
    case "redacted":
      return `${name}: [${t("Message deleted")}]`;
    case "unable_to_decrypt":
      return `${name}: [${t("Not readable on this device")}]`;
    case "unsupported":
      return undefined;
    default: {
      const told = narration(body, name);
      return told === undefined ? undefined : `— ${told}`;
    }
  }
}

/** A conversation as text: a line on top, then each event with when and who. */
export function exportText(roomName: string, events: ExportedEvent[], now = Date.now()): string {
  const lines = [t("{room}, exported by Smaltino on {time}", { room: roomName, time: stamp(now) }), ""];
  for (const event of events) {
    const name = event.sender_name ?? localpart(event.sender);
    const words = said(event, name);
    if (words === undefined) continue;
    // An answer in a thread is set apart; what was changed says so.
    const thread = event.in_thread ? "↳ " : "";
    const edited = event.edited ? ` ${t("(edited)")}` : "";
    lines.push(`[${stamp(event.timestamp)}] ${thread}${words}${edited}`);
  }
  return `${lines.join("\n")}\n`;
}

/** A name for the file: the room's name and the day, without what file names may not hold. */
function fileName(roomName: string, extension: string): string {
  const safe = roomName.replace(/[\\/:*?"<>|\u0000-\u001f]+/g, " ").trim() || t("Conversation");
  return `${safe} ${stamp(Date.now()).slice(0, 10)}.${extension}`;
}

/** Hands the browser a file to save. */
function save(contents: string, name: string, type: string) {
  const url = URL.createObjectURL(new Blob([contents], { type }));
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  document.body.append(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 60_000);
}

/** A day as an `<input type="date">` holds it (YYYY-MM-DD), in the user's own time. */
function dayField(date: Date): string {
  return date.toLocaleDateString("sv");
}

/** Where a day begins, and where it ends (its last millisecond), in the user's own time. */
function dayStarts(day: string): number {
  return new Date(`${day}T00:00`).getTime();
}
function dayEnds(day: string): number {
  const next = new Date(`${day}T00:00`);
  next.setDate(next.getDate() + 1);
  return next.getTime() - 1;
}

/** One of a few, in a dialog: a compact list row with its choice at its start, its words in line with the title. */
function Choice({ name, checked, disabled, onChoose, label }: { name: string; checked: boolean; disabled: boolean; onChoose: () => void; label: string }) {
  return <ListRow className="outset" density="compact" wrap leading={{ radio: { name, checked, onChange: onChoose } }} disabled={disabled} headline={label} />;
}

/**
 * Exporting a room's conversation: which form, all of it or a stretch of days, then saved as
 * a file. As it gathers, how far it has come: back to which day, and how much of the way
 * back to where it stops (no server says how many events a room has).
 */
export function ExportDialog({ client, roomId, roomName, onClose }: { client: Client; roomId: string; roomName: string; onClose: () => void }) {
  const [form, setForm] = useState<"text" | "json">("text");
  // A stretch of days, or all of it: the last month, to begin with.
  const [some, setSome] = useState(false);
  const today = dayField(new Date());
  const [first, setFirst] = useState(() => {
    const monthAgo = new Date();
    monthAgo.setMonth(monthAgo.getMonth() - 1);
    return dayField(monthAgo);
  });
  const [last, setLast] = useState(today);
  const backwards = some && first !== "" && last !== "" && first > last;
  const [progress, setProgress] = useState<ExportProgress>();
  const [problem, setProblem] = useState<string>();
  const exporting = progress !== undefined;
  const forms = useId();
  const periods = useId();
  // Closed while gathering: what comes after is not saved.
  const closed = useRef(false);
  const close = () => {
    closed.current = true;
    onClose();
  };
  const run = () => {
    setProgress({ gathered: 0, reached: null, done: null });
    setProblem(undefined);
    // (A day left empty leaves that end open.)
    const period = some ? { from: first ? dayStarts(first) : null, until: last ? dayEnds(last) : null } : { from: null, until: null };
    const done =
      form === "json"
        ? client.exportRoomJson(roomId, period, setProgress).then((json) => closed.current || save(json, fileName(roomName, "json"), "application/json"))
        : client
            .exportRoom(roomId, period, setProgress)
            .then((events) => closed.current || save(exportText(roomName, events), fileName(roomName, "txt"), "text/plain;charset=utf-8"));
    done.then(close, (e) => {
      if (closed.current) return;
      setProblem(e instanceof Error ? e.message : String(e));
      setProgress(undefined);
    });
  };
  return (
    <Dialog title={t("Export conversation")} onClose={close}>
      <div className="stack">
        <p className="muted small">
          {t("Everything from the start of this conversation that this device can read, saved as a file. Pictures and other files are named, not included.")}
        </p>
        {/* Each choice a list row in line with the title, under its header, as on Android. */}
        <fieldset className="choices" disabled={exporting} aria-labelledby={forms}>
          <SectionHeader className="outset" id={forms} title={t("Form")} tone="primary" atTop />
          <Choice name="export-form" checked={form === "text"} disabled={exporting} onChoose={() => setForm("text")} label={t("Text, to read")} />
          <Choice name="export-form" checked={form === "json"} disabled={exporting} onChoose={() => setForm("json")} label={t("JSON, for programs")} />
        </fieldset>
        <fieldset className="choices" disabled={exporting} aria-labelledby={periods}>
          <SectionHeader className="outset" id={periods} title={t("Period")} tone="primary" atTop />
          <Choice name="export-period" checked={!some} disabled={exporting} onChoose={() => setSome(false)} label={t("All of it")} />
          <Choice name="export-period" checked={some} disabled={exporting} onChoose={() => setSome(true)} label={t("Only a period")} />
          {some && (
            <span className="export-days">
              <TextInput kind="date" label={t("First day")} value={first} max={today} onChange={setFirst} />
              {/* Under the day it is about, as the field's own words, heard at once. */}
              <TextInput
                kind="date"
                label={t("Last day")}
                value={last}
                max={today}
                onChange={setLast}
                error={backwards ? t("The first day comes after the last.") : undefined}
                urgent
              />
            </span>
          )}
        </fieldset>
        {progress && (
          <div className="export-progress">
            <span className="export-bar">
              {/* (Without a value it shows that something goes on, not how much.) */}
              <progress aria-label={t("Export conversation")} max={1} value={progress.done ?? undefined} />
              {/* (Rounded down: never 100% before it is done.) */}
              {progress.done !== null && <span>{Math.floor(progress.done * 100)}%</span>}
            </span>
            <p className="muted" role="status">
              {progress.reached !== null
                ? t("Gathered {n} events, back to {date}…", { n: progress.gathered, date: dayOf(progress.reached) })
                : t("Gathered {n} events…", { n: progress.gathered })}
            </p>
          </div>
        )}
        {problem && <ErrorText text={problem} assertive />}
        <span className="dialog-actions">
          <Button kind="text" onClick={close}>
            {t("Cancel")}
          </Button>
          <Button kind="text" disabled={exporting || backwards} onClick={run}>
            {t("Export")}
          </Button>
        </span>
      </div>
    </Dialog>
  );
}
