import { Check, KeyRound, Pencil, RotateCcw, TriangleAlert, X } from "lucide-react";
import { motion } from "motion/react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { connectAdvice, worthAnotherAddress } from "../lib/connectAdvice";
import { modalHasFocus } from "../lib/modal";
import { GLIDE, landTile } from "../lib/motion";
import { type Break, whyBroken } from "../lib/trip";
import type { HostSummary } from "../types";
import { Route, type Stop } from "./Route";
import { Spinner } from "./ui";

type AttemptState = "connecting" | "hostkey" | "failed";

/** A connection that has been started but has no session yet. */
export interface ConnectAttempt {
  /** The tab it will get. */
  tabId: string;
  id: string;
  title: string;
  address: string;
  host?: HostSummary;
  /** The jump hosts, in order. */
  via: Stop[];
  quickTarget?: string;
  startedAt: number;
  state: AttemptState;
  error?: string;
  /** So many stops of the way have answered. */
  answered?: number;
  /** For one that failed. */
  broken?: Break;
}

function useElapsed(since: number, running: boolean): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!running) return;
    const t = window.setInterval(() => setNow(Date.now()), 100);
    return () => window.clearInterval(t);
  }, [running]);
  return Math.max(0, now - since);
}

function formatMs(ms: number): string {
  return ms < 1000 ? `${Math.round(ms)} ms` : `${(ms / 1000).toFixed(1)} s`;
}

interface Props {
  attempt: ConnectAttempt;
  /** A password or code prompt is open for this connection. */
  awaitingSignIn?: boolean;
  onRetry: (a: ConnectAttempt) => void;
  onEdit?: (h: HostSummary) => void;
  /** Use another address of this server from now on, and connect. */
  onOther?: (h: HostSummary, address: string) => void;
  /** Stops it if it is still running. */
  onDismiss: (a: ConnectAttempt) => void;
}

/**
 * What the user sees between clicking a host and getting a shell: the route
 * the connection takes, what is happening now, and how long it has taken.
 * Every step shown is real; core-ssh does key exchange, host-key verification
 * and authentication in one call, so they are one step here.
 */
export function ConnectTimeline({
  attempt,
  awaitingSignIn = false,
  onRetry,
  onEdit,
  onOther,
  onDismiss,
}: Props) {
  const running = attempt.state === "connecting";
  const elapsed = useElapsed(attempt.startedAt, running);
  const failed = attempt.state === "failed";
  const tile = useRef<HTMLSpanElement>(null);
  const card = useRef<HTMLElement>(null);
  // It covers the terminals. What is typed now must not reach one of them, nor press Cancel.
  useEffect(() => {
    if (!modalHasFocus()) card.current?.focus();
  }, []);
  useLayoutEffect(() => {
    landTile(tile.current, attempt.id);
  }, [attempt.id]);

  return (
    <section
      ref={card}
      tabIndex={-1}
      className={`connect connect-${attempt.state}`}
      aria-label={`Connecting to ${attempt.title}`}
      aria-busy={running}
    >
      <div className="connect-card">
        <Route
          stops={[...attempt.via, { label: attempt.title, host: attempt.host }]}
          state={running ? "live" : failed ? "failed" : "idle"}
          tile={tile}
          answered={attempt.answered}
          broken={attempt.broken}
        />

        <div className="connect-head">
          <h2>{attempt.title}</h2>
          <p className="connect-addr">{attempt.address}</p>
        </div>

        <ol className="connect-steps">
          <Step
            state={
              awaitingSignIn
                ? "wait"
                : running
                  ? "active"
                  : failed
                    ? "failed"
                    : attempt.state === "hostkey"
                      ? "wait"
                      : "done"
            }
            label={
              attempt.state === "hostkey"
                ? "Waiting for you to verify the server's host key"
                : awaitingSignIn
                  ? "Waiting for you to sign in"
                  : failed
                    ? "Couldn't connect"
                    : attempt.via.length
                      ? `Reaching the server through ${attempt.via.map((v) => v.label).join(" → ")}`
                      : "Reaching the server"
            }
            detail={failed ? undefined : "Key exchange, host-key check and sign-in"}
            time={running ? formatMs(elapsed) : undefined}
          />
          <Step state={failed ? "skipped" : "pending"} label="Opening a shell" />
        </ol>

        {failed && attempt.error && (
          <div className="connect-why" role="alert">
            {attempt.broken && attempt.via.length > 0 && (
              <p className="connect-where">
                {whyBroken([...attempt.via.map((v) => v.label), attempt.title], attempt.broken)}
              </p>
            )}
            <p>{connectAdvice(attempt.error)}</p>
            <code>{attempt.error}</code>
          </div>
        )}
        {failed && (
          <motion.div
            className="connect-actions"
            initial={{ opacity: 0, y: 6 }}
            animate={{ opacity: 1, y: 0 }}
          >
            <button type="button" className="btn btn-primary" onClick={() => onRetry(attempt)}>
              <RotateCcw size={15} aria-hidden="true" /> Try again
            </button>
            {onOther &&
              attempt.host &&
              attempt.error &&
              worthAnotherAddress(attempt.error) &&
              (attempt.host.otherAddresses ?? []).map((a) => (
                <button
                  key={a}
                  type="button"
                  className="btn"
                  onClick={() => onOther(attempt.host as HostSummary, a)}
                >
                  Try {a}
                </button>
              ))}
            {attempt.host && onEdit && (
              <button
                type="button"
                className="btn"
                onClick={() => onEdit(attempt.host as HostSummary)}
              >
                <Pencil size={15} aria-hidden="true" /> Edit host
              </button>
            )}
            <button type="button" className="btn btn-ghost" onClick={() => onDismiss(attempt)}>
              <X size={15} aria-hidden="true" /> Close
            </button>
          </motion.div>
        )}
        {running && (
          <div className="connect-actions">
            <button type="button" className="btn" onClick={() => onDismiss(attempt)}>
              Cancel
            </button>
          </div>
        )}
      </div>
    </section>
  );
}

