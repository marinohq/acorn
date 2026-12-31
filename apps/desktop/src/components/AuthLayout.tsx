import { FolderSync, KeyRound, ShieldCheck, TerminalSquare } from "lucide-react";
import { type ReactNode, useEffect, useRef } from "react";
import { APP_TAGLINE } from "../brand";
import { Mascot, Padlock, Wordmark } from "./Logo";
import { MascotBadge } from "./MascotBadge";

export function AuthLayout({
  children,
  mascotUrl,
  step,
  part,
  move,
  intro = false,
}: {
  children: ReactNode;
  mascotUrl?: string;
  step?: { current: number; total: number };
  /** Names what is shown now. When it changes, the new part slides in and takes the focus. */
  part?: string;
  /** Which way the last step went. None at the start, where nothing should move. */
  move?: "on" | "back";
  /** What Acorn is, for someone who hasn't used it. The lock screen has no need for it. */
  intro?: boolean;
}) {
  const card = useRef<HTMLDivElement>(null);
  // biome-ignore lint/correctness/useExhaustiveDependencies: again for every part
  useEffect(() => {
    // Without this the focus is lost with the button that was pressed.
    if (!move || card.current?.contains(document.activeElement)) return;
    const title = card.current?.querySelector<HTMLElement>("h1");
    if (title) title.tabIndex = -1;
    title?.focus();
  }, [part, move]);
  return (
    <div className={`auth${intro ? "" : " is-plain"}`}>
      {intro && (
        <aside className="auth-brand" aria-hidden="true">
          <div className="auth-brand-top">
            <Wordmark />
            <div className="auth-tag">{APP_TAGLINE}</div>
          </div>
          <ul className="auth-points">
            <li>
              <ShieldCheck size={18} />
              <span>
                <strong>Your keys stay here.</strong> Encrypted on this device. No account, no
                cloud, no telemetry.
              </span>
            </li>
            <li>
              <TerminalSquare size={18} />
              <span>
                <strong>Hosts, tunnels, files, snippets.</strong> One workspace, or hand off to
                Kitty, Ghostty or tmux.
              </span>
            </li>
            <li>
              <KeyRound size={18} />
              <span>
                <strong>Strict host keys.</strong> Changed keys are blocked, never silently trusted.
              </span>
            </li>
            <li>
              <FolderSync size={18} />
              <span>
                <strong>Sync your way.</strong> Through your own Syncthing, iCloud or Git folder,
                encrypted before it leaves this device.
              </span>
            </li>
          </ul>
          <Mascot />
          <Padlock />
          <div className="auth-foot">Free and open source</div>
        </aside>
      )}
      <main className="auth-main">
        {step && (
          <div className="steps" role="img" aria-label={`Step ${step.current} of ${step.total}`}>
            {Array.from({ length: step.total }, (_, i) => (
              <span key={i} className={i < step.current ? "is-done" : ""} />
            ))}
          </div>
        )}
        <div key={part} ref={card} className={`auth-card${move ? ` is-${move}` : ""}`}>
          {!intro && <MascotBadge mascotUrl={mascotUrl} size="lg" />}
          {children}
        </div>
      </main>
    </div>
  );
}
