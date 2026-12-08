#!/usr/bin/env bash
# build frametap.dylib and airtap.dylib (macOS, for each game's architecture). the first is linked against a stand-in for the window library
# the game ships, made here with only the two calls it uses, so the game does not have to be installed to build it.
set -euo pipefail
cd "$(dirname "$0")"
TMP="$(mktemp -d)"; trap 'rm -rf "${TMP:?}"' EXIT
cat > "$TMP/stub.c" <<'C'
void SDL_GL_SwapWindow(void *w) { (void)w; }
void SDL_GL_GetDrawableSize(void *w, int *a, int *b) { (void)w; (void)a; (void)b; }
C
clang -arch x86_64 -dynamiclib -o "$TMP/libSDL2-2.0.0.dylib" "$TMP/stub.c" -install_name /usr/local/opt/sdl2/lib/libSDL2-2.0.0.dylib
clang -arch x86_64 -O2 -Wno-deprecated-declarations -dynamiclib -o frametap.dylib frametap.c \
  -framework OpenGL -framework IOSurface -framework CoreFoundation -lobjc "$TMP/libSDL2-2.0.0.dylib"
clang -arch x86_64 -O2 -fobjc-arc -Wno-deprecated-declarations -dynamiclib -o airtap.dylib airtap.m \
  -framework Cocoa -framework OpenGL -framework IOSurface -framework CoreFoundation
echo "built $(pwd)/frametap.dylib and $(pwd)/airtap.dylib"
