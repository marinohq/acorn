import { expect, it } from "vitest";
import clientSource from "./api/client.ts?raw";
import typesSource from "./types.ts?raw";

/**
 * Rust and the page each write down what a command answers. Tests with stand-ins can't notice when
 * the two disagree: every theme came without colours, and the window went blank. So this reads
 * both sources and compares, for every command, the fields the page needs with those Rust sends.
 */
const rust = Object.values(
  import.meta.glob(["../src-tauri/src/*.rs", "../../../crates/*/src/**/*.rs"], {
    query: "?raw",
    import: "default",
    eager: true,
  }) as Record<string, string>,
).join("\n");
const page = `${typesSource}\n${clientSource}`;

/** Worked out by the page, or missing on purpose: files on this computer have no permissions. */
const MADE_HERE = new Set(["RemoteEntry.is_dir", "RemoteEntry.permissions"]);
/** Rust writes these in its own way. Each needs a test with real data: colours in themes.test.ts. */
const OWN_FORMAT = new Set(["Rgb"]);

type Fields = Map<string, { type: string; optional: boolean; filled?: boolean }>;

const camel = (s: string) => s.replace(/_(\w)/g, (_, c: string) => c.toUpperCase());

function rustStruct(name: string): Fields | null {
  const at = rust.search(new RegExp(`struct ${name}\\s*\\{`));
  if (at < 0) return null;
  const attributes = rust.slice(Math.max(rust.lastIndexOf("\n\n", at), 0), at);
  const inCamel = /rename_all\s*=\s*"camelCase"/.test(attributes);
  const body = rust.slice(rust.indexOf("{", at) + 1, rust.indexOf("\n}", at));
  const out: Fields = new Map();
  let notes = "";
  for (const line of body.split("\n").map((l) => l.trim())) {
    if (line.startsWith("#[")) notes += line;
    const field = /^(?:pub(?:\([^)]*\))? )?(?:r#)?(\w+): (.+?),?$/.exec(line);
    if (!field?.[1] || !field[2] || line.startsWith("//")) continue;
    const own = /[(\s]rename\s*=\s*"([^"]+)"/.exec(notes)?.[1];
    const secret = /serde\([^)]*\bskip\b/.test(notes);
    if (!secret)
      out.set(own ?? (inCamel ? camel(field[1]) : field[1]), {
        type: field[2],
        optional: field[2].startsWith("Option<") || notes.includes("skip_serializing_if"),
        filled: /serde\([^)]*\bdefault\b/.test(notes),
      });
    notes = "";
  }
  return out;
}

