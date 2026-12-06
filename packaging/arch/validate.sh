#!/usr/bin/env bash
# Structural validation of the PKGBUILD without building (fast, no network).
set -euo pipefail
PKG="$(cd "$(dirname "$0")" && pwd)/PKGBUILD"
bash -n "$PKG"
grep -q '^pkgname=madarforge$' "$PKG"
grep -q 'license=(.GPL-3.0-or-later.)' "$PKG"
grep -q 'depends=.*avr-gcc' "$PKG"
for f in README.md LICENSE docs/ARCHITECTURE.md; do
  test -f "$f" || { echo "missing $f referenced by package()"; exit 1; }
done
echo "PKGBUILD structure OK (run 'makepkg --printsrcinfo' on Arch for full validation)"
