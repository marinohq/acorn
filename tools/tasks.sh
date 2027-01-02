#!/bin/sh
# Tasks that run INSIDE the dev container. Call via ./dev, not directly.
set -eu

# Every script, as in .github/workflows/lint.yml.
SHELL_FILES="dev .githooks/pre-commit .githooks/commit-msg .githooks/pre-push $(find . -type f -name '*.sh' -not -path './.git/*' -not -path '*/node_modules/*' -not -path '*/target/*' -not -path './localspace/*' | sort | tr '\n' ' ')"

step() { printf '\n\033[1m==> %s\033[0m\n' "$*"; }

fmt() {
  step "format"
  cargo fmt --all
  cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml --all
  taplo fmt
  # shellcheck disable=SC2086
  shfmt -w $SHELL_FILES
}

fmt_check() {
  step "format check"
  cargo fmt --all --check
  cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml --all --check
  taplo fmt --check
  # shellcheck disable=SC2086
  shfmt -d $SHELL_FILES
}

lint() {
  step "clippy"
  cargo clippy --workspace --all-targets --locked -- -D warnings
  step "shellcheck"
  # shellcheck disable=SC2086
  shellcheck $SHELL_FILES
  step "typos"
  typos
  step "unused deps"
  cargo machete
}

deny() {
  step "cargo deny (advisories, licenses, bans, sources)"
  cargo deny --locked check
  step "cargo deny (desktop app)"
  cargo deny --manifest-path apps/desktop/src-tauri/Cargo.toml --config deny.toml --locked check
}

test_() {
  step "tests"
  if [ "${1:-}" = "--unit" ]; then
    shift
    cargo nextest run --workspace --locked --no-tests=pass -E 'not binary(/integration|interop/)' "$@"
  else
    cargo nextest run --workspace --locked --no-tests=pass "$@"
  fi
}

# Lines no test reaches in the crates that guard secrets. Raise the floors, never lower them.
coverage() {
  step "coverage"
  rustup component add llvm-tools
  cargo binstall --no-confirm --locked cargo-llvm-cov@0.9.4
  # Its own build, thrown away with the container.
  export CARGO_TARGET_DIR=/tmp/coverage CARGO_PROFILE_DEV_DEBUG=0
  cargo llvm-cov nextest --locked -p core-vault --show-missing-lines --summary-only --fail-under-lines 90
  cargo llvm-cov nextest --locked -p core-ssh --show-missing-lines --summary-only --fail-under-lines 90
}

task=${1:-}
[ $# -gt 0 ] && shift
case "$task" in
  fmt) fmt ;;
  fmt-check) fmt_check ;;
  lint) lint ;;
  deny) deny ;;
  test) test_ "$@" ;;
  coverage) coverage ;;
  ci)
    fmt_check
    lint
    deny
    test_ --profile ci "$@"
    ;;
  *)
    echo "tasks.sh: unknown task '$task'" >&2
    exit 2
    ;;
esac
