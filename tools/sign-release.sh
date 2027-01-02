#!/usr/bin/env bash
# Signs the files the app can update itself with, and writes latest.json, which names them.
# Runs in a job of its own, with the key and nothing of ours or of our dependencies: only bash,
# coreutils, jq and minisign. See docs/release-signing.md.
#
#   UPDATE_KEY           the encrypted minisign key, as the file is
#   UPDATE_KEY_PASSWORD  its password
#   usage: tools/sign-release.sh <folder with the files> <tag, such as v1.2.3> <public key file>
set -euo pipefail
umask 077

[ $# -eq 3 ] || {
  echo "usage: tools/sign-release.sh <folder> <tag> <public key file>" >&2
  exit 2
}
folder=$1 tag=$2 public=$(realpath "$3")
# While the key is changed, one release is signed with the one that installed apps know.
[ ! -e "${public%.pub}.before.pub" ] || public=${public%.pub}.before.pub
version=${tag#v}
[[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$ ]] || {
  echo "Not a version tag: $tag" >&2
  exit 1
}
: "${UPDATE_KEY:?}" "${UPDATE_KEY_PASSWORD:?}"

# In memory where the system has such a place, and gone when this ends.
secret=$(mktemp -d -p "$([ -w /dev/shm ] && echo /dev/shm || echo "${TMPDIR:-/tmp}")")
trap 'rm -rf "$secret"' EXIT
printf '%s\n' "$UPDATE_KEY" >"$secret/key"
password=$UPDATE_KEY_PASSWORD
unset UPDATE_KEY UPDATE_KEY_PASSWORD

cd "$folder"
# What the updater asks for, and the one file that fits. Linux packages (.deb, .rpm) are updated by
# hand or by the package manager.
declare -A files=(
  ["linux-x86_64"]="*_amd64.AppImage"
  ["linux-aarch64"]="*_aarch64.AppImage"
  ["windows-x86_64"]="*_x64-setup.exe"
  ["darwin-x86_64"]="*.app.tar.gz"
  ["darwin-aarch64"]="*.app.tar.gz"
)
platforms='{}'
for platform in "${!files[@]}"; do
  mapfile -t found < <(compgen -G "${files[$platform]}" || true)
  [ "${#found[@]}" -eq 1 ] || {
    echo "$platform: expected one ${files[$platform]}, found ${#found[@]}" >&2
    exit 1
  }
  file=${found[0]}
  # The version is part of what is signed. Or somebody could offer an old release, with holes
  # that are known by now, as if it were the newest.
  printf '%s\n' "$password" |
    minisign -S -s "$secret/key" -m "$file" -x "$secret/sig" \
      -t "$(printf 'timestamp:%s\tfile:%s\tversion:%s' "$(date +%s)" "$file" "$version")" >/dev/null 2>"$secret/err" || {
    echo "Could not sign $file. Is the password right?" >&2
    exit 1
  }
  # With the key that is in the app. A wrong pair is found here, not by people who can't update.
  minisign -V -q -p "$public" -m "$file" -x "$secret/sig" >/dev/null 2>&1 || {
    echo "$file is signed with a key that doesn't belong to $(basename "$public")" >&2
    exit 1
  }
  platforms=$(jq --arg p "$platform" --arg s "$(base64 -w0 "$secret/sig")" \
    --arg u "https://github.com/marinohq/acorn/releases/download/$tag/$file" \
    '.[$p] = {signature: $s, url: $u}' <<<"$platforms")
  echo "signed: $platform $file"
done
jq -n --arg v "$version" --arg d "$(date -u +%Y-%m-%dT%H:%M:%SZ)" --argjson p "$platforms" \
  '{version: $v, pub_date: $d, platforms: $p}' >latest.json
