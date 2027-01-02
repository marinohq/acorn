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
  [ ! -e "$folder/$name" ] && [ ! -L "$folder/$name" ] || { echo "$folder has a key already. Nothing was changed." >&2 && exit 1; }
  case "$(realpath "$folder")/" in "$root"/*)
    echo "$folder is inside the repository. The key must never get near it." >&2
    exit 1
    ;;
  esac
done
[ "$(realpath "$1")" != "$(realpath "$2")" ] || { echo "Choose two different places." >&2 && exit 1; }

echo "Choose a long password, and keep it in your password manager, not beside the key."
minisign -G -p "$1/acorn-update.pub" -s "$1/$name"
cp "$1/$name" "$1/acorn-update.pub" "$2/"
cmp "$1/$name" "$2/$name"
cp "$1/acorn-update.pub" "$root/apps/desktop/src-tauri/update.pub"
chmod 644 "$root/apps/desktop/src-tauri/update.pub"
cat <<END

Two copies exist. Keep them in different places. Next, still by yourself:

  gh secret set UPDATE_KEY --env release --repo marinohq/acorn < "$1/$name"
  gh secret set UPDATE_KEY_PASSWORD --env release --repo marinohq/acorn

The second one asks for the password. Then commit apps/desktop/src-tauri/update.pub (it is public).
END
