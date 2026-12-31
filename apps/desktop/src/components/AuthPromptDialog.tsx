import { KeyRound } from "lucide-react";
import { type FormEvent, useId, useRef, useState } from "react";
import type { AuthPrompt } from "../types";
import { Form } from "./Form";
import { Modal } from "./ui";

interface Props {
  prompt: AuthPrompt;
  /** `null` cancels the connection. */
  onRespond: (answers: string[] | null, save: boolean) => void;
}

/**
 * Asks for a password or one-time code while a connection is waiting. Mount it
 * with `key={prompt.promptId}` so every prompt starts empty. Answers are dropped
 * from React state on submit and never kept anywhere else in the webview.
 */
export function AuthPromptDialog({ prompt, onRespond }: Props) {
  const formId = useId();
  const firstRef = useRef<HTMLInputElement>(null);
  const [values, setValues] = useState(() => prompt.fields.map(() => ""));
  const [save, setSave] = useState(false);
  const port = prompt.port === 22 ? "" : `:${prompt.port}`;

  function submit(e: FormEvent) {
    e.preventDefault();
    const answers = values;
    setValues(prompt.fields.map(() => ""));
    onRespond(answers, prompt.canSave && save);
  }

  return (
    <Modal
      title={prompt.title || "Sign in"}
      icon={<KeyRound size={18} />}
      size="sm"
      description={
        <>
          {prompt.isJumpHost ? "Jump host " : ""}
          <strong>
            {prompt.username}@{prompt.hostname}
            {port}
          </strong>{" "}
          is asking you to sign in.
        </>
      }
      initialFocus={firstRef}
      onClose={() => onRespond(null, false)}
      footer={
        <>
          <button type="button" className="btn" onClick={() => onRespond(null, false)}>
            Cancel
          </button>
          <button type="submit" form={formId} className="btn btn-primary">
            Sign in
          </button>
        </>
      }
    >
      <Form id={formId} className="form-stack" onSubmit={submit}>
        {prompt.attempt > 1 && (
          <div className="alert alert-error" role="alert">
            The server didn't accept that. Try again.
          </div>
        )}
        {prompt.instructions && <p className="auth-instructions">{prompt.instructions}</p>}
        {prompt.fields.map((field, i) => (
          <label className="field" key={i}>
            <span>{field.label.replace(/[:\s]+$/, "") || "Response"}</span>
            <input
              ref={i === 0 ? firstRef : undefined}
              type={field.echo ? "text" : "password"}
              value={values[i]}
              autoComplete="off"
              autoCapitalize="off"
              spellCheck={false}
              onChange={(e) => {
                const next = e.target.value;
                setValues((prev) => prev.map((v, j) => (j === i ? next : v)));
              }}
            />
          </label>
        ))}
        {prompt.canSave && (
          <label className="check">
            <input type="checkbox" checked={save} onChange={(e) => setSave(e.target.checked)} />
            <span>Save the password in my vault</span>
          </label>
        )}
      </Form>
    </Modal>
  );
}
