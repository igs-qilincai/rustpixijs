#!/usr/bin/env bash
# Fetches what the acceptance lists, the visual tests and the website demos are checked against into the ignored
# directory `reference`. Everything is pinned and checked against a hash, and nothing is done when it is already
# there. RPIXI_REFERENCE_DIR replaces `reference`, as it does for the harnesses.
#
# usage: scripts/fetch-reference.sh [pixijs] [site] [fonts] [npm]     (default: all of them)
#
#   pixijs  the PixiJS sources, into pixijs/. The visual tests need nothing else
#   site    the demos and images of the PixiJS website, into pixijs-site/. The site declares no license, so they
#           must stay on this machine
#   fonts   replacements for the system fonts the demos ask for, and one for color emoji, into fonts/ (OFL)
#   npm     the packages the demos import, into npm/. No install scripts run. GSAP has its own "no charge"
#           license, so it only serves to run the original demos
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
lock="$root/tests/demos/reference.lock"

pixijs_url=https://github.com/pixijs/pixijs.git
pixijs_tag=v8.24.0
pixijs_commit=faa85b9db4656c4cfcca7ad21a2d0049b18ff85b
site_url=https://raw.githubusercontent.com/pixijs/pixijs.com/4379ea2f46ab764e4b0f4363317d714731b4ebb5
fonts_url=https://raw.githubusercontent.com/google/fonts/d50d12f162efc7bde4ce60f64b03949c56c9f317
# Tag Sans2.004.
cjk_url=https://raw.githubusercontent.com/notofonts/noto-cjk/523d033d6cb47f4a80c58a35753646f5c3608a78
emoji_url=https://raw.githubusercontent.com/googlefonts/noto-emoji/3f09871afd5de7289104b2feb6192f5c196af32a
npm_url=https://registry.npmjs.org

directory="${RPIXI_REFERENCE_DIR:-"$root/reference"}"

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

# Without the ceiling, git would look for a repository in the parent directories as well.
commit_of() {
    GIT_CEILING_DIRECTORIES="$(cd "$1/.." && pwd -P)" git -C "$1" rev-parse --verify --quiet HEAD
}

fetch_pixijs() {
    local target="$directory/pixijs" found changes
    if [[ -e "$target" ]]; then
        found="$(commit_of "$target")" || fail "$target is not a git checkout. Move it away and run this again."
        [[ "$found" == "$pixijs_commit" ]] ||
            fail "$target is at $found, expected $pixijs_commit ($pixijs_tag). Move it away and run this again."
        changes="$(git -C "$target" status --porcelain --untracked-files=all)"
        [[ -z "$changes" ]] || fail "$target has local changes, so it is no reference:" "$changes"
        echo "PixiJS $pixijs_tag is already in place."
        return
    fi
    echo "Fetching PixiJS $pixijs_tag ..."
    git -c advice.detachedHead=false clone --quiet --depth 1 --branch "$pixijs_tag" "$pixijs_url" "$download/pixijs"
    found="$(commit_of "$download/pixijs")"
    [[ "$found" == "$pixijs_commit" ]] ||
        fail "$pixijs_tag is now $found, expected $pixijs_commit. Refusing to use it."
    mv "$download/pixijs" "$target"
    echo "PixiJS $pixijs_tag is in $target."
}

get() {
    curl --fail --silent --show-error --location --globoff --retry 4 --retry-all-errors --proto '=https' --output "$2" "$1" ||
        fail "$1 could not be fetched."
}

# Fetches the files of one kind that are missing, one by one, and checks all of them.
#   fetch_files <kind> <url> <directory below reference> [prefix to leave out]
fetch_files() {
    local kind="$1" url="$2" target="$directory/$3" prefix="${4:-}"
    local blob bytes path file total=0 fetched=0
    while read -r blob bytes path; do
        file="$target/${path#"$prefix"}"
        total=$((total + 1))
        if [[ ! -e "$file" ]]; then
            path="${path//\[/%5B}"
            path="${path//\]/%5D}"
            get "$url/${path//,/%2C}" "$download/file"
            [[ "$(git hash-object --no-filters "$download/file")" == "$blob" ]] ||
                fail "$url/$path is not the file in $lock. Refusing to use it."
            mkdir -p "$(dirname "$file")"
            mv "$download/file" "$file"
            fetched=$((fetched + 1))
        elif [[ "$(git hash-object --no-filters "$file")" != "$blob" ]]; then
            fail "$file is not the file of $bytes bytes in $lock. Move it away and run this again."
        fi
    done < <(sed -n "s/^$kind //p" "$lock")
    [[ $total -gt 0 ]] || fail "$lock lists nothing of kind $kind."
    echo "$3: $total files checked, $fetched of them fetched."
}

fetch_npm() {
    local target="$directory/npm" integrity version name archive file
    mkdir -p "$target/archives"
    while read -r integrity version name; do
        archive="$target/archives/$name-$version.tgz"
        file="$archive"
        if [[ ! -e "$archive" ]]; then
            file="$download/$name.tgz"
            get "$npm_url/$name/-/$name-$version.tgz" "$file"
        fi
        [[ "sha512-$(openssl dgst -sha512 -binary "$file" | openssl base64 -A)" == "$integrity" ]] ||
            fail "$name $version does not have the integrity in $lock. Refusing to use it."
        [[ "$file" == "$archive" ]] || mv "$file" "$archive"
        # Unpacked again each time, so that the files are those of the archive.
        mkdir "$download/$name"
        tar -xzf "$archive" -C "$download/$name" --strip-components 1
        rm -rf "${target:?}/$name"
        mv "$download/$name" "$target/$name"
        echo "npm: $name $version is in place."
    done < <(sed -n 's/^npm //p' "$lock")
}

mkdir -p "$directory"
download="$(mktemp -d "$directory/.fetch-XXXXXX")"
trap 'rm -rf "$download"' EXIT

[[ $# -gt 0 ]] || set -- pixijs site fonts npm
for part in "$@"; do
    case "$part" in
        pixijs) fetch_pixijs ;;
        site) fetch_files site "$site_url" pixijs-site ;;
        fonts)
            fetch_files font "$fonts_url" fonts ofl/
            fetch_files cjk "$cjk_url" fonts/noto-sans-tc Sans/SubsetOTF/TC/
            fetch_files emoji "$emoji_url" fonts/noto-emoji 2D/fonts/
            ;;
        npm) fetch_npm ;;
        *) fail "unknown part $part, expected pixijs, site, fonts or npm" ;;
    esac
done
