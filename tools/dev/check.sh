#!/usr/bin/env bash
# Formats the code, then lints and tests the whole workspace. Only problems are
# printed: no output and exit status 0 mean that everything passed.
set -uo pipefail
cd "$(dirname "$0")/../.." || exit 1
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
failed=0

cargo fmt --all || { echo "FAILED: cargo fmt"; failed=1; }

# The language files: keys, placeholders, data keys and glossary links.
python3 tools/dev/check_lang.py || { echo "FAILED: check_lang.py"; failed=1; }

out=$(timeout 500 cargo clippy -q --workspace --all-targets -- -D warnings 2>&1)
status=$?
if [ "$status" -ne 0 ]; then
    printf '%s\n' "$out" | head -30
    echo "FAILED: clippy, exit status $status (124 is a timeout)"
    failed=1
fi

out=$(timeout 1800 cargo test -q --workspace --no-fail-fast 2>&1)
status=$?
if [ "$status" -ne 0 ]; then
    printf '%s\n' "$out" | grep -E -A8 'panicked|^error|FAILED' | cut -c1-400 | head -50
    echo "FAILED: tests, exit status $status (124 is a timeout)"
    failed=1
fi

exit "$failed"
