#!/usr/bin/env bash
# Build the SDL 3 library the launcher ships beside itself (libSDL3.so.0), from the
# release PenguinScreen2 builds against, with PenguinScreen2's cmake options, so the
# launcher reads the pads exactly as PenguinScreen2 does (crates/mdl-core/src/sdl_input.rs).
#
#   installer/sdl3/build-sdl3.sh OUT_DIR [TARBALL]
#
# TARBALL defaults to downloading SDL3-3.4.12.tar.gz from libsdl.org. Either way its
# sha256 must be the pin below, which is the one in PenguinScreen2's
# .github/workflows/scripts/linux/build-dependencies-qt.sh. The cmake line is that
# script's, with the install prefix changed. Needs cmake, ninja and a C compiler.
#
# Windows: PenguinScreen2's build-dependencies.bat builds SDL3-3.4.12.zip (sha256
# 3d4de8967a49c0451e775a0c1e9022092c19fdef41ba38a83fcf031c5a6496e2) with the same
# options minus SDL_UNIX_CONSOLE_BUILD; its SDL3.dll goes beside the launcher's .exe.
#
#   installer/sdl3/build-sdl3.sh --windows OUT_DIR [ZIP]
#
# cross-builds SDL3.dll for x86_64-pc-windows-gnu from Linux (mingw-w64, cmake, ninja; SDL's own
# build-scripts/cmake-toolchain-mingw64-x86_64.cmake), from that pinned zip (default: downloaded
# from libsdl.org; its sha256 must be the zip pin). PenguinScreen2's own DLL is built with MSVC;
# this one is mingw-built from the same pinned source and options (C ABI, so the launcher's
# runtime loading is the same), with the mingw runtime linked statically (no libgcc/winpthread DLL).
#
# Licence: SDL is zlib-licensed; ship its LICENSE.txt with the library.
set -euo pipefail
WIN=0
if [ "${1:-}" = "--windows" ]; then WIN=1; shift; fi
OUT="${1:?usage: build-sdl3.sh [--windows] OUT_DIR [TARBALL|ZIP]}"
SRC="${2:-}"
SDL=SDL3-3.4.12
PIN=f07b958a9ac5020fb7a44cadb957f658b2149c3c8abb4f63145fac9303249db7
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
if [ "$WIN" = 1 ]; then
    ZPIN=3d4de8967a49c0451e775a0c1e9022092c19fdef41ba38a83fcf031c5a6496e2
    if [ -z "$SRC" ]; then
        curl -fsSL -o "$WORK/$SDL.zip" "https://libsdl.org/release/$SDL.zip"
        SRC="$WORK/$SDL.zip"
    fi
    echo "$ZPIN  $SRC" | sha256sum -c -
    unzip -q "$SRC" -d "$WORK"
    cmake -S "$WORK/$SDL" -B "$WORK/build" -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$WORK/prefix" \
        -DCMAKE_TOOLCHAIN_FILE="$WORK/$SDL/build-scripts/cmake-toolchain-mingw64-x86_64.cmake" \
        -DCMAKE_SHARED_LINKER_FLAGS="-static-libgcc" \
        -DBUILD_SHARED_LIBS=ON -DSDL_SHARED=ON -DSDL_STATIC=OFF -DSDL_VIDEO=OFF -DSDL_POWER=OFF -DSDL_SENSOR=OFF \
        -DSDL_DIALOG=OFF -DSDL_TRAY=OFF -DSDL_TEST_LIBRARY=OFF -G Ninja
    ninja -C "$WORK/build" -j "${JOBS:-4}" install
    mkdir -p "$OUT"
    cp "$WORK/prefix/bin/SDL3.dll" "$OUT/SDL3.dll"
    cp "$WORK/$SDL/LICENSE.txt" "$OUT/SDL3-LICENSE.txt"
    sha256sum "$OUT/SDL3.dll"
    exit 0
fi
if [ -z "$SRC" ]; then
    curl -fsSL -o "$WORK/$SDL.tar.gz" "https://libsdl.org/release/$SDL.tar.gz"
    SRC="$WORK/$SDL.tar.gz"
fi
echo "$PIN  $SRC" | sha256sum -c -
tar -xzf "$SRC" -C "$WORK"
cmake -S "$WORK/$SDL" -B "$WORK/build" -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$WORK/prefix" \
    -DBUILD_SHARED_LIBS=ON -DSDL_SHARED=ON -DSDL_STATIC=OFF -DSDL_VIDEO=OFF -DSDL_POWER=OFF -DSDL_SENSOR=OFF \
    -DSDL_DIALOG=OFF -DSDL_TRAY=OFF -DSDL_TEST_LIBRARY=OFF -DSDL_UNIX_CONSOLE_BUILD=ON -G Ninja
ninja -C "$WORK/build" -j "${JOBS:-4}" install
mkdir -p "$OUT"
cp -L "$WORK/prefix/lib/libSDL3.so.0" "$OUT/libSDL3.so.0"
cp "$WORK/$SDL/LICENSE.txt" "$OUT/SDL3-LICENSE.txt"
sha256sum "$OUT/libSDL3.so.0"
