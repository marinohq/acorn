#!/usr/bin/env bash
# Makes throwaway keys with update-key.sh in a made-up repository, and plays what can go wrong.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'chmod -R u+w "$work"; rm -rf "$work"' EXIT
public=$work/repo/apps/desktop/src-tauri/update.pub
fail() {
  echo "FAIL: $1" >&2
  exit 1
}
new() {
  rm -rf "$work/repo" "$work/one" "$work/two"
  mkdir -p "$work/repo/tools" "$(dirname "$public")" "$work/one" "$work/two"
  cp "$here/update-key.sh" "$work/repo/tools/"
}
make() { printf '%s\n%s\n' "$1" "$1" | "$work/repo/tools/update-key.sh" "$work/one" "$work/two" >"$work/out" 2>&1; }
empty() { [ -z "$(ls -A "$work/one" "$work/two" | grep -v : || true)" ] && [ ! -e "$public" ]; }

new
make "a long password" || fail "making a key: $(cat "$work/out")"
cmp "$work/one/acorn-update.key" "$work/two/acorn-update.key" || fail "the copies differ"
[ "$(stat -c %a "$work/two/acorn-update.key")" = 600 ] || fail "others can read the key"
cmp "$work/one/acorn-update.pub" "$public" || fail "the public key isn't in the app"
grep -qF "$(sed -n 2p "$work/one/acorn-update.key")" "$work/out" && fail "the key was shown"

rm "$work"/one/* "$work"/two/*
before=$(sha256sum "$public")
make "a long password" && fail "a second key replaces the one that installed apps trust"
[ "$before" = "$(sha256sum "$public")" ] || fail "the public key was changed"

new
make "" && fail "an empty password is accepted"
empty || fail "a key with an empty password stayed"

new
mkfifo "$work/typed"
"$work/repo/tools/update-key.sh" "$work/one" "$work/two" <"$work/typed" >"$work/out" 2>&1 &
exec 3>"$work/typed"
kill -TERM $!
exec 3>&-
wait $! && fail "a run that was stopped ends well"
empty || fail "a run that was stopped left a key"

new
touch "${public%.pub}.before.pub"
make "a long password" || fail "making the next key"
grep -q "gh secret set" "$work/out" && fail "it says to replace the old key's secret too early"

new
chmod 500 "$work/two"
if [ "$(id -u)" -ne 0 ]; then
  make "a long password" && fail "a copy that can't be written is no error"
  empty || fail "half a key stayed after a failure"
fi
echo "ok: making a key, and what can go wrong"
