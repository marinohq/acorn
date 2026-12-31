import { SendHorizontal, X } from "lucide-react";
import { useRef, useState } from "react";
import { danger } from "../lib/danger";
import { Form } from "./Form";
import { Select } from "./Select";
import { ConfirmDialog, IconButton } from "./ui";

export interface ComposeTarget {
  sessionId: string;
  title: string;
  isProd: boolean;
}

export type ComposeScope = "one" | "panels" | "all";

interface Props {
  targets: Record<ComposeScope, ComposeTarget[]>;
  onSend: (sessionId: string, data: Uint8Array) => void;
  onClose: () => void;
}

/** What to ask before sending, or null. Only protected servers ask. */
export function composeWarning(text: string, targets: readonly ComposeTarget[]): string | null {
  const guarded = targets.filter((t) => t.isProd);
  if (guarded.length === 0) return null;
  const lines = text.trim().split("\n");
  const why = lines.map(danger).find(Boolean);
  if (!why && lines.length === 1 && targets.length === 1) return null;
  const where = guarded.map((t) => t.title).join(", ");
  return `${why ? `${why}. ` : ""}${lines.length === 1 ? "This command runs" : `These ${lines.length} lines run`} at once on production: ${where}.`;
}

/** Write a command in peace, over several lines if needed, then send it to one or many. */
export function ComposeBar({ targets, onSend, onClose }: Props) {
  const [text, setText] = useState("");
  const [scope, setScope] = useState<ComposeScope>("one");
  const [warning, setWarning] = useState<string | null>(null);
  const last = useRef("");
  const field = useRef<HTMLTextAreaElement>(null);
  // Panels may have been closed since it was chosen.
  const at = targets[scope].length > 0 ? scope : "one";
  const to = targets[at];

  function send() {
    const data = new TextEncoder().encode(`${text.trim().replace(/\n/g, "\r")}\r`);
    for (const t of to) onSend(t.sessionId, data);
    last.current = text;
    setText("");
    setWarning(null);
    field.current?.focus();
  }

  function submit() {
    if (!text.trim() || to.length === 0) return;
    const ask = composeWarning(text, to);
    if (ask) setWarning(ask);
    else send();
  }

  return (
    <Form
      className="compose-bar"
      aria-label="Compose a command"
      onSubmit={(e) => {
        e.preventDefault();
        submit();
      }}
    >
      <textarea
        ref={field}
        className="mono"
        aria-label="Command"
        placeholder="Write a command. Enter sends, Shift+Enter starts a new line."
        value={text}
        rows={Math.min(8, text.split("\n").length)}
        spellCheck={false}
        // biome-ignore lint/a11y/noAutofocus: opened to type into it
        autoFocus
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing) return;
          if (e.key === "Enter" && !e.shiftKey) {
            e.preventDefault();
            submit();
          } else if (e.key === "Escape") onClose();
          else if (e.key === "ArrowUp" && text === "" && last.current) {
            e.preventDefault();
            setText(last.current);
          }
        }}
      />
      <Select
        label="Send to"
        labelHidden
        value={at}
        onChange={(v) => setScope(v as ComposeScope)}
        options={[
          { value: "one", label: targets.one[0]?.title ?? "No terminal" },
          ...(targets.panels.length > 1
            ? [{ value: "panels", label: `${targets.panels.length} visible panels` }]
            : []),
          ...(targets.all.length > 1
            ? [{ value: "all", label: `All ${targets.all.length} sessions` }]
            : []),
        ]}
      />
      <button type="submit" className="btn btn-primary" disabled={!text.trim() || to.length === 0}>
        <SendHorizontal size={14} aria-hidden="true" /> Send
      </button>
      <IconButton label="Close compose bar" onClick={onClose}>
        <X size={15} />
      </IconButton>
      {warning && (
        <ConfirmDialog
          title="Send to production?"
          body={warning}
          confirmLabel="Send"
          onCancel={() => setWarning(null)}
          onConfirm={send}
        />
      )}
    </Form>
  );
}
