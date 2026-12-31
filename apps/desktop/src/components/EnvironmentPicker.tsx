import { Pencil, Plus, ShieldAlert } from "lucide-react";
import { type CSSProperties, useEffect, useRef, useState } from "react";
import {
  BUILT_IN_ENVIRONMENTS,
  envColor,
  environmentNameProblem,
  envName,
  isCustom,
  MAX_ENVIRONMENT_NAME,
} from "../lib/environment";
import type { CustomEnvironment, Environment } from "../types";
import { Found, IconButton } from "./ui";

const SWATCHES = [
  ["#4fcfc0", "Teal"],
  ["#6aa8f0", "Blue"],
  ["#b29af5", "Violet"],
  ["#ef86c0", "Pink"],
  ["#f07a72", "Red"],
  ["#e8b04f", "Amber"],
  ["#6fd08f", "Green"],
  ["#9aa7b8", "Grey"],
] as const;

/** The badge for an environment, the same everywhere it shows up. */
export function EnvPill({
  env,
  withIcon,
  query = "",
}: {
  env: Environment;
  withIcon?: boolean;
  query?: string;
}) {
  const name = envName(env);
  if (!name) return null;
  const color = envColor(env);
  return (
    <span
      className={`env-pill ${isCustom(env) ? "env-custom" : `env-${env}`}`}
      style={color ? ({ "--env-own": color } as CSSProperties) : undefined}
    >
      {withIcon && <ShieldAlert size={11} aria-hidden="true" />}
      <Found text={name} query={query} />
    </span>
  );
}

interface Props {
  value: Environment;
  /** Custom environments other hosts already use. */
  existing: CustomEnvironment[];
  onChange: (env: Environment) => void;
}

export function EnvironmentPicker({ value, existing, onChange }: Props) {
  const [draft, setDraft] = useState<CustomEnvironment | null>(null);
  const [error, setError] = useState<string | null>(null);
  const options = useRef<HTMLDivElement>(null);
  /** The editor is gone with the button that closed it, so the focus goes to what it was about. */
  const [closed, setClosed] = useState<"added" | "cancelled" | null>(null);
  useEffect(() => {
    if (!closed) return;
    const to = closed === "added" ? "[aria-checked=true]" : ".env-add";
    options.current?.querySelector<HTMLElement>(to)?.focus();
    setClosed(null);
  }, [closed]);

  const custom = [...existing];
  if (isCustom(value)) {
    const at = custom.findIndex((e) => e.name === value.name);
    if (at < 0) custom.push(value);
    else custom[at] = value;
  }
  const same = (e: Environment) => envName(e) === envName(value) && isCustom(e) === isCustom(value);
  const editing = draft !== null && custom.some((e) => e.name === draft.name);

  function commit() {
    if (!draft) return;
    const problem = environmentNameProblem(draft.name);
    setError(problem);
    if (problem) return;
    onChange({ ...draft, name: draft.name.trim() });
    setDraft(null);
    setClosed("added");
  }

  return (
    <div className="env-picker">
      <div ref={options} className="env-options" role="radiogroup" aria-labelledby="env-label">
        {[...BUILT_IN_ENVIRONMENTS, ...custom].map((e) => (
          // biome-ignore lint/a11y/useSemanticElements: styled radio, same as Segmented
          <button
            key={isCustom(e) ? `c:${e.name}` : e}
            type="button"
            role="radio"
            aria-checked={same(e)}
            className={`env-option ${isCustom(e) ? "env-custom" : `env-${e}`}${same(e) ? " is-on" : ""}`}
            style={isCustom(e) ? ({ "--env-own": envColor(e) } as CSSProperties) : undefined}
            onClick={() => onChange(e)}
          >
            <span className="env-swatch" aria-hidden="true" />
            {envName(e) || "None"}
          </button>
        ))}
        <button
          type="button"
          className="env-option env-add"
          onClick={() => {
            setError(null);
            setDraft({ name: "", color: SWATCHES[0][0], protected: false });
          }}
        >
          <Plus size={13} aria-hidden="true" /> New environment
        </button>
        {isCustom(value) && !draft && (
          <IconButton label={`Edit ${value.name}`} onClick={() => setDraft(value)}>
            <Pencil size={14} />
          </IconButton>
        )}
      </div>
      {draft && (
        <div className="env-editor">
          <label className="field">
            <span>Environment name</span>
            <input
              value={draft.name}
              maxLength={MAX_ENVIRONMENT_NAME}
              placeholder="homelab"
              readOnly={editing}
              // biome-ignore lint/a11y/noAutofocus: opened by an explicit click, to type a name
              autoFocus={!editing}
              onChange={(e) => setDraft({ ...draft, name: e.target.value })}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  commit();
                }
              }}
            />
          </label>
          <div className="env-colors">
            {SWATCHES.map(([c, name]) => (
              <button
                key={c}
                type="button"
                className={`swatch${draft.color === c ? " is-on" : ""}`}
                style={{ background: c }}
                aria-label={name}
                title={name}
                aria-pressed={draft.color === c}
                onClick={() => setDraft({ ...draft, color: c })}
              />
            ))}
            <input
              type="color"
              aria-label="Any colour"
              value={draft.color}
              onChange={(e) => setDraft({ ...draft, color: e.target.value })}
            />
          </div>
          <label className="check">
            <input
              type="checkbox"
              checked={draft.protected}
              onChange={(e) => setDraft({ ...draft, protected: e.target.checked })}
            />
            <span>
              Treat like production{" "}
              <span className="muted">(paste and broadcast warnings, watermark)</span>
            </span>
          </label>
          {error && (
            <p className="field-error" role="alert">
              {error}
            </p>
          )}
          <div className="row">
            <button type="button" className="btn btn-sm btn-primary" onClick={commit}>
              {editing ? "Update" : "Add"} environment
            </button>
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => {
                setDraft(null);
                setClosed("cancelled");
              }}
            >
              Cancel
            </button>
            {editing && <span className="muted small">Applies to every host that uses it.</span>}
          </div>
        </div>
      )}
    </div>
  );
}
