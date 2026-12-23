#!/usr/bin/env bash
# Hook pre-commit leggero: solo fmt check (veloce). Il controllo completo
# resta scripts/check.sh prima del push e la CI dopo.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p .git/hooks
cat > .git/hooks/pre-commit <<'HOOK'
#!/usr/bin/env bash
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"
cargo fmt --check
HOOK
chmod +x .git/hooks/pre-commit
echo "hook pre-commit installato (cargo fmt --check)"
