// Signs that turn the direction of a text around, and those that draw nothing. Without the two
// (U+200C, U+200D) that Persian and some emoji need.
// biome-ignore lint/suspicious/noControlCharactersInRegex: they are what this is about
const MISLEADING = /[\x00-\x1f\x7f-\x9f\u200b\u202a-\u202e\u2060-\u2069\ufeff]/g;

/**
 * A name that a server chose, for showing it. `invoice<U+202E>fdp.exe` would look like
 * `invoiceexe.pdf`. Each such sign is shown as a question mark. The real name stays the one to
 * work with.
 */
export const shownName = (name: string) => name.replace(MISLEADING, "?");
