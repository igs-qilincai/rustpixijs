#!/usr/bin/env bash
# Fetches the pinned PixiJS sources, which the acceptance lists and the visual tests are checked
# against, into the ignored directory `reference/pixijs`. Does nothing when they are already there.
# RPIXI_REFERENCE_DIR replaces `reference`, as it does for the harness.
set -euo pipefail

url=https://github.com/pixijs/pixijs.git
tag=v8.24.0
commit=faa85b9db4656c4cfcca7ad21a2d0049b18ff85b

directory="${RPIXI_REFERENCE_DIR:-"$(dirname "${BASH_SOURCE[0]}")/../reference"}"
target="$directory/pixijs"

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

# Without the ceiling, git would look for a repository in the parent directories as well.
commit_of() {
    GIT_CEILING_DIRECTORIES="$(cd "$1/.." && pwd -P)" git -C "$1" rev-parse --verify --quiet HEAD
}

if [[ -e "$target" ]]; then
    found="$(commit_of "$target")" || fail "$target is not a git checkout. Move it away and run this again."
    [[ "$found" == "$commit" ]] ||
        fail "$target is at $found, expected $commit ($tag). Move it away and run this again."
    changes="$(git -C "$target" status --porcelain --untracked-files=all)"
    [[ -z "$changes" ]] || fail "$target has local changes, so it is no reference:" "$changes"
    echo "PixiJS $tag is already in place."
    exit 0
fi

mkdir -p "$directory"
download="$(mktemp -d "$directory/.fetch-XXXXXX")"
trap 'rm -rf "$download"' EXIT

echo "Fetching PixiJS $tag ..."
git -c advice.detachedHead=false clone --quiet --depth 1 --branch "$tag" "$url" "$download/pixijs"
found="$(commit_of "$download/pixijs")"
[[ "$found" == "$commit" ]] || fail "$tag is now $found, expected $commit. Refusing to use it."
mv "$download/pixijs" "$target"
echo "PixiJS $tag is in $target."
