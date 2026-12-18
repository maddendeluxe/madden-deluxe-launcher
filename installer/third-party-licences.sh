#!/usr/bin/env bash
# The licence texts of every Rust crate built into the launcher's programs (mdl-launcher and mdlctl), in one file.
#
#   installer/third-party-licences.sh <target triple> <output file>
#
# Each crate's own LICENSE*, COPYING*, NOTICE* and UNLICENSE* files are copied from Cargo's registry, under a heading
# with its name, version and licence expression. A crate that ships no such file is listed with its expression only.
# Run from the repository root after the crates are downloaded (any cargo build or cargo fetch does that).
set -euo pipefail
TRIPLE="${1:?usage: third-party-licences.sh <target triple> <output file>}"
OUT="${2:?usage: third-party-licences.sh <target triple> <output file>}"
REG="${CARGO_HOME:-$HOME/.cargo}/registry/src"

# Normal dependencies only (build-time crates are not in the programs). The launcher's own crates are skipped: they
# are this repository's, under its LICENSE.
crates="$(cargo tree --locked -e normal --target "$TRIPLE" -p mdl-ui -p mdl-cli --prefix none --format '{p}|{l}' \
    | sed -e 's/ (\*)//' -e 's/ (proc-macro)//' | grep -v ' (/' | grep -v '^mdl-' | grep -v '^[[:space:]]*$' | sort -u)"
[ -n "$crates" ] || { echo "cargo tree listed no crates" >&2; exit 1; }

{
    echo "Third-party Rust crates built into the Madden 09 Deluxe Launcher's programs ($TRIPLE)"
    echo "Each section is one crate: its name, version and licence, then the licence files it ships."
    echo
    while IFS='|' read -r pkg licence; do
        name="${pkg%% v*}"; version="${pkg##* v}"
        echo "================================================================================"
        echo "$name $version  (licence: ${licence:-not stated})"
        echo "================================================================================"
        dir="$(find "$REG" -mindepth 2 -maxdepth 2 -type d -name "$name-$version" 2>/dev/null | head -1)"
        found=0
        if [ -n "$dir" ]; then
            while IFS= read -r f; do
                echo "--- $(basename "$f")"
                cat "$f"
                echo
                found=1
            done < <(find "$dir" -maxdepth 1 -type f \( -iname 'LICENSE*' -o -iname 'LICENCE*' -o -iname 'COPYING*' \
                -o -iname 'NOTICE*' -o -iname 'UNLICENSE*' \) | sort)
        fi
        [ "$found" = 1 ] || echo "(this crate ships no licence file; its licence is the expression above)"
        echo
    done <<< "$crates"
} > "$OUT"
echo "third-party licences: $(grep -c '^=\{80\}$' "$OUT" | awk '{print $1/2}') crates -> $OUT"
