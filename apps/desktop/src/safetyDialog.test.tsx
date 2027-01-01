import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import { StatusBar } from "./components/Shell";
import type { SessionTabState } from "./components/TerminalTab";
import type { Safety } from "./types";

const safe: Safety = {
  keyExchange: "mlkem768x25519-sha256",
  quantumSafe: true,
  cipher: "chacha20-poly1305@openssh.com",
  hostKey: "ssh-ed25519",
  strict: true,
};

function open(safety: Safety | undefined, more: Partial<SessionTabState> = {}) {
  const tab = {
    id: "t",
    sessionId: "s",
    title: "shop",
    isProd: false,
    disconnectedReason: null,
    hostFingerprint: "SHA256:abcdefghijklmnop",
    safety,
    ...more,
  } as SessionTabState;
  render(<StatusBar focused={tab} sessionCount={1} />);
  fireEvent.click(screen.getByRole("button", { name: /host key verified/i }));
  return screen.getByRole("dialog");
}

it("says how a connection is protected", () => {
  const dialog = open(safe);
  expect(dialog).toHaveTextContent("Safe, also from a future quantum computer");
  expect(dialog).toHaveTextContent("mlkem768x25519-sha256");
  expect(dialog).toHaveTextContent("SHA256:abcdefghijklmnop");
  expect(dialog).not.toHaveTextContent("OpenSSH 9");
});

it("says what an older server lacks, and what helps", () => {
  const dialog = open({ ...safe, quantumSafe: false, strict: false });
  expect(dialog).toHaveTextContent("not from a future quantum computer");
  expect(dialog).toHaveTextContent("The server decides this");
  expect(dialog).toHaveTextContent("drops messages");
});

it("names the encryption of Mosh, not that of the SSH connection before it", () => {
  const dialog = open(safe, { mosh: true });
  expect(dialog).toHaveTextContent("aes128-ocb");
  expect(dialog).not.toHaveTextContent("chacha20");
});
