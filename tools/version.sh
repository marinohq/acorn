#!/usr/bin/env bash
# The version stands in three files. Fails when they differ, or when a release tag (v1.2.3) says another one.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo_version() { sed -n 's/^version = "\(.*\)"$/\1/p' "$1" | head -n 1; }
core=$(cargo_version Cargo.toml)
desktop=$(cargo_version apps/desktop/src-tauri/Cargo.toml)
page=$(sed -n 's/^  "version": "\(.*\)",$/\1/p' apps/desktop/package.json)

if [ -z "$core" ] || [ "$core" != "$desktop" ] || [ "$core" != "$page" ]; then
  echo "Versions differ: Cargo.toml $core, src-tauri/Cargo.toml $desktop, package.json $page" >&2
  exit 1
fi
tag=${1:-}
if [ -n "$tag" ] && [ "$tag" != "v$core" ]; then
  echo "The tag is $tag, but the version is $core" >&2
  exit 1
fi
echo "$core"
