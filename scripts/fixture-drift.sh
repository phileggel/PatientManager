#!/usr/bin/env bash
# fixture-drift.sh — the regenerated codec fixtures are the committed ones (IFC-041).
#
# Fails on a committed fixture whose content moved, and on a generated file never
# committed. A PDF's content is left out (IFC-064: its bytes differ on every save),
# a PDF never committed is not.
#
# Use: bash scripts/fixture-drift.sh   (run by the Codec Gate, after the regeneration)
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"
fixtures=src-tauri/tests/fixtures

failed=0
if ! git diff --exit-code -- "$fixtures/" ":(exclude,glob)$fixtures/**/*.pdf"; then
    echo "❌ regenerating changed the fixtures above: commit them, or fix the generator" >&2
    failed=1
fi
# No --exclude-standard: a fixture that .gitignore hides is not committed either.
uncommitted=$(git ls-files --others -- "$fixtures/")
if [ -n "$uncommitted" ]; then
    echo "❌ generated and never committed:" >&2
    echo "$uncommitted" >&2
    failed=1
fi
[ "$failed" -eq 0 ] || exit 1
echo "✅ the regenerated fixtures are the committed ones"
