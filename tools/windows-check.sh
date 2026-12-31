#!/bin/sh
# Type-checks and lints the core crates and acorn-tui for Windows, as strictly as CI, inside the dev container.
# Finds code that only compiles on Linux. It can't run anything: nothing is linked, and C parts
# (SQLite, crypto) are replaced by empty objects because no Windows C compiler is needed for this.
set -eu

target=x86_64-pc-windows-gnu
# Kept in the build-cache volume, so the next run only looks at what changed.
work=${CARGO_TARGET_DIR:-/target}/windows-check
mkdir -p "$work"

rustup target add "$target"

cat >"$work/cc" <<'CC'
#!/bin/sh
# Answers the questions build scripts ask, and writes an empty file where an object is wanted.
out=
prev=
for a in "$@"; do
  case "$a" in
    -E) echo "clang"; exit 0 ;;
    --version) echo "clang version 99 (stand-in)"; exit 0 ;;
  esac
  [ "$prev" = "-o" ] && out=$a
  prev=$a
done
[ -z "$out" ] || : >"$out"
CC
cat >"$work/ar" <<'AR'
#!/bin/sh
# ar <flags> <archive> <objects…>
for a in "$@"; do
  case "$a" in *.a | *.lib) : >"$a"; exit 0 ;; esac
done
AR
chmod +x "$work/cc" "$work/ar"

env CC_x86_64_pc_windows_gnu="$work/cc" CXX_x86_64_pc_windows_gnu="$work/cc" \
  AR_x86_64_pc_windows_gnu="$work/ar" AWS_LC_SYS_PREBUILT_NASM=1 CARGO_TARGET_DIR="$work/target" CARGO_INCREMENTAL=0 \
  cargo clippy --workspace --all-targets --locked --keep-going --target "$target" -- -D warnings
