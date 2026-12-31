import { type ReactNode, useState } from "react";
import { envAttributes } from "../lib/environment";
import type { HostColor } from "../lib/hostColor";
import { sameServer } from "../lib/sessions";
import { EnvPill } from "./EnvironmentPicker";
import { ServerIcon } from "./ServerIcon";
import { ACTIVITY_LABEL, folderOf } from "./Shell";
import type { SessionActivity, SessionTabState } from "./TerminalTab";

/**
 * The bar of one panel in a split view. It says only what tells the panels apart: the server if
 * they differ, which of its sessions this is if it has several, and the folder.
 */
export function PaneBar({
  tab,
  tabs,
  panes,
  split = panes.length > 1,
  activity,
  focused,
  color,
  corner,
  onFocus,
  children,
}: {
  tab: SessionTabState;
  /** Every open session, for the number. */
  tabs: readonly SessionTabState[];
  /** The ones on screen. */
  panes: readonly SessionTabState[];
  /** Whether there is another panel, which may still be opening. */
  split?: boolean;
  activity: SessionActivity;
  focused: boolean;
  color?: HostColor;
  /** A button that always shows, at the end of the bar. */
  corner?: ReactNode;
  onFocus: (id: string) => void;
  /** Gets the place for the terminal's own buttons. */
  children: (tools: HTMLElement | "soon" | null) => ReactNode;
}) {
  const [tools, setTools] = useState<HTMLElement | null>(null);
  const servers = panes.some((t) => !sameServer(t, tab));
  const siblings = tabs.filter((t) => sameServer(t, tab));
  const session = tab.customTitle || `Session ${tab.number ?? siblings.indexOf(tab) + 1}`;
  const numbered = !servers || siblings.length > 1 || !!tab.customTitle;
  const where = folderOf(tab) || (numbered ? "" : tab.subtitle);
  return (
    <>
      {split && (
        <div
          className={`pane-bar${focused ? " is-focused" : ""}${corner ? " has-corner" : ""}`}
          data-color={servers ? color : undefined}
          onPointerDown={() => onFocus(tab.id)}
          {...(servers ? envAttributes(tab.environment) : {})}
        >
          <span className={`activity-dot act-${activity}`} title={ACTIVITY_LABEL[activity]} />
          {servers && (
            <>
              {tab.host && <ServerIcon host={tab.host} size="sm" />}
              <span className="pane-name">{tab.title}</span>
              {tab.environment && <EnvPill env={tab.environment} withIcon={tab.isProd} />}
            </>
          )}
          {numbered && <span className={servers ? "pane-sub" : "pane-name"}>{session}</span>}
          <span className="pane-sub mono" title={where}>
            {where}
          </span>
          <div className="pane-slot" ref={setTools} />
          {corner}
        </div>
      )}
      {children(split ? (tools ?? "soon") : null)}
    </>
  );
}
