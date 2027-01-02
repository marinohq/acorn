// Signs that turn the direction of a text around, and those that draw nothing. Without the two
// (U+200C, U+200D) that Persian and some emoji need. `is_misleading` in core-ssh has the same list.
const MISLEADING =
  // biome-ignore lint/suspicious/noControlCharactersInRegex: they are what this is about
  /[\x00-\x1f\x7f-\x9f\u00ad\u061c\u115f\u1160\u200b\u200e\u200f\u2028-\u202e\u2060-\u206f\u3164\ufeff\uffa0\ufff9-\ufffb\u2800\u{1d173}-\u{1d17a}\u{e0000}-\u{e007f}]|\u034f|[\u17b4\u17b5]|[\u180b-\u180f]|[\ufe00-\ufe0e]|[\u{e0100}-\u{e01ef}]/gu;

/**
 * A name that a server chose, for showing it. `invoice<U+202E>fdp.exe` would look like
 * `invoiceexe.pdf`. Each such sign is shown as `\uFFFD`. The real name stays the one to
 * work with.
 */
export const shownName = (name: string) => name.replace(MISLEADING, "\uFFFD");

/** The same name without them, as a proposal for a new one. */
export const honestName = (name: string) => name.replace(MISLEADING, "");
