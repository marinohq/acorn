// Writes public/third-party.txt: every package that ends up in the app, with its licence text.
// `--tui <file>` writes only what is in acorn-tui, for its own archive.
// MIT, BSD, MPL and the font licence all ask for this. Runs as part of `pnpm bundle`.
import { execFileSync } from "node:child_process";
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const app = join(dirname(fileURLToPath(import.meta.url)), "..");
const read = (program, args) =>
  execFileSync(program, args, {
    cwd: app,
    encoding: "utf8",
    maxBuffer: 1 << 28,
    // On Windows pnpm is a .cmd file, which only a shell can start. The arguments are fixed words.
    shell: process.platform === "win32" && program === "pnpm",
  });

const host = read("rustc", ["-vV"]).match(/^host: (.+)$/m)[1];
const wanted = process.env.TAURI_ENV_TARGET_TRIPLE || host;
const targets =
  wanted === "universal-apple-darwin" ? ["aarch64-apple-darwin", "x86_64-apple-darwin"] : [wanted];

/** Packages compiled into the program: what is used only to build or test it is left out. */
function crates(manifest, target) {
  const args = ["metadata", "--locked", "--format-version=1", "--filter-platform", target];
  const meta = JSON.parse(read("cargo", [...args, "--manifest-path", manifest]));
  const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
  const seen = new Set();
  const queue = meta.resolve.root ? [meta.resolve.root] : [...meta.workspace_default_members];
  while (queue.length) {
    const id = queue.pop();
    if (seen.has(id)) continue;
    seen.add(id);
    for (const d of nodes.get(id).deps)
      if (d.dep_kinds.some((k) => k.kind === null)) queue.push(d.pkg);
  }
  return meta.packages
    .filter((p) => seen.has(p.id) && p.source)
    .map((p) => ({
      name: `${p.name} ${p.version}`,
      license: p.license ?? "see below",
      url: p.repository ?? p.homepage ?? `https://crates.io/crates/${p.name}`,
      dir: dirname(p.manifest_path),
    }));
}

const tui = process.argv[2] === "--tui" ? process.argv[3] : null;
const npm = tui
  ? []
  : Object.values(JSON.parse(read("pnpm", ["licenses", "list", "--prod", "--json"])))
      .flat()
      .flatMap((p) =>
        p.paths.map((dir, i) => ({
          name: `${p.name} ${p.versions[i] ?? p.versions[0]}`,
          license: p.license,
          url: p.homepage ?? `https://www.npmjs.com/package/${p.name}`,
          dir,
        })),
      );

const all = new Map();
for (const target of targets)
  for (const manifest of tui ? ["../tui/Cargo.toml"] : ["src-tauri/Cargo.toml", "../tui/Cargo.toml"])
    for (const p of crates(manifest, target)) all.set(p.name, p);
for (const p of npm) all.set(p.name, p);
const packages = [...all.values()].sort((a, b) => a.name.localeCompare(b.name));

// Many packages share one text; it is printed once, below the names it belongs to.
const texts = new Map();
const without = [];
for (const p of packages) {
  const files = readdirSync(p.dir, { withFileTypes: true }).filter(
    (f) => f.isFile() && /^(licen[cs]e|copying|notice|unlicense|copyright)/i.test(f.name),
  );
  if (!files.length) without.push(p);
  for (const f of files) {
    const text = readFileSync(join(p.dir, f.name), "utf8").replaceAll("\r\n", "\n").trim();
    texts.set(text, [...(texts.get(text) ?? []), p.name]);
  }
}


// Some name their licence and forget its text: the common wording stands in for it.
const mpl = [...texts.keys()].find((t) => /^Mozilla Public License Version 2\.0/i.test(t));
const warranty = readFileSync(join(app, "../../LICENSE-MIT"), "utf8");
const mit = warranty.slice(warranty.indexOf("Permission is hereby granted"));
const wording = (license) => {
  if (/MIT/.test(license)) return `MIT License\n\n${mit}`;
  if (/Apache-2\.0/.test(license)) return readFileSync(join(app, "../../LICENSE-APACHE"), "utf8");
  if (/MPL-2\.0/.test(license) && mpl) return mpl;
  return `The licence is ${license}. Its text is at the address above.`;
};
for (const p of without)
  texts.set(`Copyright the authors of ${p.name}\n${p.url}\n\n${wording(p.license)}`.trim(), [p.name]);

const line = "=".repeat(78);
const out = [
  "Acorn contains the work of many others. Thank you.",
  "Below: every package in the app, then the licence texts.",
  "The source of each package, unchanged, is at the address beside it.",
  "",
  ...packages.map((p) => `${p.name}  ${p.license}  ${p.url}`),
  "",
  ...[...texts].flatMap(([text, names]) => [line, names.join(", "), line, "", text, ""]),
].join("\n");

const file = tui ? resolve(tui) : join(app, "public/third-party.txt");
mkdirSync(dirname(file), { recursive: true });
writeFileSync(file, out);
console.log(
  `${file}: ${packages.length} packages, ${texts.size} texts, ` +
    `${without.length} without a text, ${Math.round(out.length / 1000)} kB`,
);
