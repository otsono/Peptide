#!/usr/bin/env bash
# Make every platform's app icon from assets/icon/peptide.svg. the outputs are tracked, so a
# build never runs this: run it (on macOS) only after changing the svg, and commit what it writes.
#
#   assets/icon/peptide.png        1024 png, the source of the rest
#   assets/icon/peptide-256.png    the window icon the app sets at runtime (Windows, Linux)
#   assets/icon/peptide.icns       the macOS app bundle's icon (make-app.sh)
#   assets/icon/peptide.ico        Windows, 16 to 256
#   assets/icon/peptide.rc         the Windows resource script naming it
#   assets/icon/peptide.res        that script compiled, linked into an MSVC .exe (build.rs)
#   assets/icon/peptide-res.o      the same as a COFF object, for a GNU .exe (build.rs)
#
# needs: Google Chrome (renders the svg), iconutil and sips (macOS), python3 with Pillow (the .ico),
# llvm-rc and llvm-windres (brew install llvm).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
D="$ROOT/assets/icon"
CHROME="${CHROME:-/Applications/Google Chrome.app/Contents/MacOS/Google Chrome}"
LLVM="${LLVM_BIN:-$(brew --prefix llvm 2>/dev/null)/bin}"
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT

echo "==> rendering the svg"
cat > "$T/page.html" <<HTML
<!doctype html><html><head><style>html,body{margin:0;background:transparent}img{display:block;width:1024px;height:1024px}</style></head>
<body><img src="file://$D/peptide.svg"></body></html>
HTML
"$CHROME" --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=1 --default-background-color=00000000 \
  --allow-file-access-from-files --window-size=1024,1024 --screenshot="$D/peptide.png" "file://$T/page.html" >/dev/null 2>&1
sips -z 256 256 "$D/peptide.png" --out "$D/peptide-256.png" >/dev/null

echo "==> macOS .icns"
mkdir "$T/peptide.iconset"
for s in 16 32 128 256 512; do
  sips -z $s $s "$D/peptide.png" --out "$T/peptide.iconset/icon_${s}x${s}.png" >/dev/null
  sips -z $((s*2)) $((s*2)) "$D/peptide.png" --out "$T/peptide.iconset/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$T/peptide.iconset" -o "$D/peptide.icns"

echo "==> Windows .ico and resource"
python3 - "$D" <<'PY'
import sys
from PIL import Image
d=sys.argv[1]
Image.open(d+"/peptide.png").convert("RGBA").save(d+"/peptide.ico", sizes=[(16,16),(24,24),(32,32),(48,48),(64,64),(128,128),(256,256)])
PY
printf '// the .exe'"'"'s icon (tools/make-icons.sh). the first icon group is the one Windows shows\n1 ICON "peptide.ico"\n' > "$D/peptide.rc"
( cd "$D" && "$LLVM/llvm-rc" /fo peptide.res peptide.rc )
( cd "$D" && "$LLVM/llvm-windres" --target=pe-x86-64 -i peptide.rc -o peptide-res.o )

echo "==> done"; ls -la "$D"
