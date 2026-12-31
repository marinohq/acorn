import { expect, it } from "vitest";
import { connectAdvice } from "./connectAdvice";

// The texts of core-ssh's errors, with what the system adds.
it.each([
  ["connection timed out", /didn't answer/],
  ["connection failed: Connection refused (os error 111)", /nothing listens on this port/],
  ["connection failed: No route to host (os error 113)", /VPN/],
  [
    "connection failed: failed to lookup address information: Name or service not known",
    /No server has this name/,
  ],
  ["authentication failed (methods tried: publickey, password)", /username/],
  ["the server closed the connection after 6 SSH agent keys were tried", /Choose one key/],
  ["ssh protocol error: No common key exchange algorithm", /needs an update/],
  ["ssh protocol error: Connection reset by peer", /hung up/],
  ["something new", /Check the address/],
])("%s", (message, advice) => {
  expect(connectAdvice(message)).toMatch(advice);
});
