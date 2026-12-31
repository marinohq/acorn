// Builds acorn-tui and puts it where Tauri looks for programs to ship inside the installer.
// Runs as part of `pnpm bundle`; Tauri sets the TAURI_ENV_* variables.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "../../..");
const out = join(root, "apps/desktop/src-tauri/binaries");
const run = (program, args) => execFileSync(program, args, { cwd: root, stdio: "inherit" });
const read = (program, args) => execFileSync(program, args, { cwd: root, encoding: "utf8" });

const debug = process.env.TAURI_ENV_DEBUG === "true";
const host = read("rustc", ["-vV"]).match(/^host: (.+)$/m)[1];
const wanted = process.env.TAURI_ENV_TARGET_TRIPLE || host;
const meta = JSON.parse(read("cargo", ["metadata", "--no-deps", "--format-version=1"]));

// Both programs ship in one installer, under one number.
const { version } = JSON.parse(readFileSync(join(root, "apps/desktop/package.json"), "utf8"));
const cli = meta.packages.find((p) => p.name === "acorn-tui").version;
if (cli !== version) throw new Error(`acorn-tui is ${cli}, the app is ${version}`);

function build(target) {
  const ext = target.includes("windows") ? ".exe" : "";
  const args = ["build", "--locked", "-p", "acorn-tui"];
  if (!debug) args.push("--release");
  if (target !== host) args.push("--target", target);
  run("cargo", args);
  const file = join(out, `acorn-tui-${target}${ext}`);
  const dir = target === host ? "" : target;
  const profile = debug ? "debug" : "release";
  copyFileSync(join(meta.target_directory, dir, profile, `acorn-tui${ext}`), file);
  return file;
}

mkdirSync(out, { recursive: true });
if (wanted === "universal-apple-darwin") {
  const parts = ["aarch64-apple-darwin", "x86_64-apple-darwin"].map(build);
  run("lipo", ["-create", "-output", join(out, `acorn-tui-${wanted}`), ...parts]);
} else {
  build(wanted);
}
