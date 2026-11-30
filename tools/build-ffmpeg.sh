#!/usr/bin/env bash
# build the small ffmpeg a release ships beside Peptide, so sound and stage music convert on a
# machine that never installed ffmpeg.
#
# only what the converter runs is built in: Nellymoser / ADPCM / PCM out of FLV, MP3 and WAV in;
# 16-bit WAV and Ogg Vorbis (ffmpeg's own encoder) out. LGPL, static, a few MB. the source is
# the official release tarball, pinned by checksum.
#
# usage: tools/build-ffmpeg.sh <mac|linux|windows> <out dir>
#   mac      on a Mac (native arch)
#   linux    on Linux
#   windows  on Linux with mingw-w64 (x86_64-w64-mingw32-gcc)
# the result is cached in build/ffmpeg/<platform>, so a release rebuilds it only once.
set -euo pipefail

PLATFORM="${1:?usage: $0 <mac|linux|windows> <out dir>}"
OUT="${2:?usage: $0 <mac|linux|windows> <out dir>}"
VERSION="7.1.1"
SHA256="733984395e0dbbe5c046abda2dc49a5544e7e0e1e2366bba849222ae9e3a03b1"

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CACHE="$ROOT/build/ffmpeg/$PLATFORM"
EXE="ffmpeg"; [ "$PLATFORM" = "windows" ] && EXE="ffmpeg.exe"

if [ ! -x "$CACHE/$EXE" ]; then
  WORK="$ROOT/build/ffmpeg/src-$PLATFORM"
  rm -rf "$WORK" && mkdir -p "$WORK" "$CACHE"
  TARBALL="$ROOT/build/ffmpeg/ffmpeg-$VERSION.tar.xz"
  [ -f "$TARBALL" ] || curl -sfL "https://ffmpeg.org/releases/ffmpeg-$VERSION.tar.xz" -o "$TARBALL"
  GOT="$( (shasum -a 256 "$TARBALL" 2>/dev/null || sha256sum "$TARBALL") | cut -d' ' -f1)"
  if [ "$GOT" != "$SHA256" ]; then
    echo "ffmpeg source checksum mismatch: $GOT" >&2; rm -f "$TARBALL"; exit 1
  fi
  tar -xf "$TARBALL" -C "$WORK" --strip-components 1

  CROSS=()
  case "$PLATFORM" in
    mac|linux) ;;
    windows) CROSS=(--enable-cross-compile --target-os=mingw32 --arch=x86_64 --cross-prefix=x86_64-w64-mingw32- --extra-ldflags=-static) ;;
    *) echo "unknown platform $PLATFORM" >&2; exit 1 ;;
  esac
  [ "$PLATFORM" = "linux" ] && CROSS=(--extra-ldflags=-static)

  ( cd "$WORK" && ./configure \
      --disable-everything --disable-autodetect --disable-doc --disable-debug \
      --disable-ffplay --disable-ffprobe --disable-network --disable-x86asm \
      --enable-static --disable-shared --enable-small \
      --enable-protocol=file,pipe \
      --enable-demuxer=flv,live_flv,mp3,wav \
      --enable-decoder=nellymoser,adpcm_swf,mp3,mp3float,pcm_s16le,pcm_s16be,pcm_u8,pcm_f32le,pcm_alaw,pcm_mulaw \
      --enable-parser=mpegaudio \
      --enable-encoder=pcm_s16le,vorbis \
      --enable-muxer=wav,ogg \
      --enable-filter=aresample,aformat,anull,atrim,null,format \
      --enable-swresample \
      ${CROSS[@]+"${CROSS[@]}"} >/dev/null
    make -j"$( (sysctl -n hw.ncpu 2>/dev/null || nproc) )" >/dev/null )
  cp "$WORK/$EXE" "$CACHE/$EXE"
  cp "$WORK/COPYING.LGPLv2.1" "$CACHE/FFMPEG-LICENSE.txt"
  rm -rf "$WORK"
fi

mkdir -p "$OUT"
cp "$CACHE/$EXE" "$OUT/$EXE"
cp "$CACHE/FFMPEG-LICENSE.txt" "$OUT/FFMPEG-LICENSE.txt"
cat > "$OUT/FFMPEG-README.txt" <<EOF
$EXE is FFmpeg $VERSION (https://ffmpeg.org), built from the unmodified release source as a
small LGPL build holding only the audio formats Peptide converts. Its licence is in
FFMPEG-LICENSE.txt; the source is https://ffmpeg.org/releases/ffmpeg-$VERSION.tar.xz and the
build is tools/build-ffmpeg.sh in the Peptide repository.
EOF
echo "$OUT/$EXE"
