import { useRef, useState } from "react";
import type { BackendClient } from "../api/client";
import type { Environment } from "../types";
import { EnvPill } from "./EnvironmentPicker";
import { errorText, Modal, Spinner } from "./ui";

export interface RunSession {
  sessionId: string;
  title: string;
  environment?: Environment;
}

interface Answer {
  text: string;
  failed: boolean;
}

export interface AnswerGroup extends Answer {
  servers: string[];
}

/** Servers that said the same share a group. The biggest comes first, so the odd one shows. */
export function groupAnswers(
  answers: ReadonlyArray<readonly [server: string, answer: Answer]>,
): AnswerGroup[] {
  const groups = new Map<string, AnswerGroup>();
  for (const [server, a] of answers) {
    const key = `${a.failed} ${a.text}`;
    const group = groups.get(key);
    if (group) group.servers.push(server);
    else groups.set(key, { ...a, servers: [server] });
  }
  return [...groups.values()].sort((a, b) => b.servers.length - a.servers.length);
}

interface Props {
  client: BackendClient;
  title: string;
  command: string;
  sessions: RunSession[];
  onClose: () => void;
}

/** Run one command on several connected servers and compare what they say. */
export function RunManyDialog({ client, title, command, sessions, onClose }: Props) {
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  const [answers, setAnswers] = useState<Array<[string, Answer]>>([]);
  const [waiting, setWaiting] = useState(0);
  const run = useRef(0);

  async function start() {
    const mine = ++run.current;
    const targets = sessions.filter((s) => chosen.has(s.sessionId));
    setAnswers([]);
    setWaiting(targets.length);
    await Promise.all(
      targets.map(async (s) => {
        let answer: Answer;
        try {
          const r = await client.runCommand?.(s.sessionId, command);
          const text = [r?.output, r?.errors]
            .map((t) => t?.trimEnd())
            .filter(Boolean)
            .join("\n");
          const failed = r?.status !== 0;
          answer = {
            text: text || (failed ? `Ended with status ${r?.status ?? "?"}` : ""),
            failed,
          };
        } catch (err) {
          answer = { text: errorText(err), failed: true };
        }
        if (mine !== run.current) return;
        setAnswers((a) => [...a, [s.title, answer]]);
        setWaiting((n) => n - 1);
      }),
    );
  }

  const groups = groupAnswers(answers);
  const all = chosen.size === sessions.length;
  return (
    <Modal
      title={title}
      onClose={onClose}
      footer={
        <>
          <button type="button" className="btn" onClick={onClose}>
            Close
          </button>
          <button
            type="button"
            className="btn btn-primary"
            disabled={waiting > 0 || chosen.size === 0}
            onClick={() => void start()}
          >
            {waiting > 0 && <Spinner />} Run on{" "}
            {chosen.size === 1 ? "1 server" : `${chosen.size} servers`}
          </button>
        </>
      }
    >
      <div className="form-stack">
        <pre className="command-view">{command}</pre>
        <ul className="device-list" aria-label="Connected servers">
          <li>
            <label className="check">
              <input
                type="checkbox"
                checked={all}
                disabled={waiting > 0}
                onChange={() =>
                  setChosen(all ? new Set() : new Set(sessions.map((s) => s.sessionId)))
                }
              />
              <span className="muted">All connected servers</span>
            </label>
          </li>
          {sessions.map((s) => (
            <li key={s.sessionId}>
              <label className="check">
                <input
                  type="checkbox"
                  checked={chosen.has(s.sessionId)}
                  disabled={waiting > 0}
                  onChange={() => {
                    const next = new Set(chosen);
                    if (!next.delete(s.sessionId)) next.add(s.sessionId);
                    setChosen(next);
                  }}
                />
                <span>
                  {s.title} {s.environment && <EnvPill env={s.environment} />}
                </span>
              </label>
            </li>
          ))}
        </ul>
        <div className="answers" aria-live="polite">
          {groups.map((g) => (
            <section
              key={`${g.failed} ${g.text}`}
              className={`answer${g.failed ? " is-failed" : ""}`}
              aria-label={g.servers.join(", ")}
            >
              <header>
                <strong>{g.servers.join(", ")}</strong>
                <span className="muted small">
                  {g.failed ? "failed" : g.servers.length > 1 ? "same answer" : ""}
                </span>
              </header>
              <pre>{g.text || "(nothing printed)"}</pre>
            </section>
          ))}
        </div>
      </div>
    </Modal>
  );
}
