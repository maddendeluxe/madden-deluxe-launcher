#!/usr/bin/env bash
# Package the launcher for Linux as one AppImage.
#
#   installer/linux/package.sh VERSION [OUT_DIR]        (OUT_DIR default: build-output/appimage)
#
# Run it on Ubuntu 22.04 with the packages of installer/linux/Containerfile: a GitHub Actions ubuntu-22.04 runner
# with those packages installed, or that image. It uses the network (crates, Tauri's bundling tools, and three
# pinned downloads, each checked against its sha256 below). The first run also builds Tauri's command line tool
# (tauri-cli, the pinned version) into <target>/tools, which takes a few minutes; later runs reuse it.
#
# What it makes: OUT_DIR/Madden-09-Deluxe-Launcher-<VERSION>-x86_64.AppImage, the name the launcher's self-update
# looks for (crates/mdl-core/src/launcher_update.rs), and its .sha256 line. Inside, beside the window program
# (usr/bin/mdl-launcher), where the launcher looks for each first:
#   usr/bin/mdlctl          the command line
#   usr/bin/libSDL3.so.0    SDL 3, built by installer/sdl3/build-sdl3.sh (zlib licence)
#   usr/bin/xdelta3         xdelta3 3.1.0 built from its pinned source (GPLv2): it builds Deluxe from a stock disc
#   usr/share/licenses/     the launcher's LICENSE, SDL's, the SDL controller database's, and xdelta3's COPYING with its exact source tarball;
#                           rust-crates/THIRD-PARTY.txt (installer/third-party-licences.sh) and system/<package>/copyright
#                           for each library taken from the build system
#
# How:
# 1. Tauri's own bundler makes the AppImage (the WebKitGTK window needs its helper programs and modules laid out the
#    way that bundler does it).
# 2. That AppImage is unpacked and corrected:
#    - the build machine's libwayland-* are removed (with them the window never paints on a Wayland desktop);
#    - the bundled xdg-open is removed (an old copy that does nothing on newer desktops; the launcher starts the
#      system's, see crates/mdl-core/src/child_env.rs);
#    - the files above are added.
# 3. It is packed again behind the static type-2 AppImage runtime, which starts without libfuse2 (Ubuntu 22.04 and
#    later do not install it).
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
VERSION="${1:?usage: package.sh VERSION [OUT_DIR]}"
OUT="${2:-$ROOT/build-output/appimage}"
case "$VERSION" in *[!0-9.]*|"") echo "VERSION must be plain numbers like 1.0.0 (the launcher's update check reads nothing else)" >&2; exit 2 ;; esac

# Pinned inputs.
TAURI_CLI_VERSION="${TAURI_CLI_VERSION:-2.13.1}"
RUNTIME_URL="https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64"
RUNTIME_SHA256="2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d"
XDELTA_URL="https://github.com/jmacd/xdelta-gpl/releases/download/v3.1.0/xdelta3-3.1.0.tar.gz"
XDELTA_SHA256="114543336ab6cee3764e3c03202701ef79d7e5e8e4863fe64811e4d9e61884dc"

NAME="Madden-09-Deluxe-Launcher-$VERSION-x86_64.AppImage"
TARGET="${CARGO_TARGET_DIR:-$ROOT/target}"
JOBS="${JOBS:-$(nproc)}"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
fetch() { # fetch URL SHA256 DEST
    curl -fsSL -o "$3" "$1"
    echo "$2  $3" | sha256sum -c - >/dev/null || { echo "$3 is not the pinned file ($2)" >&2; exit 1; }
}
export MDL_BUILD_VERSION="$VERSION"
cd "$ROOT"

echo "== SDL 3"
JOBS="$JOBS" bash installer/sdl3/build-sdl3.sh "$WORK/sdl3"

# linuxdeploy and its plugins are AppImages themselves; a container has no FUSE to mount them.
export APPIMAGE_EXTRACT_AND_RUN=1

echo "== xdelta3 3.1.0 from its pinned source"
fetch "$XDELTA_URL" "$XDELTA_SHA256" "$WORK/xdelta3-3.1.0.tar.gz"
mkdir "$WORK/xdelta" && tar -xzf "$WORK/xdelta3-3.1.0.tar.gz" -C "$WORK/xdelta" --strip-components=1
( cd "$WORK/xdelta" && ./configure --disable-dependency-tracking >"$WORK/xdelta-configure.log" 2>&1 && make -j "$JOBS" xdelta3 >"$WORK/xdelta-make.log" 2>&1 ) \
    || { tail -20 "$WORK/xdelta-configure.log" "$WORK/xdelta-make.log" >&2; echo "xdelta3 did not build" >&2; exit 1; }
"$WORK/xdelta/xdelta3" -V 2>&1 | head -1
# The Deluxe team's patches use xdelta's LZMA secondary compression: a build without liblzma cannot apply them.
# Proved by making and applying one small patch with it.
printf 'stock disc' > "$WORK/xd-a" && printf 'stock disc, patched' > "$WORK/xd-b"
"$WORK/xdelta/xdelta3" -e -f -S lzma -s "$WORK/xd-a" "$WORK/xd-b" "$WORK/xd-p" 2>"$WORK/xd-err" \
    && "$WORK/xdelta/xdelta3" -d -f -s "$WORK/xd-a" "$WORK/xd-p" "$WORK/xd-c" 2>>"$WORK/xd-err" \
    && cmp -s "$WORK/xd-b" "$WORK/xd-c" \
    || { cat "$WORK/xd-err" >&2; echo "xdelta3 cannot make or apply an LZMA patch: install liblzma-dev and build again" >&2; exit 1; }

echo "== the command line"
cargo build --release --locked -j "$JOBS" -p mdl-cli

