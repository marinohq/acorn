import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { expect, it, vi } from "vitest";
import { KeychainView } from "./components/KeychainView";
import { MockBackend } from "./test/mockBackend";
import type { CredentialSummary, HostSummary } from "./types";

const key: CredentialSummary = {
  id: "k",
  revision: 4,
  label: "ops",
  username: null,
  method: "password",
};
const hosts = ["web", "db", "mail", "cache"].map((id) => ({
  id,
  label: id,
  hostname: id,
  port: 22,
  tags: [],
  environment: "none",
  credentialId: "k",
})) as unknown as HostSummary[];

function setup() {
  const client = Object.assign(new MockBackend(), {
    updateCredential: vi.fn(async (_id: string, _revision: number, label: string) => ({
      ...key,
      label,
    })),
    deleteCredential: vi.fn(async () => {}),
  });
  const changed = vi.fn();
  const view = render(
    <KeychainView
      client={client}
      credentials={[key]}
      hosts={hosts}
      onCreateCredential={vi.fn()}
      onCredentialsChanged={changed}
      notify={vi.fn()}
    />,
  );
  return { client, changed, user: userEvent.setup(), ...view };
}

it("renames a credential without asking for its secret", async () => {
  const { client, changed, user, container } = setup();
  await user.click(screen.getByRole("button", { name: "Edit" }));
  const form = screen.getByRole("form", { name: "Edit credential" });
  expect(within(form).queryByLabelText("Password")).toBeNull();
  expect((await axe.run(container)).violations).toEqual([]);
  await user.clear(within(form).getByLabelText("Credential label"));
  await user.type(within(form).getByLabelText("Credential label"), "ops 2027");
  await user.click(within(form).getByRole("button", { name: "Save changes" }));
  await waitFor(() => expect(changed).toHaveBeenCalled());
  expect(client.updateCredential).toHaveBeenCalledWith("k", 4, "ops 2027", null, null);
});

it("replaces the secret only when asked to", async () => {
  const { client, user } = setup();
  await user.click(screen.getByRole("button", { name: "Edit" }));
  await user.click(screen.getByRole("checkbox", { name: "Replace the secret" }));
  await user.type(screen.getByLabelText("Password"), "new-one");
  await user.click(screen.getByRole("button", { name: "Save changes" }));
  await waitFor(() => expect(client.updateCredential).toHaveBeenCalled());
  const [, , , , secret] = client.updateCredential.mock.calls[0] as unknown[];
  expect(secret).toMatchObject({ method: "password", password: "new-one" });
});

it("names the hosts that lose their sign-in before it deletes", async () => {
  const { client, changed, user } = setup();
  await user.click(screen.getByRole("button", { name: "Delete" }));
  expect(screen.getByRole("alertdialog")).toHaveTextContent(/web, db, mail and 1 more sign in/);
  expect(client.deleteCredential).not.toHaveBeenCalled();
  await user.click(screen.getByRole("button", { name: "Delete credential" }));
  await waitFor(() => expect(changed).toHaveBeenCalled());
  expect(client.deleteCredential).toHaveBeenCalledWith("k");
});