type StepState = "done" | "active" | "wait" | "failed" | "pending" | "skipped";

function Step({
  state,
  label,
  detail,
  time,
}: {
  state: StepState;
  label: string;
  detail?: string;
  time?: string;
}) {
  return (
    <li className={`step step-${state}`}>
      <span className="step-mark" aria-hidden="true">
        {state === "done" ? (
          <Check size={13} strokeWidth={2.5} />
        ) : state === "active" ? (
          <Spinner size={13} />
        ) : state === "failed" ? (
          <TriangleAlert size={13} />
        ) : state === "wait" ? (
          <KeyRound size={13} />
        ) : null}
      </span>
      <span className="step-text">
        <span className="step-label">{label}</span>
        {detail && <span className="step-detail">{detail}</span>}
      </span>
      {time && <span className="step-time">{time}</span>}
    </li>
  );
}

interface ReceiptProps {
  startedAt?: number;
  connectedAt?: number;
  shellReadyAt?: number | null;
}

/**
 * Small post-connect receipt in the pane corner: how long sign-in and the
 * first output took. Fades out on its own.
 */
export function ConnectReceipt({ startedAt, connectedAt, shellReadyAt }: ReceiptProps) {
  const [gone, setGone] = useState(false);
  useEffect(() => {
    // Hide shortly after the shell talks, or after 6 s if it stays quiet.
    const t = window.setTimeout(() => setGone(true), shellReadyAt ? 1800 : 6000);
    return () => window.clearTimeout(t);
  }, [shellReadyAt]);
  if (!startedAt || !connectedAt || gone) return null;
  return (
    <motion.div
      className="connect-receipt"
      role="status"
      initial={{ opacity: 0, y: -6, scale: 0.98 }}
      animate={{ opacity: 1, y: 0, scale: 1 }}
      exit={{ opacity: 0 }}
      transition={GLIDE}
    >
      <span className="receipt-row">
        <Check size={12} aria-hidden="true" /> Signed in <b>{formatMs(connectedAt - startedAt)}</b>
      </span>
      <span className="receipt-row">
        {shellReadyAt ? (
          <>
            <Check size={12} aria-hidden="true" /> Shell ready{" "}
            <b>{formatMs(shellReadyAt - startedAt)}</b>
          </>
        ) : (
          <>
            <Spinner size={11} /> Waiting for the shell
          </>
        )}
      </span>
    </motion.div>
  );
}
