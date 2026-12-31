// Rebuilds the bundled lists in community/ from the files next to them. The checks are in
// looks.test.ts (looks) and src-tauri/src/extensions.rs (extensions).
import { readdirSync, readFileSync, writeFileSync } from "node:fs";

for (const kind of ["looks", "extensions"]) {
  const dir = new URL(`../../../community/${kind}/`, import.meta.url);
  const files = readdirSync(dir)
    .filter((f) => f.endsWith(".json") && f !== "index.json")
    .sort();
  const items = files.map((f) => JSON.parse(readFileSync(new URL(f, dir), "utf8")));
  writeFileSync(new URL("index.json", dir), `${JSON.stringify({ [kind]: items })}\n`);
  console.log(`${kind}/index.json: ${items.length}`);
}
