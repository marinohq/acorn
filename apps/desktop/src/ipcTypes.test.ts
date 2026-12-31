// The backend is Rust, the page TypeScript, and nothing between them checks that both mean the
// same. This reads both sources and compares commands, arguments and fields.
import ts from "typescript";
import { expect, it } from "vitest";
import clientSource from "./api/client.ts?raw";
import typesSource from "./types.ts?raw";

const rust = Object.values(
  import.meta.glob<string>("../src-tauri/src/*.rs", {
    query: "?raw",
    import: "default",
    eager: true,
  }),
)
  .map((s) => s.replace(/\/\/.*$/gm, ""))
  .join("\n");

const camel = (s: string) => s.replace(/_([a-z0-9])/g, (_, c: string) => c.toUpperCase());

/** Splits at commas that are not inside brackets. */
function parts(list: string): string[] {
  const out = [""];
  let depth = 0;
  for (const c of list) {
    if ("<([{".includes(c)) depth++;
    if (">)]}".includes(c)) depth--;
    if (c === "," && depth === 0) out.push("");
    else out[out.length - 1] += c;
  }
  return out.map((p) => p.trim()).filter(Boolean);
}

/** The text between a bracket and the one that closes it. */
function inside(text: string, open: number): string {
  let depth = 0;
  for (let i = open; i < text.length; i++) {
    if ("({".includes(text[i] as string)) depth++;
    if (")}".includes(text[i] as string) && --depth === 0) return text.slice(open + 1, i);
  }
  throw new Error("unbalanced");
}

interface Field {
  type: string;
  optional: boolean;
}

