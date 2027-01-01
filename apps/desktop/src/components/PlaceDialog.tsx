import { type FormEvent, useState } from "react";
import { devicesFor } from "../lib/network";
import type { HostSummary } from "../types";
import { Form } from "./Form";
import { Select } from "./Select";
import { ServerIcon } from "./ServerIcon";
import { errorText, Modal } from "./ui";

/** The two fields that say where a device stands. Also in the form of a host. */
export function PlaceFields({
  id,
  hosts,
  uplink,
  port,
  onUplink,
  onPort,
  form,
}: {
  /** Of the device itself, if it is saved. */
  id?: string;
  hosts: readonly HostSummary[];
  uplink: string;
  port: string;
  onUplink: (id: string) => void;
  onPort: (port: string) => void;
  form: string;
}) {
  const options = devicesFor(id, hosts).map((h) => ({
    value: h.id,
    label: h.label,
    note: h.hostname,
    icon: <ServerIcon host={h} size="sm" />,
  }));
  const gone = uplink && !options.some((o) => o.value === uplink);
  return (
    <div className="grid-2">
      <Select
        label="Plugged into"
        value={uplink}
        onChange={onUplink}
        options={[
          { value: "", label: "Nothing, or not known" },
          ...options,
          ...(gone
            ? [
                {
                  value: uplink,
                  label: hosts.find((h) => h.id === uplink)?.label ?? "A deleted device",
                },
              ]
            : []),
        ]}
      />
      <label className="field">
        <span>Port there</span>
        <input
          className="mono"
          value={port}
          form={form}
          placeholder="Gi1/0/3"
          maxLength={64}
          spellCheck={false}
          disabled={!uplink}
          onChange={(e) => onPort(e.target.value)}
        />
      </label>
    </div>
  );
}

/** Say what one device is plugged into, without its whole form. */
export function PlaceDialog({
  host,
  hosts,
  onSave,
  onClose,
}: {
  host: HostSummary;
  hosts: readonly HostSummary[];
  onSave: (host: HostSummary, uplink: string | null, port: string | null) => Promise<void>;
  onClose: () => void;
}) {
  const [uplink, setUplink] = useState(host.uplink ?? "");
  const [port, setPort] = useState(host.uplinkPort ?? "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function submit(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      await onSave(host, uplink || null, port.trim() || null);
      onClose();
    } catch (err) {
      setError(errorText(err));
      setBusy(false);
    }
  }

  return (
    <Modal
      title={`Where is ${host.label} plugged in?`}
      onClose={onClose}
      footer={
        <>
          <button type="button" className="btn" onClick={onClose}>
            Cancel
          </button>
          <button type="submit" form="place-form" className="btn btn-primary" disabled={busy}>
            Save
          </button>
        </>
      }
    >
      <Form id="place-form" className="form-stack" onSubmit={submit}>
        <PlaceFields
          id={host.id}
          hosts={hosts}
          uplink={uplink}
          port={port}
          onUplink={setUplink}
          onPort={setPort}
          form="place-form"
        />
        <p className="muted small">
          Only for the drawing. How Acorn connects to it stays the same.
        </p>
        {error && (
          <div className="alert alert-error" role="alert">
            {error}
          </div>
        )}
      </Form>
    </Modal>
  );
}
