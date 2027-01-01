#!/usr/bin/env bash
# What building the Linux packages takes, for a bare Ubuntu 22.04 container. Packages run on the system they were
# built on and on newer ones, so they are built on the oldest one we promise. Runs as root, in CI only.
set -euo pipefail

export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install -y --no-install-recommends \
  build-essential ca-certificates curl file git pkg-config wget xdg-utils xz-utils \
  libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libssl-dev patchelf rpm

# rust-toolchain.toml pins the compiler; rustup installs it on first use.
version=1.28.2
case "$(uname -m)" in
  x86_64) sum=20a06e644b0d9bd2fbdbfd52d42540bdde820ea7df86e92e533c073da0cdd43c ;;
  aarch64) sum=e3853c5a252fca15252d07cb23a1bdd9377a8c6f3efa01531109281ae47f841c ;;
  *)
    echo "No rustup known for $(uname -m)" >&2
    exit 1
    ;;
esac
init=$(mktemp -d)/rustup-init
curl -fsSL --retry 3 -o "$init" "https://static.rust-lang.org/rustup/archive/$version/$(uname -m)-unknown-linux-gnu/rustup-init"
echo "$sum  $init" | sha256sum -c -
chmod +x "$init"
"$init" -y --no-modify-path --profile minimal --default-toolchain none
bin="${CARGO_HOME:-$HOME/.cargo}/bin"
if [ -n "${GITHUB_PATH:-}" ]; then
  echo "$bin" >>"$GITHUB_PATH"
fi
