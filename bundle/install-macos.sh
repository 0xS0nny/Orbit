#!/bin/sh
# Puts Orbit.app into ~/Applications (no sudo), plus the `orbit` command in ~/.local/bin.
#   ./install.sh            install
#   ./install.sh --remove   take all of it out of this computer again (also the app's folder ~/.config/orbit-app)
set -e
cd "$(dirname "$0")"
HERE="$PWD"
. "$HERE/desktop-bits.sh"
APP="$HOME/Applications/Orbit.app"
BIN="$HOME/.local/bin"
if [ "${1:-}" = "--remove" ]; then
  if orbit_app_remove_here; then echo "Orbit is removed from this computer."; else echo "Orbit is removed from this computer, except what is listed above."; fi
  exit 0
fi
mkdir -p "$HOME/Applications" "$BIN"
# A running app keeps its old bundle until it is closed: replace it whole, never write into it.
rm -rf "$APP.new"
cp -R Orbit.app "$APP.new"
rm -rf "$APP"
mv "$APP.new" "$APP"
# The command line (orbit code, orbit help): the app's own binary, by its place.
ln -sf "$APP/Contents/MacOS/orbit-app" "$BIN/orbit-app"
# The short name `orbit`, where no other program has that name.
if [ -L "$BIN/orbit" ] && [ "$(readlink "$BIN/orbit")" = orbit-app ]; then :
elif [ -e "$BIN/orbit" ]; then echo "Kept $BIN/orbit (another program): type orbit-app instead of orbit."
elif o=$(command -v orbit 2>/dev/null) && [ -n "$o" ]; then echo "Another program is called orbit ($o): type orbit-app instead of orbit."
else ln -s orbit-app "$BIN/orbit"; fi
echo "Installed. Start it from ~/Applications/Orbit.app or with: orbit   (orbit help lists the commands)"
case ":$PATH:" in *":$BIN:"*) ;; *) echo "Note: $BIN is not on your PATH; start it as $BIN/orbit-app" ;; esac
