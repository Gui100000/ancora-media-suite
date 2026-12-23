#!/usr/bin/env bash
# Controllo unico pre-push: stessa sequenza della CI, fail-fast.
# Uso: scripts/check.sh [--full]   (--full aggiunge check Android/Windows)
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

echo "== toolchain =="
rustc --version; cargo --version
echo "== fmt =="
cargo fmt --check
echo "== clippy =="
cargo clippy --workspace --all-targets -- -D warnings
echo "== test =="
cargo test --workspace
if command -v cargo-deny >/dev/null 2>&1; then
  echo "== cargo-deny =="
  cargo deny check advisories licenses bans sources
else
  echo "== cargo-deny non installato in locale: lo esegue la CI (job supply-chain) =="
fi
if [ "${1:-}" = "--full" ]; then
  echo "== check core Android =="
  cargo check -p core-project -p core-media --target aarch64-linux-android
  echo "== check workspace Windows MSVC =="
  cargo check --workspace --target x86_64-pc-windows-msvc
fi
echo "CHECK OK"
