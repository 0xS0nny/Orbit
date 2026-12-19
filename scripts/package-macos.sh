#!/bin/sh
# Builds Orbit.app and packs it as orbit-app-arm64.tar.gz (the name the self-update looks for):
#   scripts/package-macos.sh [out.tar.gz]
# The package holds orbit-app-arm64/{Orbit.app, install.sh, NOTICE, LICENSE, README.md}.
set -e
cd "$(dirname "$0")/.."
OUT=${1:-orbit-app-arm64.tar.gz}
case "$OUT" in /*) ;; *) OUT="$PWD/$OUT" ;; esac
cargo build --release --bin orbit-app
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
[ -n "$VERSION" ] || { echo "no version in Cargo.toml" >&2; exit 1; }
D=$(mktemp -d); trap 'rm -rf "$D"' EXIT
NAME=orbit-app-arm64
APP="$D/$NAME/Orbit.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
install -m 755 target/release/orbit-app "$APP/Contents/MacOS/orbit-app"
# The icon: the SVG rasterized at 1024 with resvg (keeps the transparency; Quick Look would
# put it on a white canvas), else the 256 px PNG upscaled.
ICONSET="$D/Orbit.iconset"; mkdir -p "$ICONSET"
SRC="$D/orbit-app-1024.png"
if command -v resvg >/dev/null 2>&1; then
  resvg -w 1024 bundle/orbit-app.svg "$SRC"
else
  sips -z 1024 1024 bundle/orbit-app.png --out "$SRC" >/dev/null
fi
for size in 16 32 64 128 256 512; do
  sips -z $size $size "$SRC" --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
  sips -z $((size * 2)) $((size * 2)) "$SRC" --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
done
cp "$SRC" "$ICONSET/icon_512x512@2x.png"
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/Orbit.icns"
sed "s/@VERSION@/$VERSION/g" bundle/macos/Info.plist > "$APP/Contents/Info.plist"
# Ad-hoc signature: Apple Silicon requires the bundle to be signed to run at all.
codesign --force --deep --sign - "$APP"
cp bundle/install-macos.sh "$D/$NAME/install.sh"; chmod 755 "$D/$NAME/install.sh"
cp bundle/desktop-bits.sh "$D/$NAME/desktop-bits.sh"
cp NOTICE LICENSE "$D/$NAME/"
cp docs/guide.md "$D/$NAME/README.md"
tar -C "$D" -czf "$OUT" "$NAME"
echo "$OUT"
