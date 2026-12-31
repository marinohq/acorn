// Choosing a master password and keeping a recovery key: at first start, and later in Vault & sync.
import { Check, Copy, Eye, EyeOff } from "lucide-react";
import { Fragment, type RefObject, useEffect, useId, useRef, useState } from "react";
import { refuse } from "../lib/motion";

export const MIN_PASSWORD = 8;

/** Rough strength estimate for feedback only; the vault's KDF does the real work. */
function passwordStrength(pw: string): { score: 0 | 1 | 2 | 3 | 4; label: string } {
  if (!pw) return { score: 0, label: "" };
  let s = 0;
  if (pw.length >= 8) s++;
  if (pw.length >= 14) s++;
  if (pw.length >= 24) s++;
  if (/[a-z]/.test(pw) && /[A-Z]/.test(pw)) s++;
  if (/\d/.test(pw) || /[^\w\s]/.test(pw) || /\s/.test(pw)) s++;
  if (pw.length < 8) s = Math.min(s, 1);
  const score = Math.min(4, s) as 0 | 1 | 2 | 3 | 4;
  return { score, label: ["Too short", "Weak", "Fair", "Good", "Strong"][score] ?? "" };
}

/** What is wrong with a new password, or null. */
export function passwordProblem(
  password: string,
  confirm: string,
  what = "Master password",
): string | null {
  if (password.length < MIN_PASSWORD) return `${what} must be at least ${MIN_PASSWORD} characters.`;
  if (password !== confirm)
    return what === "Master password"
      ? "Passwords do not match."
      : `${what} is not the same twice.`;
  return null;
}

export function PasswordField({
  label,
  value,
  onChange,
  autoComplete,
  autoFocus,
  inputRef,
  reveal,
  onReveal,
  describedBy,
  invalid,
}: {
  label: string;
  value: string;
  onChange: (v: string) => void;
  autoComplete: "new-password" | "current-password";
  autoFocus?: boolean;
  inputRef?: RefObject<HTMLInputElement | null>;
  reveal: boolean;
  /** Without it, the field follows the one that has the eye. */
  onReveal?: () => void;
  /** The id of what is said about this field. */
  describedBy?: string;
  invalid?: boolean;
}) {
  return (
    <label className="field">
      <span>{label}</span>
      <span className="input-affix">
        <input
          ref={inputRef}
          type={reveal ? "text" : "password"}
          value={value}
          onChange={(e) => onChange(e.target.value)}
          required
          // biome-ignore lint/a11y/noAutofocus: the first field of a dialog or of onboarding
          autoFocus={autoFocus}
          autoComplete={autoComplete}
          aria-describedby={describedBy}
          aria-invalid={invalid || undefined}
        />
        {onReveal && (
          <button
            type="button"
            className="icon-btn"
            aria-label={reveal ? "Hide password" : "Show password"}
            onClick={onReveal}
          >
            {reveal ? <EyeOff size={15} /> : <Eye size={15} />}
          </button>
        )}
      </span>
    </label>
  );
}

/** A new master password, twice. */
export function NewPassword({
  label,
  confirmLabel,
  password,
  confirm,
  onPassword,
  onConfirm,
  autoFocus,
  problem,
}: {
  label: string;
  confirmLabel: string;
  password: string;
  confirm: string;
  onPassword: (v: string) => void;
  onConfirm: (v: string) => void;
  autoFocus?: boolean;
  /** Why the form was refused (`passwordProblem`). A new object for every try. */
  problem?: { text: string } | null;
}) {
  const [reveal, setReveal] = useState(false);
  const strength = passwordStrength(password);
  // Not while it is still being typed: it can only differ then.
  const differs = confirm.length >= password.length && confirm !== "" && confirm !== password;
  const first = useRef<HTMLInputElement>(null);
  const second = useRef<HTMLInputElement>(null);
  const noteId = useId();
  const shortId = useId();
  const short = password.length < MIN_PASSWORD;
  // biome-ignore lint/correctness/useExhaustiveDependencies: once for every refusal
  useEffect(() => {
    const field = short ? first.current : second.current;
    if (!problem) return;
    field?.focus();
    refuse(field?.parentElement ?? null);
  }, [problem]);
  return (
    <>
      <PasswordField
        label={label}
        value={password}
        onChange={onPassword}
        autoComplete="new-password"
        autoFocus={autoFocus}
        inputRef={first}
        invalid={Boolean(problem) && short}
        describedBy={problem && short ? shortId : undefined}
        reveal={reveal}
        onReveal={() => setReveal((v) => !v)}
      />
      {password && (
        <div className={`strength s-${strength.score}`} aria-live="polite">
          <span className="strength-bar" aria-hidden="true">
            <span />
            <span />
            <span />
            <span />
          </span>
          {problem && short ? (
            <span id={shortId} className="small text-danger" role="alert">
              {problem.text}
            </span>
          ) : (
            <span className="small">
              {strength.label}. A passphrase of 4+ random words works well.
            </span>
          )}
        </div>
      )}
      <PasswordField
        label={confirmLabel}
        value={confirm}
        onChange={onConfirm}
        autoComplete="new-password"
        inputRef={second}
        invalid={differs || (Boolean(problem) && !short)}
        describedBy={noteId}
        reveal={reveal}
      />
      <p id={noteId} className="small text-danger field-note" aria-live="polite">
        {problem && !short ? (
          <span role="alert">{problem.text}</span>
        ) : (
          differs && "This isn't the same password."
        )}
      </p>
    </>
  );
}

/** The recovery key, which is never shown again, and the promise to keep it. */
export function RecoveryKey({
  value,
  saved,
  onSaved,
}: {
  value: string;
  saved: boolean;
  onSaved: (saved: boolean) => void;
}) {
  const [copied, setCopied] = useState(false);
  return (
    <>
      <div className="recovery">
        <code data-testid="recovery-key">
          {/* A long key goes on in the next line after a dash, never inside a group. */}
          {(value.match(/[^-]+-?/g) ?? []).map((group, i) => (
            <Fragment key={i}>
              {i > 0 && <wbr />}
              {group}
            </Fragment>
          ))}
        </code>
        <button
          type="button"
          className="btn btn-sm"
          onClick={async () => {
            try {
              await navigator.clipboard?.writeText(value);
              setCopied(true);
            } catch {
              setCopied(false);
            }
          }}
        >
          {copied ? (
            <Check size={14} className="ic-check-morph" aria-hidden="true" />
          ) : (
            <Copy size={14} aria-hidden="true" />
          )}{" "}
          {copied ? "Copied" : "Copy"}
        </button>
      </div>
      <label className="check">
        <input type="checkbox" checked={saved} onChange={(e) => onSaved(e.target.checked)} />
        <span>I have saved this recovery key in a safe place</span>
      </label>
    </>
  );
}
