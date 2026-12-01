#!/bin/sh
# rebuild peptide_interp.swf from PeptideInterp.hx. needs haxe 4 (a checkout does not: the
# built file is checked in). the interpreter library is fetched into a scratch folder.
set -e
here="$(cd "$(dirname "$0")" && pwd)"
work="${TMPDIR:-/tmp}/peptide-interp-build"
mkdir -p "$work" && cd "$work"
[ -d .haxelib ] || haxelib newrepo
haxelib install hscript 2.7.0 --quiet
haxe -cp "$here" -lib hscript -swf "$here/peptide_interp.swf" -swf-version 11 -main PeptideInterp -dce full --macro "keep('PeptideInterp')"
ls -l "$here/peptide_interp.swf"
