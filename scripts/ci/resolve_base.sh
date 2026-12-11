#!/usr/bin/env bash
# Print the commit the current push started from.
#
# The formatting and Clippy gates only inspect what a push changed, so they need
# the right base: `HEAD^` covers a single-commit push and silently skips earlier
# commits when several are pushed at once. `github.event.before` is the actual
# pre-push head; for pull requests the base branch head plays that role.
#
# Prints an empty string when there is nothing to compare against (for example
# the first push of a branch), which callers treat as "nothing to check".
set -euo pipefail

candidate="${1:-}"

have_commit() {
  [ -n "$1" ] && git cat-file -e "$1^{commit}" 2>/dev/null
}

# An all-zero before means "new branch", not a usable commit.
if [ "$candidate" = "0000000000000000000000000000000000000000" ]; then
  candidate=""
fi

# A shallow checkout may not contain the pre-push head; fetch just that commit.
if [ -n "$candidate" ] && ! have_commit "$candidate"; then
  git fetch --no-tags --depth=1 origin "$candidate" >/dev/null 2>&1 || true
fi

if have_commit "$candidate"; then
  echo "$candidate"
  exit 0
fi

if [ -n "$candidate" ]; then
  # Falling back silently here would check only the last commit of a multi-commit
  # push, which looks green while earlier commits go unchecked.
  echo "warning: base commit ${candidate} is unavailable; checking HEAD^ only" >&2
fi

if have_commit "HEAD^"; then
  git rev-parse HEAD^
  exit 0
fi

echo ""