/** The words of a list of choices, as they are sent. */
function rustWords(name: string): string[] | null {
  const found = new RegExp(
    `((?:#\\[[^\\n]*\\n)*)pub(?:\\([^)]*\\))? enum ${name} \\{([^}]*)\\}`,
  ).exec(rust);
  if (!found?.[2] || /[({]/.test(found[2].replace(/#\[[^\n]*/g, ""))) return null;
  const how = /rename_all\s*=\s*"(\w+)"/.exec(found[1] ?? "")?.[1];
  const snake = (s: string) => s.replace(/(?<!^)([A-Z])/g, "_$1").toLowerCase();
  return [...found[2].matchAll(/^\s*([A-Z]\w*),?$/gm)].map(([, v]) =>
    how === "snake_case"
      ? snake(v ?? "")
      : how === "lowercase"
        ? (v ?? "").toLowerCase()
        : (v ?? ""),
  );
}

const pageWords = (name: string) => {
  const list = new RegExp(`type ${name} =([^;]+);`).exec(page)?.[1];
  return list ? [...list.matchAll(/"([^"]+)"/g)].map(([, w]) => w) : null;
};

function pageInterface(name: string): Fields | null {
  const head = new RegExp(`interface ${name}(?: extends (\\w+))? \\{`).exec(page);
  if (!head) return null;
  const at = head.index + head[0].length;
  const out: Fields = new Map(head[1] ? pageInterface(head[1]) : []);
  for (const [, field, mark, type] of page
    .slice(at, page.indexOf("\n}", at))
    .matchAll(/^ {2}(\w+)(\??): ([^;]+);/gm))
    if (field && type) out.set(field, { type, optional: mark === "?" });
  return out;
}

/** The names of the structures in a type, from left to right. */
const named = (type: string) =>
  (type.match(/\b[A-Z]\w+\b/g) ?? []).filter(
    (n) =>
      ![
        "Result",
        "Vec",
        "Option",
        "String",
        "State",
        "AppState",
        "Promise",
        "Array",
        "Box",
      ].includes(n),
  );
const plain = (type: string) => {
  const t = type.replace(/^Option<(.*)>$/, "$1").replace(/ \| (null|undefined)/g, "");
  if (/^(string|String|&'static str|PathBuf)$/.test(t)) return "text";
  if (/^(number|u\d+|i\d+|usize|f\d+)$/.test(t)) return "number";
  if (/^(boolean|bool)$/.test(t)) return "yes or no";
  if (/^Vec<|\[\]$|^\[|^Array</.test(t)) return "list";
  return null;
};

function compare(inRust: string, inPage: string, seen: Set<string>, wrong: string[]) {
  if (seen.has(`${inRust} ${inPage}`)) return;
  seen.add(`${inRust} ${inPage}`);
  if (rust.includes(`impl Serialize for ${inRust} `) && !OWN_FORMAT.has(inRust))
    wrong.push(`${inPage}: ${inRust} is written in its own way, which nobody has checked`);
  const [words, known] = [rustWords(inRust), pageWords(inPage)];
  for (const w of (known?.length && words) || [])
    if (!known?.includes(w)) wrong.push(`${inPage}: doesn't know "${w}" of ${inRust}`);
  const [sent, wanted] = [rustStruct(inRust), pageInterface(inPage)];
  if (!sent || !wanted) return;
  for (const [field, want] of wanted) {
    if (MADE_HERE.has(`${inPage}.${field}`)) continue;
    const got = sent.get(field);
    if (!got) {
      wrong.push(`${inPage}.${field}: ${inRust} doesn't send it`);
      continue;
    }
    if (got.optional && !want.optional && !/null|undefined/.test(want.type))
      wrong.push(`${inPage}.${field}: ${inRust} may leave it empty`);
    const [a, b] = [plain(got.type), plain(want.type)];
    if (a && b && a !== b) wrong.push(`${inPage}.${field}: ${inRust} sends ${a}, not ${b}`);
    const [inner, outer] = [named(got.type), named(want.type)];
    inner.forEach((n, i) => {
      if (outer[i]) compare(n, outer[i], seen, wrong);
    });
  }
}

const commands = [
  ...clientSource.matchAll(
    /\): Promise<([^{;]*)> \{\s*(?:return |await )?(?:\w+ )?[^}]*?invoke(?:<[^(]*>)?\(\s*"(\w+)"/g,
  ),
].map(([, answer, command]) => ({ answer: answer ?? "", command: command ?? "" }));

it("the page and Rust agree about what every command answers", () => {
  expect(commands.length, "the commands were found").toBeGreaterThan(60);
  const wrong: string[] = [];
  const seen = new Set<string>();
  for (const { answer, command } of commands) {
    const signature = new RegExp(`fn ${command}\\b[^{]*?->\\s*([^{]+?)\\s*\\{`).exec(rust)?.[1];
    if (!signature && !new RegExp(`fn ${command}\\b`).test(rust))
      wrong.push(`${command}: not in Rust`);
    const [inRust, inPage] = [named(signature ?? ""), named(answer)];
    inRust.forEach((n, i) => {
      if (inPage[i]) compare(n, inPage[i], seen, wrong);
    });
  }
  expect(seen.size, "structures were compared").toBeGreaterThan(20);
  expect(wrong).toEqual([]);
});

it("the page sends Rust everything it asks for", () => {
  const inputs = [...rust.matchAll(/struct (\w*Input\w*)\s*\{/g)].map(([, n]) => n ?? "");
  expect(inputs.length).toBeGreaterThan(3);
  const wrong: string[] = [];
  for (const name of inputs) {
    const mine = name.replace(/Dto$/, "");
    const [needs, sends] = [rustStruct(name), pageInterface(mine)];
    if (!sends) {
      wrong.push(`${name}: the page has no ${mine}`);
      continue;
    }
    for (const [field, { optional, filled }] of needs ?? [])
      if ((!sends.has(field) && !filled) || (!optional && !filled && sends.get(field)?.optional))
        wrong.push(`${name}.${field}: ${mine} doesn't always have it`);
    for (const field of sends.keys())
      if (!needs?.has(field)) wrong.push(`${mine}.${field}: Rust ignores it`);
  }
  expect(wrong).toEqual([]);
});
