import type { ShownKey } from "../types";

/** The question about keys a server announced, the button that says yes, and what it did. */
export function announcedKeys(ev: {
  hostname: string;
  new: ShownKey[];
  gone: ShownKey[];
}): [text: string, yes: string, done: string] {
  const list = (keys: ShownKey[]) => keys.map((k) => `${k.algorithm} ${k.fingerprint}`).join(", ");
  const one = (ev.new.length || ev.gone.length) === 1;
  if (ev.new.length > 0)
    return [
      `${ev.hostname} is getting ${one ? "a new host key" : "new host keys"}, and proved that ${
        one ? "it is" : "they are"
      } its own. Remember ${one ? "it" : "them"}, and Acorn still knows the server after the change: ${list(ev.new)}`,
      one ? "Remember key" : "Remember keys",
      one ? "New host key saved" : "New host keys saved",
    ];
  return [
    `${ev.hostname} no longer uses ${one ? "a host key" : "host keys"} that Acorn trusts. Forget ${
      one ? "it" : "them"
    }, in case somebody else has a copy: ${list(ev.gone)}`,
    one ? "Forget old key" : "Forget old keys",
    one ? "Old host key forgotten" : "Old host keys forgotten",
  ];
}
