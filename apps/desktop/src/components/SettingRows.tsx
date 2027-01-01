// Settings read as rows: what it is on the left, the control on the right.
import { type ReactNode, useId } from "react";
import { Segmented } from "./ui";

export function SettingGroup({
  title,
  note,
  action,
  children,
}: {
  title: string;
  note?: ReactNode;
  action?: ReactNode;
  children: ReactNode;
}) {
  const id = useId();
  return (
    <section className="set-group" aria-labelledby={id}>
      <header>
        <h2 id={id}>{title}</h2>
        {action}
        {note && <p className="muted small">{note}</p>}
      </header>
      {children}
    </section>
  );
}

export function SettingRow({
  label,
  note,
  wide,
  id,
  children,
}: {
  label: string;
  /** For the command palette to find it. */
  id?: string;
  note?: ReactNode;
  /** The control goes below, over the full width. */
  wide?: boolean;
  children: ReactNode;
}) {
  return (
    <div id={id} className={`set-row${wide ? " is-wide" : ""}`}>
      <Text label={label} note={note} />
      <div className="set-control">{children}</div>
    </div>
  );
}

const Text = ({ label, note }: { label: string; note?: ReactNode }) => (
  <span className="set-text">
    <span>{label}</span>
    {note && <span className="muted small">{note}</span>}
  </span>
);

export function SwitchRow({
  label,
  note,
  checked,
  onChange,
  id,
}: {
  label: string;
  id?: string;
  note?: ReactNode;
  checked: boolean;
  onChange: (on: boolean) => void;
}) {
  return (
    <label id={id} className="set-row is-switch">
      <Text label={label} note={note} />
      <span className="switch">
        <input
          type="checkbox"
          role="switch"
          aria-checked={checked}
          checked={checked}
          onChange={(e) => onChange(e.target.checked)}
        />
        <span className="switch-track" aria-hidden="true" />
      </span>
    </label>
  );
}

export function SliderRow({
  label,
  note,
  value,
  min,
  max,
  step = 1,
  show,
  onChange,
}: {
  label: string;
  note?: ReactNode;
  value: number;
  min: number;
  max: number;
  step?: number;
  /** The value as people say it, like "14 px". */
  show: (value: number) => string;
  onChange: (value: number) => void;
}) {
  return (
    <label className="set-row">
      <Text label={label} note={note} />
      <span className="set-control set-slider">
        <input
          type="range"
          min={min}
          max={max}
          step={step}
          value={value}
          aria-valuetext={show(value)}
          style={{ "--at": `${((value - min) / (max - min)) * 100}%` } as React.CSSProperties}
          onChange={(e) => onChange(Number(e.target.value))}
        />
        <output aria-hidden="true">{show(value)}</output>
      </span>
    </label>
  );
}

export function ChoiceRow<T extends string>({
  label,
  note,
  value,
  options,
  onChange,
}: {
  label: string;
  note?: ReactNode;
  value: T;
  options: Array<{ value: T; label: string }>;
  onChange: (v: T) => void;
}) {
  return (
    <SettingRow label={label} note={note}>
      <Segmented<T> label={label} value={value} options={options} onChange={onChange} />
    </SettingRow>
  );
}
