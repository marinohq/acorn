import { Check, Copy, ShieldCheck } from "lucide-react";
import { useState } from "react";
import type { SessionTabState } from "./TerminalTab";
import { Facts, Modal } from "./ui";

/** How the connection of one session is protected. */
export function SafetyDialog({ tab, onClose }: { tab: SessionTabState; onClose: () => void }) {
  const [copied, setCopied] = useState(false);
  const { safety } = tab;
  return (
    <Modal
      title="How this connection is protected"
      description={tab.title}
      icon={<ShieldCheck size={18} />}
      onClose={onClose}
      footer={
        <button type="button" className="btn btn-primary" onClick={onClose}>
          Done
        </button>
      }
    >
      <div className="form-stack">
        <Facts
          items={[
            [
              "Server",
              <>
                <span>It is the one you trusted</span>
                {safety && <code>{safety.hostKey}</code>}
              </>,
            ],
            safety && [
              "Recorded today, read later",
              <>
                <span>
                  {safety.quantumSafe
                    ? "Safe, also from a future quantum computer"
                    : "Safe today, but not from a future quantum computer"}
                </span>
                <code>{safety.keyExchange}</code>
              </>,
            ],
            safety && [
              "Encryption",
              <>
                <span>{tab.mosh ? "Mosh, started over SSH" : "SSH"}</span>
                <code>{tab.mosh ? "aes128-ocb" : safety.cipher}</code>
              </>,
            ],
          ]}
        />
        <div className="public-key">
          <code>{tab.hostFingerprint}</code>
          <button
            type="button"
            className="btn btn-sm"
            onClick={() => {
              void navigator.clipboard?.writeText(tab.hostFingerprint);
              setCopied(true);
            }}
          >
            {copied ? <Check size={14} /> : <Copy size={14} />}{" "}
            {copied ? "Copied" : "Copy fingerprint"}
          </button>
        </div>
        {safety && !safety.quantumSafe && (
          <p className="muted small">
            The server decides this. OpenSSH 9.0 or newer protects against quantum computers.
          </p>
        )}
        {safety && !safety.strict && (
          <p className="muted small">
            This server doesn't protect the start of a connection against someone in between who
            drops messages. An update of its SSH server fixes that.
          </p>
        )}
      </div>
    </Modal>
  );
}
