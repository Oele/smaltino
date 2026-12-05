import { t } from "./i18n";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { Button } from "./Button";
import { IconButton } from "./Icon";
import { ErrorText } from "./ErrorText";

/** A modal dialog on the browser's own <dialog>, so focus and Escape behave as expected. */
export function Dialog({
  title,
  onClose,
  role,
  children,
}: {
  title: string;
  onClose: () => void;
  /** `alertdialog` for a question that wants an answer before anything else. */
  role?: "alertdialog";
  children: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = ref.current;
    if (dialog && !dialog.open) dialog.showModal();
  }, []);
  return (
    <dialog
      ref={ref}
      role={role}
      aria-label={title}
      // Only its own closing: that of a dialog opened from within it (a picture by itself)
      // passes by here as well.
      onClose={(event) => {
        if (event.target === ref.current) onClose();
      }}
      onClick={(event) => {
        // A click on the backdrop lands on the dialog element itself.
        if (event.target === ref.current) onClose();
      }}
    >
      <div className="dialog-body">
        <header>
          <h2>{title}</h2>
          <IconButton icon="close" label={t("Close")} onClick={onClose} />
        </header>
        {children}
      </div>
    </dialog>
  );
}

/**
 * A question before something that is not undone, as Android's: the question as the title,
 * a line that says what follows, and the two answers, "Cancel" and then the one that acts, at
 * the dialog's end; both text buttons, the second in the error colour where it takes
 * something away (`danger`, as it is unless said otherwise). What is to be filled in first
 * (a reason, a password) goes under the text and has the focus when the dialog opens; the
 * answer waits until it is `ready`, and Enter in a field gives it. A refusal is said in the
 * dialog, which then stays.
 */
export function ConfirmDialog({
  title,
  text,
  action,
  busyAction,
  danger = true,
  ready = true,
  onConfirm,
  onCancel,
  children,
}: {
  title: string;
  text?: string;
  action: string;
  /** What the button says while it acts. */
  busyAction?: string;
  danger?: boolean;
  /** Whether the answer can be given yet (what it needs is filled in). */
  ready?: boolean;
  onConfirm: () => Promise<unknown>;
  onCancel: () => void;
  /** Anything to fill in first, under the text (a reason). */
  children?: ReactNode;
}) {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  // The first field has the focus once the dialog is open. (A field's own autoFocus comes
  // too early: React gives it while the dialog is still shut, and opening it then gives the
  // focus to its first button, the header's Close. Effects run inside out, so the Dialog's,
  // which opens it, has run by now.)
  const fields = useRef<HTMLDivElement>(null);
  useEffect(() => {
    fields.current?.querySelector<HTMLElement>("input:not([type=checkbox]):not([type=radio]), textarea, select")?.focus();
  }, []);
  const confirm = () => {
    if (busy || !ready) return;
    setBusy(true);
    setProblem(undefined);
    onConfirm().catch((e) => {
      setProblem(e instanceof Error ? e.message : String(e));
      setBusy(false);
    });
  };
  return (
    <Dialog title={title} onClose={onCancel} role="alertdialog">
      {/* (Not a form: the dialog may stand inside one, as the devices' question does.) */}
      <div
        ref={fields}
        className="stack"
        onKeyDown={(e) => {
          const field = e.target;
          if (e.key !== "Enter" || !(field instanceof HTMLInputElement) || field.type === "checkbox" || field.type === "radio") return;
          e.preventDefault();
          confirm();
        }}
      >
        {text && <p>{text}</p>}
        {children}
        {problem && <ErrorText text={problem} assertive />}
        <span className="dialog-actions">
          <Button kind="text" onClick={onCancel}>
            {t("Cancel")}
          </Button>
          <Button kind="text" danger={danger} disabled={busy || !ready} onClick={confirm}>
            {busy && busyAction ? busyAction : action}
          </Button>
        </span>
      </div>
    </Dialog>
  );
}
