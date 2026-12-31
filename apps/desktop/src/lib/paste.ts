// Everything a keyboard can't type as text, but tab and line breaks.
// biome-ignore lint/suspicious/noControlCharactersInRegex: they are what this is about
const HIDDEN = /[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f]/g;

/**
 * Text from the clipboard, ready for a shell. A web page can hide the sign for "the paste ends here"
 * in what is copied from it; the shell would run the rest at once. xterm.js doesn't take it out.
 */
export const cleanPaste = (text: string) => text.replace(HIDDEN, "");
