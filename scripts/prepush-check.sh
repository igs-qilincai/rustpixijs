#!/usr/bin/env bash
# Checks everything a push of a ref would publish against the rules in PLAN.md 6.2.
#
#   scripts/prepush-check.sh [ref]
#
# The ref defaults to main, and its whole history is checked. Files that cannot be searched, such as
# images, must be listed in scripts/prepush-allow.txt.
# Run it from inside the repository. Exit status: 0 clean, 1 violations, 2 the check could not run.
#
# Known limits, left to the reviewer:
# - Pixels, compressed content of listed files and metadata of images other than PNG, JPEG and WebP are not read.
# - Outside data URIs, embedded data is found from 64 bytes on, or 128 for hex on several lines. Hex dumps with
#   spaces, numbers above 255, lists broken up by comments or brackets, strings that each end in an escaped
#   newline and data in commit messages are not recognized. Base64 is reported, not decoded.
# - Passwords without a known format and mailboxes written like "name [at] host" are not found.
# - Each rule reports at most 20 places per file, except for the denylist.
# - The history is not compared with the published one; the pre-push hook does that. git skips the hook with
#   --no-verify or when core.hooksPath is set.
# - A small hand-written atlas in a multi-line string looks like a Spine export, and nothing in the format tells
#   them apart. In tests, write it on one line with \n: "page.png\nsize: 64,64\nfilter: Linear,Linear\n...".
set -euo pipefail

if ! command -v node >/dev/null; then
    echo "prepush-check: node is required" >&2
    exit 2
fi
exec node "$(dirname "${BASH_SOURCE[0]}")/prepush-check.mjs" "$@"
