import { type InputHTMLAttributes, useId, useState } from "react";
import type { BackendClient, WantedPath } from "../api/client";
import { errorText } from "./ui";

interface Props extends Omit<InputHTMLAttributes<HTMLInputElement>, "onChange" | "value"> {
  client: BackendClient;
  what: WantedPath;
  label: string;
  /** Without text above the field. Its name is still read aloud. */
  quiet?: boolean;
  value: string;
  onChange: (path: string) => void;
}

/** A path to type, or to choose in the system's own window. */
export function PathField({ client, what, label, quiet, value, onChange, ...rest }: Props) {
  const id = useId();
  const [problem, setProblem] = useState<string | null>(null);

  async function choose() {
    setProblem(null);
    try {
      const path = await client.choosePath?.(what);
      if (path) onChange(path);
    } catch (err) {
      setProblem(errorText(err));
    }
  }

  return (
    <div className="field path-field">
      {!quiet && <label htmlFor={id}>{label}</label>}
      <div className="field-row">
        <input
          {...rest}
          id={id}
          aria-invalid={problem ? true : undefined}
          aria-describedby={problem ? `${id}-problem` : undefined}
          aria-label={quiet ? label : undefined}
          spellCheck={false}
          autoCapitalize="off"
          autoComplete="off"
          value={value}
          onChange={(e) => onChange(e.target.value)}
        />
        {client.choosePath && (
          <button
            type="button"
            className="btn"
            aria-label={`Choose… ${label}`}
            onClick={() => void choose()}
          >
            Choose…
          </button>
        )}
      </div>
      {problem && (
        <span id={`${id}-problem`} className="field-error" role="alert">
          {problem}
        </span>
      )}
    </div>
  );
}
