import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import { ComposeBar, composeWarning } from "./components/ComposeBar";

const web = { sessionId: "w", title: "web", isProd: false };
const db = { sessionId: "d", title: "db", isProd: true };

it("asks only where it matters", () => {
  expect(composeWarning("rm -rf x", [web])).toBeNull();
  expect(composeWarning("uptime", [db])).toBeNull();
  expect(composeWarning("uptime", [web, db])).toMatch(/production: db/);
  expect(composeWarning("a\nb", [db])).toMatch(/2 lines/);
  expect(composeWarning("reboot", [db])).toMatch(/Turns the server off/);
});

it("sends several lines to the chosen terminals and remembers the last command", async () => {
  const sent: string[] = [];
  const onSend = (id: string, data: Uint8Array) =>
    sent.push(`${id}:${new TextDecoder().decode(data)}`);
  const user = userEvent.setup();
  render(
    <ComposeBar
      targets={{ one: [web], panels: [web, db], all: [web, db] }}
      onSend={onSend}
      onClose={vi.fn()}
    />,
  );
  const field = screen.getByLabelText("Command");
  await user.type(field, "cd /srv{Shift>}{Enter}{/Shift}ls{Enter}");
  expect(sent).toEqual(["w:cd /srv\rls\r"]);
  expect(field).toHaveValue("");
  await user.type(field, "{ArrowUp}");
  expect(field).toHaveValue("cd /srv\nls");

  await user.click(screen.getByRole("combobox", { name: /Send to/ }));
  await user.click(await screen.findByRole("option", { name: /All 2 sessions/ }));
  await user.click(screen.getByRole("button", { name: "Send" }));
  expect(sent, "production is asked about first").toHaveLength(1);
  await user.click(screen.getAllByRole("button", { name: "Send" }).at(-1) as HTMLElement);
  expect(sent.slice(1)).toEqual(["w:cd /srv\rls\r", "d:cd /srv\rls\r"]);
});
