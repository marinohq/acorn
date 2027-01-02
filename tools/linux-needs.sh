#!/usr/bin/env bash
# Fails when a Linux package needs a newer glibc than the oldest systems we promise have:
# Ubuntu 22.04 has 2.35, Debian 12 has 2.36. Takes .deb files, .tar.gz files and programs.
# A .deb also has to ask for that glibc itself, so that an older system refuses it.
set -euo pipefail
promised=2.35

[ $# -gt 0 ] || {
  echo "usage: tools/linux-needs.sh <file>..." >&2
  exit 2
}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
bad=0 seen=0
for file in "$@"; do
  seen=$((seen + 1))
  out="$work/$seen"
  mkdir -p "$out"
  case "$file" in
    *.deb)
      dpkg-deb -x "$file" "$out"
      # Or an older system installs it, and the app then doesn't start.
      depends=$(dpkg-deb -f "$file" Depends)
      # As an entry of its own: "libc6 (>= 2.35) | libc6" would be content with any.
      if ! tr ',' '\n' <<<"$depends" | sed 's/^ *//; s/ *$//' | grep -qxF "libc6 (>= $promised)"; then
        echo "$(basename "$file") doesn't ask for libc6 $promised. It asks for: $depends" >&2
        bad=1
      fi
      ;;
    *.tar.gz) tar -xzf "$file" -C "$out" ;;
    *) cp "$file" "$out/" ;;
  esac
  programs=0
  while IFS= read -r program; do
    needs=$(objdump -T "$program" 2>/dev/null | grep -oE 'GLIBC_[0-9.]+' | sed 's/GLIBC_//' | sort -Vu | tail -n 1) || true
    [ -n "$needs" ] || continue
    programs=$((programs + 1))
    if [ "$(printf '%s\n' "$needs" "$promised" | sort -V | tail -n 1)" = "$promised" ]; then
      echo "ok: $(basename "$program") needs glibc $needs"
    else
      echo "$(basename "$program") needs glibc $needs, but we promise $promised: $file" >&2
      bad=1
    fi
  done < <(find "$out" -type f -perm -u+x)
  if [ "$programs" -eq 0 ]; then
    echo "No program found in $file" >&2
    bad=1
  fi
done
exit "$bad"
