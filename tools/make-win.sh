#!/usr/bin/env bash
# Build Peptide for Windows (.exe) from macOS/Linux, or natively on Windows.
# Peptide is a single binary (engine harness + converter).
#
# Cross-compiling needs one of:
#   - cargo-xwin  (MSVC ABI; recommended)   cargo install cargo-xwin + LLVM
#   - mingw-w64   (GNU ABI; fallback)        brew install mingw-w64
#
# Runtime note: the webview UI uses WebView2. The WebView2 runtime ships with
# Windows 10/11 by default; on older images install the Evergreen runtime.
#
# Usage:
#   ./make-win.sh            build peptide.exe into build/windows/
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"
cd "$ROOT"

OUT="build/windows"
BIN="peptide"

mkdir -p "$OUT"

# Pick a toolchain.
TARGET=""
MODE=""
if command -v cargo-xwin >/dev/null 2>&1; then
  TARGET="x86_64-pc-windows-msvc"
  MODE="xwin"
elif rustup target list --installed 2>/dev/null | grep -q x86_64-pc-windows-gnu; then
  TARGET="x86_64-pc-windows-gnu"
  MODE="gnu"
else
  echo "No Windows toolchain found. Install one of:" >&2
  echo "  cargo install cargo-xwin   (MSVC ABI; recommended)" >&2
  echo "  rustup target add x86_64-pc-windows-gnu + brew install mingw-w64" >&2
  exit 1
fi

echo "==> Building peptide for $TARGET ($MODE)…"

if [ "$MODE" = "xwin" ]; then
  # cargo-xwin 0.22 cannot find the headers of the newest SDK Microsoft lists (10.0.26100), so
  # ask for the one before it unless told otherwise
  export XWIN_SDK_VERSION="${XWIN_SDK_VERSION:-10.0.22621}"
  # the Vorbis encoder's C passes a float pointer to a prefetch that newer clang-cl wants as a
  # char pointer, and stops on it. it is a hint to the processor, so the mismatch is harmless
  # (clang-cl reads extra flags from CL, as the compiler it stands in for does; cargo-xwin
  # writes the CFLAGS variables itself)
  export CL="-Wno-incompatible-pointer-types${CL:+ $CL}"
  cargo xwin build --release --target "$TARGET" -p peptide --bin peptide --features release >&2
else
  cargo build --release --target "$TARGET" -p peptide --bin peptide --features release >&2
fi

echo "==> Staging .exe into $OUT…"
cp "build/$TARGET/release/$BIN.exe" "$OUT/" 2>/dev/null || true
# a GNU build loads the webview's loader from beside the .exe (an MSVC one has it linked in)
if [ "$MODE" = "gnu" ]; then
  LOADER="$(find "build/$TARGET/release/build" -path '*x64*' -name WebView2Loader.dll 2>/dev/null | head -1)"
  [ -n "$LOADER" ] && cp "$LOADER" "$OUT/"
fi

# ---- runtime asset files (NOT embedded — peptide.exe reads them from disk). Both
# the app and the converter check a `data/` subfolder next to the .exe first, so
# stage everything into $OUT/data/.
rm -rf "$OUT/data"
mkdir -p "$OUT/data/mappings" "$OUT/data/runtime"
cp commands.hsx hooks.jsonc match_settings.conf src/peptide_overlay.html "$OUT/data/"
cp -R src/ui "$OUT/data/ui"
cp -R crates/ssf2-converter/mappings/. "$OUT/data/mappings/"
# the converter's runtime, which every converted script carries a part of
cp -R crates/ssf2-converter/runtime/. "$OUT/data/runtime/"
# the injections that come with Peptide
mkdir -p "$OUT/data/injections"
cp -R injections/built-in "$OUT/data/injections/"

cat <<DONE

Build complete. Windows file staged in:
  $OUT/$BIN.exe

Run it by double-clicking peptide.exe (needs the WebView2 runtime, which is
preinstalled on Windows 10/11). CLI modes work too: peptide.exe convert <file.ssf>
DONE

echo "    $OUT/$BIN.exe"
