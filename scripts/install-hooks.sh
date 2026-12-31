#!/usr/bin/env bash
# Installs the pre-push hook for this repository and all of its worktrees.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

fail() {
    echo "install-hooks: $1" >&2
    exit 1
}

[[ -z $(git config core.hooksPath || true) ]] || fail "core.hooksPath is set, so git would ignore the hook"

marker="# Installed by scripts/install-hooks.sh."
hook="$(git rev-parse --path-format=absolute --git-common-dir)/hooks/pre-push"
if [[ -e $hook || -L $hook ]] && ! grep -qF "$marker" "$hook"; then
    fail "another pre-push hook is already installed"
fi

mkdir -p "$(dirname "$hook")"
cat >"$hook" <<EOF
#!/usr/bin/env bash
$marker
# Runs the hook committed on main, whatever is checked out. Without one, the push is refused.
set -euo pipefail
export GIT_NO_REPLACE_OBJECTS=1
tmp="\$(mktemp -d)"
trap 'rm -rf "\$tmp"' EXIT
git archive refs/heads/main scripts | tar -xf - -C "\$tmp"
"\$tmp/scripts/hooks/pre-push" "\$@"
EOF
chmod +x "$hook"
echo "Installed the pre-push hook."