const nameAndType = (field: string): [string, string] => {
  const bare = field.replace(/#\[[^\]]*\]\s*/g, "").replace(/^(pub(\([a-z]+\))?|mut)\s+/, "");
  const at = bare.indexOf(":");
  return [bare.slice(0, at).trim(), bare.slice(at + 1).trim()];
};

const commands = new Map<string, string[]>();
for (const m of rust.matchAll(
  /#\[tauri::command[^\]]*\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\(crate\))?\s+)?(?:async\s+)?fn\s+(\w+)(?:<[^(]*>)?\(/g,
)) {
  const list = inside(rust, m.index + m[0].length - 1);
  commands.set(
    m[1] as string,
    parts(list)
      .map(nameAndType)
      // Handed over by Tauri, not by the page.
      .filter(
        ([, type]) => !/\b(State|AppHandle|Window|Webview|WebviewWindow|Request)\b/.test(type),
      )
      .map(([name]) => camel(name.replace(/^_/, "")))
      .sort(),
  );
}

/** Where the two sides chose different names. */
const ALIAS: Record<string, string> = {
  Run: "CommandResult",
};

const structs = new Map<string, Map<string, Field>>();
/** Sent by the page: it may leave out what is optional. */
const received = new Set<string>();
for (const m of rust.matchAll(
  /((?:#\[[^\]]*\]\s*)+)(?:pub(?:\(crate\))?\s+)?struct\s+(\w+?)(?:Dto)?\s*\{/g,
)) {
  const attributes = m[1] as string;
  const fields = new Map<string, Field>();
  for (const f of parts(inside(rust, m.index + m[0].length - 1))) {
    if (/serde\(skip\)/.test(f)) continue;
    const [name, type] = nameAndType(f);
    const given = /rename = "([^"]+)"/.exec(f)?.[1];
    fields.set(given ?? (attributes.includes("camelCase") ? camel(name) : name), {
      type,
      optional: type.startsWith("Option<") || /serde\([^)]*\bdefault\b/.test(f),
    });
  }
  structs.set(m[2] as string, fields);
  if (attributes.includes("Deserialize")) received.add(m[2] as string);
}

const types = ts.createSourceFile("types.ts", typesSource, ts.ScriptTarget.Latest, true);
const interfaces = new Map<string, Map<string, Field>>();
types.forEachChild((n) => {
  if (!ts.isInterfaceDeclaration(n)) return;
  const fields = new Map<string, Field>();
  for (const p of n.members)
    if (ts.isPropertySignature(p) && p.type)
      fields.set(p.name.getText(), { type: p.type.getText(), optional: !!p.questionToken });
  interfaces.set(n.name.text, fields);
});

const unions = new Map<string, ts.TypeLiteralNode[]>();
types.forEachChild((n) => {
  if (ts.isTypeAliasDeclaration(n) && ts.isUnionTypeNode(n.type))
    unions.set(n.name.text, n.type.types.filter(ts.isTypeLiteralNode));
});

/** Small types that client.ts or types.ts spell out where they are used. */
const WRITTEN_IN_PLACE = [
  "AuthPromptField",
  "GeneratedKey",
  "KeyFile",
  "LocalEntry",
  "OtherHost",
  "Recording",
  "VaultHealth",
];

/** The calls in client.ts: command name and the names of what is passed. */
const calls = new Map<string, string[] | null>();
const client = ts.createSourceFile("client.ts", clientSource, ts.ScriptTarget.Latest, true);
(function walk(n: ts.Node) {
  if (ts.isCallExpression(n) && n.expression.getText() === "invoke") {
    const [name, args] = n.arguments;
    if (name && ts.isStringLiteral(name))
      calls.set(
        name.text,
        !args
          ? []
          : ts.isObjectLiteralExpression(args)
            ? args.properties.map((p) => p.name?.getText() ?? "").sort()
            : null, // raw bytes
      );
  }
  n.forEachChild(walk);
})(client);

/** Whether a TypeScript type can hold what the Rust type turns into. Unknown names pass. */
function fits(rustType: string, tsType: string): boolean {
  const option = /^Option<(.+)>$/s.exec(rustType);
  const choices = tsType.split("|").map((t) => t.trim());
  if (option) return choices.includes("null") && fits(option[1] as string, tsType);
  const plain = choices.filter((t) => t !== "null");
  if (/^(String|&'static str|PathBuf)$/.test(rustType))
    // A named type or a list of quoted words is a narrower string.
    return plain.every((t) => t === "string" || /^["A-Z]/.test(t));
  if (/^([ui](8|16|32|64|size)|f32|f64)$/.test(rustType)) return plain.join() === "number";
  if (rustType === "bool") return plain.join() === "boolean";
  if (/^(Vec<|\[)/.test(rustType)) return /\[\]$|^Array<|^\[/.test(plain.join());
  return true;
}

it("the page calls exactly the commands that exist, with the arguments they take", () => {
  const list = /generate_handler!\[([^\]]*)\]/.exec(rust)?.[1] ?? "";
  const registered = parts(list).map((c) => c.split("::").at(-1));
  expect(registered.sort()).toEqual([...commands.keys()].sort());
  expect(commands.size).toBeGreaterThan(70);
  expect([...calls.keys()].sort()).toEqual([...commands.keys()].sort());
  for (const [name, args] of calls)
    if (args) expect({ [name]: args }).toEqual({ [name]: commands.get(name) });
});

it("shared types have the same fields on both sides", () => {
  const compared: string[] = [];
  for (const [name, fields] of structs) {
    const other = interfaces.get(ALIAS[name] ?? name);
    if (!other) continue;
    compared.push(name);
    expect.soft([...other.keys()].sort(), name).toEqual([...fields.keys()].sort());
    for (const [field, { type }] of fields) {
      const { type: tsType, optional } = other.get(field) ?? { type: "missing", optional: false };
      const mayBeMissing = optional && received.has(name);
      const ok = fits(type, mayBeMissing ? `${tsType} | null` : tsType);
      expect.soft(ok, `${name}.${field}: ${type} against ${tsType}`).toBe(true);
    }
  }
  // A new type on the Rust side has to be written down in types.ts, or here.
  const dtos = [...rust.matchAll(/struct (\w+)Dto\b/g)].map((m) => m[1] as string);
  const missing = dtos.filter((d) => !compared.includes(d) && !WRITTEN_IN_PLACE.includes(d));
  expect(missing).toEqual([]);
  expect(compared.length).toBeGreaterThanOrEqual(24);
});

it("each kind of answer, event and issue has the same fields on both sides", () => {
  const compared: string[] = [];
  for (const m of rust.matchAll(
    /#\[serde\(([^\]]*tag = "(\w+)"[^\]]*)\)\]\s*(?:pub(?:\(crate\))?\s+)?enum\s+(\w+?)(?:Dto)?\s*\{/g,
  )) {
    const [, options = "", tag = "", name = ""] = m;
    const union = unions.get(name);
    if (!union) continue;
    compared.push(name);
    const ours = new Map<string, string[]>();
    for (const variant of parts(inside(rust, m.index + m[0].length - 1))) {
      const bare = variant.replace(/#\[[^\]]*\]\s*/g, "");
      const body = bare.indexOf("{");
      const title = (body < 0 ? bare : bare.slice(0, body)).trim();
      const first = title.charAt(0).toLowerCase() + title.slice(1);
      const snake = first.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`);
      const camelFields = /camelCase/.test(variant.slice(0, variant.indexOf(title)));
      ours.set(
        options.includes("camelCase") ? first : snake,
        body < 0
          ? []
          : parts(inside(variant, variant.indexOf("{", variant.indexOf(title))))
              .map((f) => {
                const plain = nameAndType(f)[0];
                return /rename = "([^"]+)"/.exec(f)?.[1] ?? (camelFields ? camel(plain) : plain);
              })
              .sort(),
      );
    }
    const theirs = new Map<string, string[]>();
    for (const t of union) {
      const members = t.members.filter(ts.isPropertySignature);
      const kind = members.find((p) => p.name.getText() === tag)?.type?.getText();
      theirs.set(
        JSON.parse(kind ?? '""'),
        members
          .map((p) => p.name.getText())
          .filter((n) => n !== tag)
          .sort(),
      );
    }
    // The page makes these two itself: output arrives as raw bytes, not as JSON.
    if (name === "TerminalEvent") for (const own of ["data", "reconnected"]) theirs.delete(own);
    expect.soft(Object.fromEntries(theirs), name).toEqual(Object.fromEntries(ours));
  }
  expect(compared.sort()).toEqual([
    "ConnectResult",
    "EditEvent",
    "HostKeyIssue",
    "NewCredentialInput",
    "ServerLook",
    "TerminalEvent",
  ]);
});
