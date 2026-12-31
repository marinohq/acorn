import { render } from "@testing-library/react";
import { expect, it } from "vitest";
import { PaneBar } from "./components/PaneBar";
import type { SessionTabState } from "./components/TerminalTab";

const tab = (id: string, hostId: string, more: Partial<SessionTabState> = {}) =>
  ({ id, hostId, title: hostId, subtitle: `me@${hostId}`, ...more }) as SessionTabState;

function bar(of: SessionTabState, panes: SessionTabState[]) {
  const { container } = render(
    <PaneBar
      tab={of}
      tabs={panes}
      panes={panes}
      activity="connected"
      focused={false}
      onFocus={() => {}}
    >
      {() => null}
    </PaneBar>,
  );
  return container.querySelector(".pane-bar")?.textContent ?? null;
}

it("a panel's bar says only what tells it from the others", () => {
  const one = tab("1", "web", { environment: "prod", remoteTitle: "me@web: ~/app" });
  const two = tab("2", "web", { environment: "prod", remoteTitle: "me@web: ~/app" });
  const db = tab("3", "db");
  expect(bar(one, [one])).toBeNull();
  // One server: the header names it. The number differs even where the folder doesn't.
  expect(bar(one, [one, two])).toBe("Session 1~/app");
  expect(bar(two, [one, two])).toBe("Session 2~/app");
  expect(bar({ ...two, customTitle: "logs" }, [one, two])).toContain("logs");
  // Several servers: each says which, and that it is production.
  expect(bar(two, [one, two, db])).toBe("webprodSession 2~/app");
  expect(bar(db, [one, two, db])).toBe("dbme@db");
});
