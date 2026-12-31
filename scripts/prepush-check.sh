#!/usr/bin/env bash
# Checks everything a push of a ref would publish against the rules in PLAN.md 6.2.
#
#   scripts/prepush-check.sh [ref] [published-commit]
#
# The ref defaults to main. Its whole history is always checked; the second argument only limits the
# list of images to review by eye to those added since that commit.
# Run it from inside the repository. Exit status: 0 clean, 1 violations, 2 the check could not run.
set -euo pipefail

if ! command -v node >/dev/null; then
    echo "prepush-check: node is required" >&2
    exit 2
fi
exec node "$(dirname "${BASH_SOURCE[0]}")/prepush-check.mjs" "$@"
