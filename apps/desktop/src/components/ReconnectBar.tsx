import { RotateCcw, Unplug } from "lucide-react";
import { useEffect, useState } from "react";
import type { ReconnectState } from "../lib/reconnect";
import { Spinner } from "./ui";

interface Props {
  reason: string;
  /** Set while the app keeps trying by itself. */
  auto?: ReconnectState;
  onReconnect: () => void;
  onStop: () => void;
  onClose: () => void;
}

export function ReconnectBar({ reason, auto, onReconnect, onStop, onClose }: Props) {
  const [now, setNow] = useState(() => Date.now());
  const at = auto?.at ?? null;
  useEffect(() => {
    if (at === null) return;
    setNow(Date.now());
    const id = setInterval(() => setNow(Date.now()), 500);
    return () => clearInterval(id);
  }, [at]);

  const left = at === null ? 0 : Math.max(0, Math.ceil((at - now) / 1000));
  return (
    <div className={`reconnect-bar${auto ? " is-trying" : ""}`}>
      {/* It turns only while something happens. Waiting can take all night. */}
      {auto && at === null ? <Spinner size={16} /> : <Unplug size={16} aria-hidden="true" />}
      <span role="status">
        {auto ? (at === null ? "Reconnecting…" : "Connection lost") : "Disconnected"}{" "}
        <span className="muted">
          {auto
            ? `attempt ${auto.attempt}. What you had on screen is kept.`
            : `${reason.replace(/[.\s]+$/, "")}. Press any key to reconnect.`}
        </span>
      </span>
      <div className="row-end">
        {auto && at !== null && (
          <span className="mono muted small" aria-hidden="true">
            {left} s
          </span>
        )}
        {at !== null || !auto ? (
          <button type="button" className="btn btn-primary btn-sm" onClick={onReconnect}>
            <RotateCcw size={14} aria-hidden="true" /> {auto ? "Try now" : "Reconnect"}
          </button>
        ) : null}
        {auto ? (
          <button type="button" className="btn btn-sm" onClick={onStop}>
            Stop trying
          </button>
        ) : (
          <button type="button" className="btn btn-sm" onClick={onClose}>
            Close tab
          </button>
        )}
      </div>
    </div>
  );
}
