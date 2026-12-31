import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import type { HostSummary } from "../types";
import { Route } from "./Route";
import { sessionLabel } from "./Shell";
import type { SessionTabState } from "./TerminalTab";

const host = { label: "db", hostname: "db", tags: [], username: null } as unknown as HostSummary;
const labels = (c: HTMLElement) =>
  [...c.querySelectorAll(".route-labels > span")].map((e) => e.textContent);

it("draws every host on the way, and those in between can be opened", async () => {
  const onOpen = vi.fn();
  const { container } = render(
    <Route
      stops={[{ label: "gate", host, onOpen }, { label: "inner" }, { label: "db", host }]}
      state="open"
      label="Way to db, connected"
    />,
  );
  expect(labels(container)).toEqual(["This computer", "gate", "inner", "db"]);
  expect(container.querySelectorAll(".route-link")).toHaveLength(3);
  expect(container.querySelector(".route-leg:last-child .server-icon")).not.toBeNull();
  await userEvent.click(screen.getByRole("button", { name: "Show gate" }));
  expect(onOpen).toHaveBeenCalled();
  expect(screen.getAllByRole("button")).toHaveLength(1);
  expect(screen.getByRole("list", { name: "Way to db, connected" }).parentElement).toHaveClass(
    "is-open",
  );
});

it("needs no saved host, and isn't read out where the page says it in words", () => {
  const { container } = render(<Route stops={[{ label: "me@db" }]} state="failed" />);
  expect(container.querySelector(".route.is-failed .route-link")).not.toBeNull();
  expect(container.querySelector(".server-icon")).toBeNull();
  expect(screen.queryByRole("list")).toBeNull();
});

it("names a session beside its server: own name, what the shell says, or a number", () => {
  const tab = (t: Partial<SessionTabState>) => ({ title: "web", ...t }) as SessionTabState;
  expect(sessionLabel(tab({ customTitle: "logs", remoteTitle: "me@web: ~" }), 0)).toBe("logs");
  expect(sessionLabel(tab({ remoteTitle: "me@web: ~/app" }), 0)).toBe("~/app");
  expect(sessionLabel(tab({ remoteTitle: "vim notes" }), 0)).toBe("vim notes");
  expect(sessionLabel(tab({ remoteTitle: "me@web: " }), 1)).toBe("Session 2");
  expect(sessionLabel(tab({}), 2)).toBe("Session 3");
  const home = [
    tab({ id: "a", remoteTitle: "me@web: ~" }),
    tab({ id: "b", remoteTitle: "me@web: ~" }),
  ];
  const all = [...home, tab({ id: "c", remoteTitle: "me@web: ~/app" })];
  expect(all.map((t, i) => sessionLabel(t, i, all))).toEqual(["1 · ~", "2 · ~", "~/app"]);
});
