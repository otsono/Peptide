#!/usr/bin/env bash
# Copy the injections that come with Peptide from where they are kept, the injections
# repository's built-in/ folder, into injections/built-in here.
#
#   tools/sync-built-in.sh            from the checkout next to this one (../Peptide-Injections,
#                                     or $PEPTIDE_INJECTIONS_REPO), as it stands
#   tools/sync-built-in.sh --remote   from the repository's main branch on GitHub (what a
#                                     release takes)
#
# injections/built-in is a copy: edit a built-in injection there, not here. after a sync,
# `cargo test built_in_injections` says whether a version has to go up or be recorded
# (src/injections/freshness.rs).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
REPO_URL="https://github.com/otsono/Peptide-Injections.git"
FROM="${PEPTIDE_INJECTIONS_REPO:-$ROOT/../Peptide-Injections}"
TEMP=""
if [ "${1:-}" = "--remote" ] || [ ! -d "$FROM/built-in" ]; then
  TEMP="$(mktemp -d)"
  trap 'rm -rf "${TEMP:?}"' EXIT
  git clone --quiet --depth 1 "$REPO_URL" "$TEMP/repo"
  FROM="$TEMP/repo"
fi
[ -d "$FROM/built-in" ] || { echo "no built-in/ folder in $FROM" >&2; exit 1; }
rsync -a --delete --exclude '.*' "$FROM/built-in/" "$ROOT/injections/built-in/"
echo "injections/built-in is as $FROM/built-in has it"
git -C "$ROOT" status --short injections/built-in
