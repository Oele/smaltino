import { t } from "./i18n";
import { type ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";
import { Button } from "./Button";
import { IconButton } from "./Icon";
import { ErrorText, errorWords } from "./ErrorText";

/**
 * A modal dialog on the browser's own <dialog>, so focus and Escape behave as expected. A
 * field in it that has `autoFocus` (TextInput and SearchField mark theirs `data-autofocus`)
 * has the focus once it is open, so that what is typed goes there without a click on it
 * first; without one, the browser gives the focus to the first button, the header's Close.
 */
export function Dialog({
  title,
  name = title,
  className,
  onClose,
  back,
  page,
  busy = false,
  role,
  children,
}: {
  title: string;
  /** What the dialog as a whole is called to a screen reader, where its title changes with its page. */
  name?: string;
  className?: string;
  onClose: () => void;
  /** On a page behind another: the way back to that, before the title. Escape goes there too. */
  back?: { label: string; onClick: () => void };
  /**
   * Of a dialog with pages or steps: which one shows. On another one the focus goes to its
   * title, from what was pressed on the page before, which is gone; a screen reader says it.
   */
  page?: string;
  /** While a write is in flight that cannot be cancelled, keep its progress visible. */
  busy?: boolean;
  /** `alertdialog` for a question that wants an answer before anything else. */
  role?: "alertdialog";
  children: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = ref.current;
    if (!dialog || dialog.open) return;
    dialog.showModal();
    // (A field's own autoFocus comes too early: React gives it while the dialog is still shut,
    // where nothing can have the focus, and opening it then gives the focus to Close. Effects
    // run inside out: what is in the dialog is there by now. A field that comes later, in a
    // dialog that is open, has it from React itself.)
    dialog.querySelector<HTMLElement>("[data-autofocus]")?.focus();
  }, []);
  // Closed before it is taken out of the page, as Escape does: the focus goes back to where it
  // was opened from. (Taken out while open the focus is lost, and Chromium may show nothing
  // under a pointer that stays on the message, or the row, that it was opened from.)
  useLayoutEffect(() => {
    const dialog = ref.current;
    return () => dialog?.close();
  }, []);
  const heading = useRef<HTMLHeadingElement>(null);
  const shown = useRef(page);
  useEffect(() => {
    if (shown.current === page) return;
    shown.current = page;
    ref.current?.scrollTo(0, 0);
    heading.current?.focus();
  }, [page]);
  return (
    <dialog
      ref={ref}
      role={role}
      className={className}
      aria-label={name}
      onCancel={(event) => {
        // (Only its own, as below.)
        if (event.target !== ref.current) return;
        if (busy || back) event.preventDefault();
        if (!busy) back?.onClick();
      }}
      // Only its own closing: that of a dialog opened from within it (a picture by itself)
      // passes by here as well.
      onClose={(event) => {
        if (!busy && event.target === ref.current && !ref.current.open) onClose();
      }}
      onClick={(event) => {
        // A click on the backdrop lands on the dialog element itself. (Not the second of a double
        // one: a dialog that got lower at the first has the backdrop where its button was.)
        if (!busy && event.target === ref.current && event.detail < 2) onClose();
      }}
    >
      <div className="dialog-body">
        <header>
          {back && <IconButton icon="back" label={back.label} className="dialog-back" onClick={back.onClick} disabled={busy} />}
          <h2 ref={heading} tabIndex={page === undefined ? undefined : -1}>{title}</h2>
          <IconButton icon="close" label={t("Close")} onClick={onClose} disabled={busy} />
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
  lockWhileBusy = false,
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
  /** Whether the question stays, and cannot be left, until what was asked for is answered. */
  lockWhileBusy?: boolean;
  onConfirm: () => Promise<unknown>;
  onCancel: () => void;
  /** Anything to fill in first, under the text (a reason). */
  children?: ReactNode;
}) {
  const [busy, setBusy] = useState(false);
  // (Known at once: a second click can come before the button that is off is drawn.)
  const confirming = useRef(false);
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
    if (confirming.current || !ready) return;
    confirming.current = true;
    setBusy(true);
    setProblem(undefined);
    onConfirm().catch((e) => {
      setProblem(errorWords(e));
      confirming.current = false;
      setBusy(false);
    });
  };
  return (
    <Dialog title={title} onClose={onCancel} role="alertdialog" busy={lockWhileBusy && busy}>
      {/* (Not a form: the dialog may stand inside one, as the devices' question does.) */}
      <div
        ref={fields}
        className="stack"
        onKeyDown={(e) => {
          const field = e.target;
          if (e.key !== "Enter" || !(field instanceof HTMLInputElement) || field.type === "checkbox" || field.type === "radio") return;
          // Enter may still be the input method's, to take a word it offers. (Some have ended
          // the composing by then and say so with 229 alone.)
          if (e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229) return;
          e.preventDefault();
          confirm();
        }}
      >
        {text && <p>{text}</p>}
        {children}
        {problem && <ErrorText text={problem} assertive />}
        <span className="dialog-actions">
          <Button kind="text" onClick={onCancel} disabled={lockWhileBusy && busy}>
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
