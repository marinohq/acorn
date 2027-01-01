import { useEffect, useId, useState } from "react";
import type { BackendClient } from "../api/client";
import { Select } from "./Select";
import { errorText } from "./ui";

const OTHER = "other";

/** Which agent signs in to hosts that have no credential of their own. */
export function AgentChoice({
  client,
  socket,
  onChange,
}: {
  client: BackendClient;
  socket: string;
  onChange: (socket: string) => void;
}) {
  const [found, setFound] = useState<{ name: string; path: string }[]>([]);
  const [typing, setTyping] = useState(false);
  const [text, setText] = useState(socket);
  const [error, setError] = useState<string | null>(null);
  const id = useId();
  useEffect(() => {
    void client
      .agentsFound?.()
      .then(setFound)
      .catch(() => {});
  }, [client]);
  const known = !socket || found.some((a) => a.path === socket);

  async function use(path: string) {
    setError(null);
    try {
      await client.chooseAgent?.(path);
      onChange(path);
    } catch (err) {
      setError(errorText(err));
    }
  }

  return (
    <section className="panel" aria-labelledby={id}>
      <h2 id={id} className="panel-title">
        Agent for signing in
      </h2>
      <p className="muted small">
        Hosts without a credential sign in with the keys of this agent. Your password manager may
        have one. The keys stay there.
      </p>
      <Select
        label="SSH agent"
        value={typing || !known ? OTHER : socket}
        onChange={(v) => {
          setTyping(v === OTHER);
          if (v !== OTHER) void use(v);
        }}
        options={[
          { value: "", label: "The system's agent" },
          ...found.map((a) => ({ value: a.path, label: a.name, note: a.path })),
          { value: OTHER, label: "Another socket" },
        ]}
      />
      {(typing || !known) && (
        <label className="field">
          <span>Path of the socket</span>
          <input
            className="mono"
            value={text}
            placeholder="~/.bitwarden-ssh-agent.sock"
            spellCheck={false}
            onChange={(e) => setText(e.target.value)}
            onBlur={() => text.trim() && void use(text.trim())}
            onKeyDown={(e) => {
              if (e.key === "Enter" && text.trim()) void use(text.trim());
            }}
          />
        </label>
      )}
      {error && (
        <div className="alert alert-error" role="alert">
          {error}
        </div>
      )}
    </section>
  );
}
