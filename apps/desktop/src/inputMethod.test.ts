import { Terminal } from "@xterm/xterm";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { sendInputMethodTextOnce } from "./components/TerminalTab";

/** One event as WebKitGTK sends it: its name, its text, its kind of input, the text box after it. */
type Step = [name: string, data?: string, inputType?: string, box?: string];

let term: Terminal;
let el: HTMLElement;
let sent: string[];
let stop: () => void;

beforeEach(() => {
  vi.useFakeTimers();
  // jsdom has none, and xterm.js asks for the density of the screen.
  vi.stubGlobal("matchMedia", () => ({ addListener() {}, removeListener() {} }));
  el = document.createElement("div");
  document.body.append(el);
  term = new Terminal();
  term.open(el);
  sent = [];
  term.onData((text) => sent.push(text));
  stop = sendInputMethodTextOnce(term, el);
});

afterEach(() => {
  stop();
  term.dispose();
  el.remove();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

function eventOf([name, data = "", inputType = ""]: Step, cancelable: boolean): Event {
  const init = { bubbles: true, composed: true, cancelable, data };
  if (name.startsWith("composition")) return new CompositionEvent(name, init);
  if (name.endsWith("input")) return new InputEvent(name, { ...init, inputType });
  const key = new KeyboardEvent(name, { ...init, key: "Unidentified" });
  Object.defineProperty(key, "keyCode", { value: 229 });
  return key;
}

/** Plays one key press. A cancelled `beforeinput` changes nothing and nothing follows it. */
function press(steps: Step[], cancelable = true) {
  const box = term.textarea as HTMLTextAreaElement;
  for (const step of steps) {
    const ev = eventOf(step, cancelable);
    if (step[0] === "input") box.value = step[3] ?? box.value;
    box.dispatchEvent(ev);
    if (ev.defaultPrevented && step[0] === "beforeinput") break;
  }
  vi.runAllTimers();
}

/** WebKitGTK 2.52 with IBus, from xterm.js issue 6325: an end without a beginning. */
const direct = (text: string, box: string): Step[] => [
  ["keydown"],
  ["beforeinput", text, "insertFromComposition"],
  ["input", text, "insertFromComposition", box],
  ["compositionend", text],
];

/** WebKitGTK 2.54 with IBus 1.5.34, recorded here: a dead key, then the letter. */
const deadKey = (box: string): Step[] => [
  ["keydown"],
  ["compositionstart"],
  ["compositionupdate", "`"],
  ["beforeinput", "`", "insertCompositionText"],
  ["input", "`", "insertCompositionText", `${box}\``],
];
const letter = (box: string): Step[] => [
  ["keydown"],
  ["beforeinput", "", "deleteCompositionText"],
  ["input", "", "deleteCompositionText", box],
  ["beforeinput", "à", "insertFromComposition"],
  ["input", "à", "insertFromComposition", `${box}à`],
  ["compositionend", "à"],
];

it.each([true, false])("sends an accented letter once per press (cancelable: %s)", (cancelable) => {
  press(direct("à", "à"), cancelable);
  press(direct("à", "àà"), cancelable);
  press(direct("à", "ààà"), cancelable);
  expect(sent).toEqual(["à", "à", "à"]);
});

it("sends only the new word when the text box rewrites its spaces", () => {
  (term.textarea as HTMLTextAreaElement).value = "a\u00a0";
  press(direct("你好", "a 你好"));
  expect(sent).toEqual(["你好"]);
});

it("leaves a real composition to xterm.js", () => {
  for (const box of ["", "à"]) {
    press(deadKey(box));
    press(letter(box));
  }
  expect(sent).toEqual(["à", "à"]);
  // And a commit without one right after it.
  press(direct("è", "ààè"));
  expect(sent).toEqual(["à", "à", "è"]);
});
