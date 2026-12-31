#!/usr/bin/env bash
# Checks everything a push of a ref would publish against the rules in PLAN.md 6.2.
#
#   scripts/prepush-check.sh [ref]
#
# The ref defaults to main, and its whole history is checked. Files that cannot be searched, such as
# images, must be listed in scripts/prepush-allow.txt.
# Run it from inside the repository. Exit status: 0 clean, 1 violations, 2 the check could not run.
set -euo pipefail

if ! command -v node >/dev/null; then
    echo "prepush-check: node is required" >&2
    exit 2
fi
exec node "$(dirname "${BASH_SOURCE[0]}")/prepush-check.mjs" "$@"
