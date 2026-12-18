#!/usr/bin/env bash
# Build and test the launcher for Linux inside the container described by
# installer/linux/Containerfile, so the result does not depend on the host's libraries.
# Needs rootless podman (or docker: CONTAINER_RUNTIME=docker).
#
#   installer/linux/build.sh [core|window|all]     (default: all)
#     core:   cargo test -p mdl-core, then the first-run walk on a clean data folder
#     window: cargo build --release -p mdl-ui (the launcher window) and its tests;
#             the window and the walk program are copied to the output folder
#
# Options (environment):
#   OUT=<dir>          output folder (default: build-output/linux in the repository)
#   TARGET_DIR=<dir>   cargo target folder (default: target-linux in the repository)
#   REGISTRY_DIR=<dir> cargo registry cache (default: ~/.cache/madden-deluxe-launcher/cargo-registry)
#   IMAGE=<name>       image tag (default: madden-deluxe-launcher-build:jammy)
#   FILTER=<words>     passed to `cargo test -p mdl-core` (core mode); skips the walk
# Logs and an rc.txt (one "<step> rc=<n>" line per step) land in OUT. Exit status: 0 only
# when every step passed.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
MODE="${1:-all}"
case "$MODE" in core|window|all) ;; *) echo "usage: build.sh [core|window|all]" >&2; exit 2 ;; esac
RUNTIME="${CONTAINER_RUNTIME:-podman}"
IMAGE="${IMAGE:-madden-deluxe-launcher-build:jammy}"
OUT="${OUT:-$ROOT/build-output/linux}"
TARGET_DIR="${TARGET_DIR:-$ROOT/target-linux}"
REGISTRY_DIR="${REGISTRY_DIR:-$HOME/.cache/madden-deluxe-launcher/cargo-registry}"
FILTER="${FILTER:-}"
if ! "$RUNTIME" image exists "$IMAGE" 2>/dev/null; then
    "$RUNTIME" build -t "$IMAGE" -f "$HERE/Containerfile" "$HERE"
fi
mkdir -p "$OUT" "$TARGET_DIR" "$REGISTRY_DIR"
: > "$OUT/rc.txt"
"$RUNTIME" run --rm --userns=keep-id --tmpfs /tmp:rw,exec,mode=1777,size=4g \
    -v "$ROOT":/work:z -v "$TARGET_DIR":/target:z -v "$OUT":/out:z \
    -v "$REGISTRY_DIR":/opt/cargo/registry:z \
    -w /work -e CARGO_TARGET_DIR=/target -e MODE="$MODE" -e FILTER="$FILTER" "$IMAGE" bash -c '
        set -uo pipefail
        { rustc --version; cargo --version; ldd --version | head -1; pkg-config --modversion webkit2gtk-4.1 gtk+-3.0; } | tee /out/toolchain.txt
        if [ "$MODE" = core ] || [ "$MODE" = all ]; then
            cargo test -p mdl-core --no-fail-fast $FILTER > /out/core-test.log 2>&1; echo "core-test rc=$?" | tee -a /out/rc.txt
            grep -E "^test result|^    [a-z_:0-9]+$|panicked" /out/core-test.log | tail -40
            if [ -z "$FILTER" ]; then
                mkdir -p /tmp/walk-root
                XDG_DATA_HOME=/tmp/walk-root HOME=/tmp/walk-root cargo run -q -p mdl-core --example onboarding_walk > /out/walk.log 2>&1
                echo "walk rc=$?" | tee -a /out/rc.txt; tail -30 /out/walk.log
            fi
        fi
        if [ "$MODE" = window ] || [ "$MODE" = all ]; then
            cargo build --release -p mdl-ui --locked > /out/window-build.log 2>&1; r=$?; echo "window-build rc=$r" | tee -a /out/rc.txt
            grep -E "^(error|warning: unused)" -A6 /out/window-build.log | head -80
            if [ $r = 0 ]; then
                cp /target/release/mdl-launcher /out/
                cargo build --release -p mdl-core --example onboarding_walk > /out/walk-build.log 2>&1; echo "walk-build rc=$?" | tee -a /out/rc.txt
                cp /target/release/examples/onboarding_walk /out/ 2>/dev/null
                cargo test --release -p mdl-ui --no-fail-fast > /out/window-test.log 2>&1; echo "window-test rc=$?" | tee -a /out/rc.txt
                grep -E "^test result|panicked" /out/window-test.log | tail -20
            fi
        fi
    '
( cd "$OUT" && ls mdl-launcher onboarding_walk >/dev/null 2>&1 && sha256sum mdl-launcher onboarding_walk > SHA256SUMS; true )
cat "$OUT/rc.txt"
! grep -qv " rc=0$" "$OUT/rc.txt"
