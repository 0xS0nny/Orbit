#!/bin/sh
# Puts orbit-app into your home (no sudo): the program, its launcher entry and its icon, and on
# an Omarchy desktop its bar widget.
#   ./install.sh            install
#   ./install.sh --no-bar   install, and leave the Omarchy bar alone
#   ./install.sh --remove   take all of it out of this computer again, also the app's folder ~/.config/orbit-app
#                           (the rack file and the app's key); `orbit uninstall` also cleans the rack's devices
set -e
cd "$(dirname "$0")"
HERE="$PWD"
. "$HERE/desktop-bits.sh"
BIN="$HOME/.local/bin"; APPS="$HOME/.local/share/applications"; ICONS="$HOME/.local/share/icons/hicolor/256x256/apps"
if [ "${1:-}" = "--remove" ]; then
  # Everything of Orbit's on this computer (the same list as `orbit uninstall --here`). Orbit's parts on the
  # rack's devices stay: remove those first with `orbit uninstall` (or Setup -> Uninstall in the app).
  if orbit_app_remove_here; then echo "Orbit is removed from this computer."; else echo "Orbit is removed from this computer, except what is listed above."; fi
  exit 0
fi
mkdir -p "$BIN" "$APPS" "$ICONS"
# A running app keeps its old program until it is closed: replace the file, do not write into it.
install -m 755 orbit-app "$BIN/orbit-app.new" && mv -f "$BIN/orbit-app.new" "$BIN/orbit-app"
# The launcher starts this program by its place: a package's older copy in /usr/bin would come first by name.
sed "s|^Exec=orbit-app\$|Exec=\"$BIN/orbit-app\"|" orbit-app.desktop > "$APPS/orbit-app.desktop.new" && chmod 644 "$APPS/orbit-app.desktop.new" && mv -f "$APPS/orbit-app.desktop.new" "$APPS/orbit-app.desktop"
# Its own icon where Omarchy's web apps keep theirs: the scalable place is left to the icon style
# Omarchy draws (Papercraft, Arcade), which takes no icon of an app's own there. An older Orbit's
# own svg there goes (a link would be Omarchy's drawing, and stays).
install -m 644 orbit-app.png "$ICONS/orbit-app.png"
OLD="$HOME/.local/share/icons/hicolor/scalable/apps/orbit-app.svg"
[ -f "$OLD" ] && [ ! -L "$OLD" ] && rm -f "$OLD"
icon_styles_install
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q "$HOME/.local/share/icons/hicolor" >/dev/null 2>&1 || true
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$APPS" 2>/dev/null || true
# The short name `orbit` (orbit code, orbit help), where no other program has that name.
if [ -L "$BIN/orbit" ] && [ "$(readlink "$BIN/orbit")" = orbit-app ]; then :
elif [ -e "$BIN/orbit" ]; then echo "Kept $BIN/orbit (another program): type orbit-app instead of orbit."
elif o=$(command -v orbit 2>/dev/null) && [ -n "$o" ]; then echo "Another program is called orbit ($o): type orbit-app instead of orbit."
else ln -s orbit-app "$BIN/orbit"; fi
# A package's orbit-app (/usr/bin) comes before this one on the desktop's usual path. The launcher entry
# and the bar start this one by its place, so nothing has to be removed and no password is asked; the
# package goes only where sudo needs none.
if [ -e /usr/bin/orbit-app ] && command -v pacman >/dev/null 2>&1 && [ "$(pacman -Qqo /usr/bin/orbit-app 2>/dev/null)" = orbit-app ]; then
  if sudo -n true 2>/dev/null && sudo -n pacman -R --noconfirm orbit-app >/dev/null 2>&1; then echo "Removed the older orbit-app package."
  else echo "An older orbit-app package is still installed; the launcher, the bar and \`orbit\` start the new one. Remove it when you like: sudo pacman -R orbit-app"; fi
elif o=$(command -v orbit-app 2>/dev/null) && [ -n "$o" ] && [ "$o" != "$BIN/orbit-app" ]; then
  echo "Note: $o comes before $BIN/orbit-app on your PATH: typing orbit-app starts that one (the launcher, the bar and \`orbit\` start the new one)."
fi
[ "${1:-}" = "--no-bar" ] || desktop_bits_install
echo "Installed. Start it from the launcher or with: orbit   (orbit help lists the commands)"
case ":$PATH:" in *":$BIN:"*) ;; *) echo "Note: $BIN is not on your PATH; start it as $BIN/orbit-app" ;; esac
