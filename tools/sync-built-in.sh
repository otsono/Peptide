#!/usr/bin/env bash
# Copy the injections that come with Peptide from where they are kept, the injections
# repository's built-in/ folder, into injections/built-in here.
#
#   tools/sync-built-in.sh            from the checkout next to this one (../Peptide-Injections,
#                                     or $PEPTIDE_INJECTIONS_REPO), as it stands
#   tools/sync-built-in.sh --remote   from the repository's main branch on GitHub (what a
#                                     release takes)
#   tools/sync-built-in.sh --check    copies nothing: fails, naming the files, when the copy here
#                                     is not what a sync would leave (with --remote, one from there)
#
# injections/built-in is a copy: edit a built-in injection there, not here. after a sync,
# `cargo test built_in_injections` says whether a version has to go up or be recorded
# (src/injections/freshness.rs).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
REPO_URL="https://github.com/otsono/Peptide-Injections.git"
CHECK=""; REMOTE=""
for arg in "$@"; do
  case "$arg" in
    --check) CHECK=1 ;;
    --remote) REMOTE=1 ;;
    *) echo "unknown argument $arg" >&2; exit 1 ;;
  esac
done
FROM="${PEPTIDE_INJECTIONS_REPO:-$ROOT/../Peptide-Injections}"
TEMP=""
if [ -n "$REMOTE" ] || [ ! -d "$FROM/built-in" ]; then
  TEMP="$(mktemp -d)"
  trap 'rm -rf "${TEMP:?}"' EXIT
  git clone --quiet --depth 1 "$REPO_URL" "$TEMP/repo"
  FROM="$TEMP/repo"
fi
[ -d "$FROM/built-in" ] || { echo "no built-in/ folder in $FROM" >&2; exit 1; }
if [ -n "$CHECK" ]; then
  # (a file only one side has is a difference too; a dot file is neither's)
  diff -rq -x '.*' "$FROM/built-in" "$ROOT/injections/built-in" && { echo "injections/built-in is what $FROM/built-in holds"; exit 0; }
  echo "injections/built-in is not what the injections repository's built-in/ holds: edit it there, then run tools/sync-built-in.sh" >&2
  exit 1
fi
rsync -a --delete --exclude '.*' "$FROM/built-in/" "$ROOT/injections/built-in/"
echo "injections/built-in is as $FROM/built-in has it"
git -C "$ROOT" status --short injections/built-in
