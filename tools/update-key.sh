#!/usr/bin/env bash
# Makes the key that signs updates. For the maintainer, once, on their own computer, best offline.
# The key never leaves it unencrypted, is never shown, and is written to two places you choose.
set -euo pipefail
umask 077
[ $# -eq 2 ] || {
  echo "usage: tools/update-key.sh <folder on the first stick> <folder on the second stick>" >&2
  exit 2
}
command -v minisign >/dev/null || {
  echo "Install minisign first (dnf, apt or brew install minisign)." >&2
  exit 1
}
root=$(cd "$(dirname "$0")/.." && pwd -P) # as realpath below: /home can be a link
name=acorn-update.key
for folder in "$@"; do
  [ -d "$folder" ] || { echo "No such folder: $folder" >&2 && exit 1; }
  if [ -e "$folder/$name" ] || [ -L "$folder/$name" ]; then
    echo "$folder has a key already. Nothing was changed." >&2
    exit 1
  fi
  case "$(realpath "$folder")/" in "$root"/*)
    echo "$folder is inside the repository. The key must never get near it." >&2
    exit 1
    ;;
  esac
done
[ "$(realpath "$1")" != "$(realpath "$2")" ] || { echo "Choose two different places." >&2 && exit 1; }
public=$root/apps/desktop/src-tauri/update.pub
if [ -e "$public" ] || [ -L "$public" ]; then
  echo "There is a key already, and installed apps trust only that one. To change it, read" >&2
  echo "docs/release-signing.md first. Nothing was changed." >&2
  exit 1
fi

# Half a key on a stick would look like a copy. What this run made goes if it can't finish.
try=$(mktemp -d)
made=("$1/$name" "$1/acorn-update.pub" "$2/$name" "$2/acorn-update.pub" "$public")
for file in "${made[@]}"; do
  if [ -e "$file" ] || [ -L "$file" ]; then
    echo "$file is there already. Nothing was changed." >&2
    exit 1
  fi
done
finished=
ended() {
  rm -rf "$try"
  [ "$finished" ] || rm -f "${made[@]}"
}
trap ended EXIT
trap 'exit 130' INT TERM HUP

echo "Choose a long password, and keep it in your password manager, not beside the key."
minisign -G -p "$1/acorn-update.pub" -s "$1/$name"
echo test >"$try/file"
if echo | minisign -S -s "$1/$name" -m "$try/file" -x "$try/sig" >/dev/null 2>&1; then
  echo "The password is empty, so anybody with a stick could sign. Start again with a long one." >&2
  exit 1
fi
cp "$1/$name" "$1/acorn-update.pub" "$2/"
# Really on the sticks. Not every system takes names here.
sync "$1/$name" "$2/$name" "$1/acorn-update.pub" "$2/acorn-update.pub" 2>/dev/null || sync
cmp "$1/$name" "$2/$name"
cp "$1/acorn-update.pub" "$public"
chmod 644 "$public"
finished=1
if [ -e "${public%.pub}.before.pub" ]; then
  echo
  echo "Two copies exist. Eject both sticks and keep them in different places. GitHub still needs the"
  echo "old key for one release: go on with step 1 of \"Change the key\" in docs/release-signing.md."
  exit 0
fi
cat <<END

Two copies exist. Connect to the network again, and then, still by yourself:

  gh secret set UPDATE_KEY --env release --repo marinohq/acorn < "$1/$name"
  gh secret set UPDATE_KEY_PASSWORD --env release --repo marinohq/acorn

The second one asks for the password. Eject both sticks and keep them in different places. Commit apps/desktop/src-tauri/update.pub (it is public).
END
