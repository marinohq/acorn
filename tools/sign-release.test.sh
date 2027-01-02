#!/usr/bin/env bash
# Plays the attacks on an update against sign-release.sh, with keys made for this run.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
fail() {
  echo "FAIL: $1" >&2
  exit 1
}
key() { printf 'right\nright\n' | minisign -G -f -p "$work/$1.pub" -s "$work/$1.key" >/dev/null 2>&1; }
files() {
  rm -rf "$work/files" && mkdir "$work/files"
  for f in Acorn.SSH_1.2.3_amd64.AppImage Acorn.SSH_1.2.3_aarch64.AppImage \
    Acorn.SSH_1.2.3_x64-setup.exe Acorn.SSH_universal.app.tar.gz; do echo "$f" >"$work/files/$f"; done
}
sign() { # key, password, tag
  UPDATE_KEY=$(cat "$work/$1.key") UPDATE_KEY_PASSWORD=$2 \
    "$here/sign-release.sh" "$work/files" "$3" "$work/ours.pub" >"$work/out" 2>&1
}
key ours
key other

files
sign ours right v1.2.3 || fail "signing: $(cat "$work/out")"
list="$work/files/latest.json"
[ "$(jq -r .version "$list")" = 1.2.3 ] || fail "version"
[ "$(jq '.platforms | length' "$list")" = 5 ] || fail "platforms"
jq -r '.platforms["linux-x86_64"].signature' "$list" | base64 -d >"$work/sig"
app="$work/files/Acorn.SSH_1.2.3_amd64.AppImage"
minisign -V -q -p "$work/ours.pub" -m "$app" -x "$work/sig" || fail "a good file is refused"
grep -q "$(printf '\tversion:1.2.3')$" "$work/sig" || fail "the version isn't signed"

sed 's/version:1.2.3/version:9.9.9/' "$work/sig" >"$work/forged"
minisign -V -q -p "$work/ours.pub" -m "$app" -x "$work/forged" 2>/dev/null && fail "another version can be claimed"
echo more >>"$app"
minisign -V -q -p "$work/ours.pub" -m "$app" -x "$work/sig" 2>/dev/null && fail "a changed file passes"

files
sign other right v1.2.3 && fail "a foreign key signs"
sign ours wrong v1.2.3 && fail "a wrong password signs"
# shellcheck disable=SC2016 # the text is the attack, and must not be expanded
sign ours right 'v1.2.3$(touch pwned)' && fail "a strange tag is accepted"
echo two >"$work/files/Evil_amd64.AppImage"
sign ours right v1.2.3 && fail "a second file for one platform is accepted"
[ ! -e "$work/files/latest.json" ] || fail "a list was written although signing failed"
grep -rqF "$(sed -n 2p "$work/ours.key")" "$work/files" "$work/out" && fail "the key is in the output"

# The key is changed: signed with the one that installed apps know, whatever is in the secret.
files
cp "$work/ours.pub" "$work/other.before.pub"
mv "$work/ours.pub" "$work/old.pub" && cp "$work/other.pub" "$work/ours.pub"
cp "$work/old.pub" "$work/ours.before.pub"
sign ours right v1.2.3 || fail "the release that brings a new key: $(cat "$work/out")"
files
sign other right v1.2.3 && fail "the new key signs before installed apps know it"
echo "ok: signing and its attacks"
