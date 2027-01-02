/** What to do about a failed connection, by what the message says. The first match counts. */
const ADVICE: Array<[RegExp, string]> = [
  [
    /agent keys were tried/i,
    "The server gave up before the right key came up. Choose one key or a password for this host.",
  ],
  [
    /authentication failed|permission denied/i,
    "The server didn't accept the sign-in. Check the username and the key or password of this host.",
  ],
  [/sign-in cancelled/i, "You closed the sign-in, so nothing was sent."],
  [
    /invalid key material/i,
    "The key of this host can't be used. Import it again or choose another one in Keychain.",
  ],
  [
    /lookup|name or service|nodename|no such host|name resolution|os error 11001/i,
    "No server has this name. Check the hostname for typos, or connect to the VPN it belongs to.",
  ],
  [
    /refused|os error 10061/i,
    "The server answered, but nothing listens on this port. Check the port, and that SSH runs there.",
  ],
  [
    /timed out|os error 10060/i,
    "The server didn't answer. Check that it is on, that the address is right, and that no firewall or missing VPN is in the way.",
  ],
  [
    /stopped answering|didn't answer/i,
    "The server was reached and then went silent. It may be overloaded, or waiting for something on its side, such as a slow directory of users. If a security key or an app with your SSH keys is asking you something, answer that. Then try again.",
  ],
  [
    /no route|unreachable|network is down/i,
    "This computer can't reach the server's network. Check your connection or VPN.",
  ],
  [
    /no common|algorithm/i,
    "The server only offers encryption that is no longer safe, so Acorn doesn't connect. Its SSH server needs an update.",
  ],
  [
    /reset|closed|disconnect|eof/i,
    "The server hung up. It may be busy, or block this computer after too many tries.",
  ],
];

/** Whether another address of the same server may help: nobody answered at this one. */
export const worthAnotherAddress = (message: string): boolean =>
  /timed out|os error 1006[01]|no route|unreachable|network is down|refused|lookup|name or service|nodename|no such host|name resolution|os error 11001/i.test(
    message,
  ) && !/authentication|permission denied/i.test(message);

export function connectAdvice(message: string): string {
  return (
    ADVICE.find(([re]) => re.test(message))?.[1] ??
    "Check the address and the sign-in of this host, then try again."
  );
}
