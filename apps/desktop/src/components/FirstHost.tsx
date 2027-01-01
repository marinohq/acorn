import {
  ChevronRight,
  FileDown,
  Keyboard,
  MessageSquareText,
  Plug,
  Radar,
  Replace,
} from "lucide-react";
import { type FormEvent, type ReactNode, useId, useLayoutEffect, useRef, useState } from "react";
import { parseAddress } from "../lib/findHost";
import { modalHasFocus } from "../lib/modal";
import type { HostSummary } from "../types";
import { Form } from "./Form";
import { Route } from "./Route";

/** What Hosts shows before there is one: a place to type an address, and three ways to bring hosts along. */
export function FirstHost({
  onQuickConnect,
  onAdd,
  onImport,
  onImportOther,
  onFromMessage,
  onFindDevices,
}: {
  onQuickConnect: (target: string) => void;
  /** With the address typed here, if there is one. */
  onAdd: (address?: string) => void;
  onImport: () => void;
  onImportOther?: () => void;
  onFromMessage?: () => void;
  onFindDevices?: () => void;
}) {
  const [text, setText] = useState("");
  const address = useRef<HTMLInputElement>(null);
  // The page is a prompt to type into, but it can appear after a form in front of it was opened.
  useLayoutEffect(() => {
    if (!modalHasFocus()) address.current?.focus();
  }, []);
  const typed = parseAddress(text);
  const target = text.trim();
  // The tile shows what the app makes of the name: a database, a router, a Raspberry Pi.
  const guess = typed && ({ ...typed, label: typed.hostname, tags: [] } as unknown as HostSummary);
  function submit(e: FormEvent) {
    e.preventDefault();
    if (typed) onQuickConnect(target);
  }
  return (
    <div className="first">
      <h2>Connect to your first server</h2>
      <Route
        stops={[{ label: typed?.hostname ?? "Your server", host: guess ?? undefined }]}
        state={typed ? "ready" : "idle"}
      />
      <Form className="first-go" onSubmit={submit}>
        <input
          aria-label="Address of your server"
          placeholder="user@host"
          value={text}
          spellCheck={false}
          autoCapitalize="off"
          autoComplete="off"
          ref={address}
          onChange={(e) => setText(e.target.value)}
        />
        <button type="submit" className="btn btn-primary" disabled={!typed}>
          <Plug size={15} aria-hidden="true" /> Connect
        </button>
        <button type="button" className="btn" disabled={!typed} onClick={() => onAdd(target)}>
          Save as host
        </button>
      </Form>
      <h3>Or bring your hosts along</h3>
      <ul className="first-ways">
        <Way
          icon={<FileDown size={18} />}
          title="Import ~/.ssh/config"
          note="The file is only read, never changed"
          onClick={onImport}
        />
        {onImportOther && (
          <Way
            icon={<Replace size={18} />}
            title="From another app"
            note="PuTTY, MobaXterm, WindTerm, Termius or a table"
            onClick={onImportOther}
          />
        )}
        {onFromMessage && (
          <Way
            icon={<MessageSquareText size={18} />}
            title="From a copied message"
            note="An email or a chat with the address in it"
            onClick={onFromMessage}
          />
        )}
        {onFindDevices && (
          <Way
            icon={<Radar size={18} />}
            title="From Tailscale or NetBird"
            note="Pick from the devices in your private network"
            onClick={onFindDevices}
          />
        )}
        <Way
          icon={<Keyboard size={18} />}
          title="New host"
          note="Fill in everything by hand"
          onClick={() => onAdd()}
        />
      </ul>
    </div>
  );
}

function Way({
  icon,
  title,
  note,
  onClick,
}: {
  icon: ReactNode;
  title: string;
  note: string;
  onClick: () => void;
}) {
  const noteId = useId();
  return (
    <li>
      <button type="button" aria-label={title} aria-describedby={noteId} onClick={onClick}>
        <span className="route-blank" aria-hidden="true">
          {icon}
        </span>
        <span className="pick-text">
          <strong>{title}</strong>
          <span id={noteId} className="pick-note">
            {note}
          </span>
        </span>
        <ChevronRight size={16} aria-hidden="true" />
      </button>
    </li>
  );
}
