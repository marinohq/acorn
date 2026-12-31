// A page that is slow to appear must not take the keyboard from a form that is already open.
import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { type ComponentProps, useState } from "react";
import { expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./test/mockBackend";

const page = vi.hoisted(() => ({ show: () => {} }));
vi.mock("./components/HostsView", async (real) => {
  const { HostsView, ...rest } = await real<typeof import("./components/HostsView")>();
  return {
    ...rest,
    HostsView: (props: ComponentProps<typeof HostsView>) => {
      const [here, setHere] = useState(false);
      page.show = () => setHere(true);
      return here ? <HostsView {...props} /> : null;
    },
  };
});

it("typing stays in the form when the page behind it appears", async () => {
  localStorage.clear();
  const backend = new MockBackend();
  await backend.createVault("Work", "supersecretpass");
  const user = userEvent.setup();
  render(<App client={backend} />);
  await screen.findByRole("navigation", { name: "Main" });
  await user.click(screen.getByRole("button", { name: "Add a server" }));
  const field = await screen.findByLabelText("Hostname");
  await user.click(field);
  await user.keyboard("db");
  await act(async () => page.show());
  await screen.findByLabelText("Address of your server");
  await user.keyboard(".lan");
  expect(field).toHaveValue("db.lan");
});
