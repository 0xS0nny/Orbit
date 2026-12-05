#!/usr/bin/env bash
# Packs a built orbit-app into a folder that installs without sudo on another computer:
#   scripts/package.sh <built orbit-app> <name, e.g. orbit-app-x86_64> <out.tar.gz>
# Or builds it first, then packs it as orbit-app-<arch> (the name the self-update looks for):
#   scripts/package.sh --build <aarch64|x86_64> <out.tar.gz>
# With --build, cargo-zigbuild and zig (found on PATH, through mise, or in CARGO_ZIGBUILD_ZIG_PATH) build
# against glibc 2.31, so the package also runs on older systems (Debian 11, Ubuntu 20.04 and newer).
# Without them it is a plain `cargo build` for this computer's own architecture, as before; that binary
# needs the glibc of the machine that built it (a note says so).
set -euo pipefail
cd "$(dirname "$0")/.."
if [ "${1:-}" = --build ]; then
  ARCH=${2:?arch: aarch64 or x86_64}; OUT=${3:?out.tar.gz}
  case "$ARCH" in aarch64|x86_64) ;; *) echo "unknown arch $ARCH (aarch64 or x86_64)" >&2; exit 2 ;; esac
  case "$OUT" in /*) ;; *) OUT="$OLDPWD/$OUT" ;; esac
  cargo() { if command -v mise >/dev/null 2>&1; then mise exec rust -- cargo "$@"; else command cargo "$@"; fi; }
  ZIG=${CARGO_ZIGBUILD_ZIG_PATH:-}
  [ -z "$ZIG" ] && ZIG=$(command -v zig 2>/dev/null || true)
  # A mise shim without a chosen version does not run; ask mise for an installed zig instead.
  if [ -n "$ZIG" ] && ! "$ZIG" version >/dev/null 2>&1; then ZIG=""; fi
  if [ -z "$ZIG" ] && command -v mise >/dev/null 2>&1; then
    for v in $(mise ls --installed zig 2>/dev/null | awk '{print $2}' | sort -rV); do
      d=$(mise where "zig@$v" 2>/dev/null) && [ -x "$d/bin/zig" ] && { ZIG="$d/bin/zig"; break; }
    done
  fi
  TARGET_DIR=${CARGO_TARGET_DIR:-target}
  if [ -n "$ZIG" ] && cargo zigbuild --help >/dev/null 2>&1; then
    T="$ARCH-unknown-linux-gnu"
    echo "Building orbit-app for $T against glibc 2.31 (cargo-zigbuild, zig $("$ZIG" version))"
    command -v rustup >/dev/null 2>&1 && ! rustup target list --installed 2>/dev/null | grep -qx "$T" && rustup target add "$T"
    CARGO_ZIGBUILD_ZIG_PATH=$ZIG cargo zigbuild --release --bin orbit-app --target "$T.2.31"
    BIN="$TARGET_DIR/$T/release/orbit-app"
  else
    if [ "$ARCH" != "$(uname -m)" ]; then
      echo "Cannot build for $ARCH here: that needs cargo-zigbuild and zig (cargo install cargo-zigbuild; mise use zig)." >&2; exit 1
    fi
    echo "Note: cargo-zigbuild or zig not found; a plain build for this computer. It needs glibc $(ldd --version 2>/dev/null | head -1 | awk '{print $NF}') or newer where it runs."
    cargo build --release --bin orbit-app
    BIN="$TARGET_DIR/release/orbit-app"
  fi
  case "$BIN" in /*) ;; *) BIN="$PWD/$BIN" ;; esac
  NAME="orbit-app-$ARCH"
  echo "Newest glibc the binary asks for: $(objdump -T "$BIN" 2>/dev/null | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1)"
else
  BIN=$1; NAME=$2; OUT=$3
fi
D=$(mktemp -d); trap 'rm -rf "$D"' EXIT
mkdir "$D/$NAME"
install -m 755 "$BIN" "$D/$NAME/orbit-app"
cp bundle/install.sh bundle/desktop-bits.sh bundle/orbit-app.desktop bundle/orbit-app.svg bundle/orbit-app.png bundle/orbit-app-mark.svg bundle/orbit-app-mark-light.svg NOTICE LICENSE "$D/$NAME/"
cp docs/guide.md "$D/$NAME/README.md"
cp -r bar-plugin/orbit-app.bar "$D/$NAME/orbit-app.bar"
cp -r bundle/omarchy-icons "$D/$NAME/omarchy-icons"
tar -C "$D" -czf "$OUT" "$NAME"
echo "$OUT"