echo "== the window, and Tauri's AppImage"
rm -rf "$TARGET/release/bundle/appimage"
TOOLS="${TAURI_CLI_ROOT:-$TARGET/tools}"
if ! "$TOOLS/bin/cargo-tauri" --version 2>/dev/null | grep -q " $TAURI_CLI_VERSION\$"; then
    cargo install tauri-cli --version "$TAURI_CLI_VERSION" --locked -j "$JOBS" --root "$TOOLS"
fi
( cd crates/mdl-ui && PATH="$TOOLS/bin:$PATH" cargo tauri build --bundles appimage \
    --config "{\"version\":\"$VERSION\",\"bundle\":{\"active\":true,\"targets\":[\"appimage\"]}}" )
BUNDLED="$(find "$TARGET/release/bundle/appimage" -maxdepth 1 -name '*.AppImage' | head -1)"
[ -n "$BUNDLED" ] || { echo "Tauri made no AppImage" >&2; exit 1; }

echo "== unpack and correct"
chmod +x "$BUNDLED"
( cd "$WORK" && "$BUNDLED" --appimage-extract >/dev/null )
APPDIR="$WORK/squashfs-root"
[ -x "$APPDIR/usr/bin/mdl-launcher" ] || { echo "the AppImage has no usr/bin/mdl-launcher" >&2; exit 1; }
find "$APPDIR/usr/lib" \( -type f -o -type l \) -name 'libwayland-*.so*' -print -delete | sed 's|^.*/|removed |'
if [ -e "$APPDIR/usr/bin/xdg-open" ]; then rm -f "$APPDIR/usr/bin/xdg-open"; echo "removed the bundled xdg-open"; fi
install -m 0755 "$TARGET/release/mdlctl" "$APPDIR/usr/bin/mdlctl"
install -m 0755 "$WORK/sdl3/libSDL3.so.0" "$APPDIR/usr/bin/libSDL3.so.0"
install -m 0755 "$WORK/xdelta/xdelta3" "$APPDIR/usr/bin/xdelta3"
LIC="$APPDIR/usr/share/licenses"
install -D -m 0644 LICENSE "$LIC/madden-deluxe-launcher/LICENSE"
install -D -m 0644 "$WORK/sdl3/SDL3-LICENSE.txt" "$LIC/SDL3/LICENSE.txt"
install -D -m 0644 assets/sdl/LICENSE.txt "$LIC/SDL_GameControllerDB/LICENSE.txt"
install -D -m 0644 "$WORK/xdelta/COPYING" "$LIC/xdelta3/COPYING"
install -D -m 0644 "$WORK/xdelta3-3.1.0.tar.gz" "$LIC/xdelta3/xdelta3-3.1.0.tar.gz"
printf '%s\n' "xdelta3 3.1.0 (usr/bin/xdelta3) is a separate program the launcher starts to build Madden 09 Deluxe" \
    "from a stock disc. It is licensed under the GNU General Public License version 2 (COPYING)." \
    "xdelta3-3.1.0.tar.gz in this folder is the exact source it was built from ($XDELTA_URL)." \
    > "$LIC/xdelta3/README.txt"
# The Rust crates built into the programs: their licence texts in one file.
mkdir -p "$LIC/rust-crates"
bash installer/third-party-licences.sh x86_64-unknown-linux-gnu "$LIC/rust-crates/THIRD-PARTY.txt"
# The system libraries Tauri's bundler put in the AppImage (GTK, WebKitGTK and what they need): each one's Debian
# copyright file, which holds its licence, from the package that installed it on the build system.
while IFS= read -r lib; do
    pkg="$(dpkg -S "*/$(basename "$lib")" 2>/dev/null | head -1 | cut -d: -f1)"
    [ -n "$pkg" ] && [ -f "/usr/share/doc/$pkg/copyright" ] || continue
    [ -f "$LIC/system/$pkg/copyright" ] || install -D -m 0644 "/usr/share/doc/$pkg/copyright" "$LIC/system/$pkg/copyright"
done < <(find "$APPDIR/usr/lib" \( -type f -o -type l \) -name '*.so*' 2>/dev/null | sort)
echo "system library licences: $(find "$LIC/system" -name copyright 2>/dev/null | wc -l) packages"
# Nothing in the AppImage may need a library that is neither inside it nor on the build system.
missing="$(for f in "$APPDIR"/usr/bin/mdl-launcher "$APPDIR"/usr/bin/mdlctl "$APPDIR"/usr/bin/xdelta3 "$APPDIR"/usr/bin/libSDL3.so.0; do
    LD_LIBRARY_PATH="$APPDIR/usr/lib:$APPDIR/usr/lib/x86_64-linux-gnu" ldd "$f" 2>&1 | grep "not found" | sed "s|^|$(basename "$f"):|" || true; done)"
[ -z "$missing" ] || { echo "libraries not found:" >&2; echo "$missing" >&2; exit 1; }

echo "== pack behind the static runtime"
fetch "$RUNTIME_URL" "$RUNTIME_SHA256" "$WORK/runtime-x86_64"
mksquashfs "$APPDIR" "$WORK/fs.squashfs" -root-owned -noappend -comp zstd -Xcompression-level 19 -b 1M -no-progress >/dev/null
mkdir -p "$OUT"
cat "$WORK/runtime-x86_64" "$WORK/fs.squashfs" > "$OUT/$NAME"
chmod 0755 "$OUT/$NAME"
( cd "$OUT" && sha256sum "$NAME" > "$NAME.sha256" && cat "$NAME.sha256" )
echo "Made $OUT/$NAME ($(du -h "$OUT/$NAME" | cut -f1))"
