# Orbit on an Omarchy desktop: the bar widget, and Orbit's mark for the Agents panel.
# Sourced by both installers with HERE = the folder that holds orbit-app.bar, orbit-app-mark.svg and orbit-app-mark-light.svg.
# What belongs to you stays in your home, as Omarchy keeps it.
PLUGINS="${XDG_CONFIG_HOME:-$HOME/.config}/omarchy/plugins"
ASSETS=${ORBIT_APP_ASSETS:-/usr/share/omarchy/shell/plugins/agents/assets}

# What the app left behind under its earlier name (vade-app), in your home.
old_name_remove() {
  rm -f "$HOME/.local/bin/vade-app" "$HOME/.local/share/applications/vade-app.desktop" "$HOME/.local/share/icons/hicolor/scalable/apps/vade-app.svg"
  rm -f "${XDG_STATE_HOME:-$HOME/.local/state}/omarchy/agents/usage/vade.json"
  rm -rf "$PLUGINS/vade.bar"
  f="${XDG_CONFIG_HOME:-$HOME/.config}/omarchy/shell.json"
  if [ -f "$f" ] && grep -q '"vade.bar"' "$f" && command -v python3 >/dev/null 2>&1; then
    python3 - "$f" <<'P'
import json, sys
p = sys.argv[1]; d = json.load(open(p))
for section in d.get("bar", {}).get("layout", {}).values():
    if isinstance(section, list):
        section[:] = [w for w in section if not (isinstance(w, dict) and w.get("id") == "vade.bar")]
json.dump(d, open(p, "w"), indent=2)
P
  fi
  return 0
}

# Orbit's icon in Omarchy's icon styles (Original is every app's own icon): a set of the user's with a
# built-in set's name is laid over it icon by icon, so Orbit's drawing for each style goes there, and
# the style in use is drawn again in the theme's colours.
STYLES="${XDG_CONFIG_HOME:-$HOME/.config}/omarchy/icons"
icon_styles_install() {
  command -v omarchy-theme-set-icons >/dev/null 2>&1 && [ -d "$HERE/omarchy-icons" ] || return 0
  for set in "$HERE"/omarchy-icons/*; do
    [ -f "$set/orbit-app.svg.tpl" ] || continue
    mkdir -p "$STYLES/${set##*/}" && install -m 644 "$set/orbit-app.svg.tpl" "$STYLES/${set##*/}/orbit-app.svg.tpl"
  done
  omarchy-theme-set-icons >/dev/null 2>&1 || true
  return 0
}

icon_styles_remove() {
  gone=0
  for f in "$STYLES"/*/orbit-app.svg.tpl; do
    [ -f "$f" ] || continue
    rm -f "$f" && gone=1 && echo "removed $f"
    rmdir "${f%/*}" 2>/dev/null
  done
  rmdir "$STYLES" 2>/dev/null
  # Drawn again without Orbit: its drawing and the link to it go.
  [ "$gone" = 1 ] && command -v omarchy-theme-set-icons >/dev/null 2>&1 && { omarchy-theme-set-icons >/dev/null 2>&1 || true; }
  return 0
}

desktop_bits_install() {
  old_name_remove
  command -v omarchy >/dev/null 2>&1 || return 0
  if [ -d "$HERE/orbit-app.bar" ]; then
    changed=1
    [ -d "$PLUGINS/orbit-app.bar" ] && diff -rq "$HERE/orbit-app.bar" "$PLUGINS/orbit-app.bar" >/dev/null 2>&1 && changed=0
    mkdir -p "$PLUGINS"; rm -rf "$PLUGINS/orbit-app.bar"; cp -r "$HERE/orbit-app.bar" "$PLUGINS/orbit-app.bar"
    if grep -q '"orbit-app.bar"' "${XDG_CONFIG_HOME:-$HOME/.config}/omarchy/shell.json" 2>/dev/null; then
      # The shell keeps the widget it loaded: a changed one shows after the shell starts again.
      [ "$changed" = 1 ] && { omarchy restart shell >/dev/null 2>&1 || true; echo "The Orbit widget on the bar was updated."; }
    elif omarchy bar put orbit-app.bar --section right >/dev/null 2>&1; then
      echo "Orbit is on the bar now."
    else
      echo "Orbit's widget is installed but could not be put on the bar."
    fi
  fi
  # The mark beside "Orbit" in the Agents panel (the panel looks for assets/<id>.svg) lives in a system folder. Without it the panel
  # shows its plain agent symbol; with a password already given to sudo it is put there.
  if [ -d "$ASSETS" ] && [ -f "$HERE/orbit-app-mark.svg" ] && ! cmp -s "$HERE/orbit-app-mark.svg" "$ASSETS/orbit-app.svg"; then
    AS=""; [ -w "$ASSETS" ] || { sudo -n true 2>/dev/null && AS=sudo || AS=skip; }
    if [ "$AS" != skip ]; then
      $AS install -m 644 "$HERE/orbit-app-mark.svg" "$ASSETS/orbit-app.svg"
      $AS install -m 644 "$HERE/orbit-app-mark-light.svg" "$ASSETS/orbit-app-light.svg"
    fi
  fi
  return 0
}

desktop_bits_remove() {
  rm -rf "$PLUGINS/orbit-app.bar"
  rm -f "${XDG_STATE_HOME:-$HOME/.local/state}/omarchy/agents/usage/orbit-app.json"
  f="${XDG_CONFIG_HOME:-$HOME/.config}/omarchy/shell.json"
  if [ -f "$f" ] && grep -q '"orbit-app.bar"' "$f" && command -v python3 >/dev/null 2>&1; then
    python3 - "$f" <<'P'
import json, sys
p = sys.argv[1]; d = json.load(open(p))
for section in d.get("bar", {}).get("layout", {}).values():
    if isinstance(section, list):
        section[:] = [w for w in section if not (isinstance(w, dict) and w.get("id") == "orbit-app.bar")]
json.dump(d, open(p, "w"), indent=2)
P
    command -v omarchy >/dev/null 2>&1 && omarchy restart shell >/dev/null 2>&1 || true
  fi
  return 0
}

# Everything of Orbit's on this computer, in one list: install.sh --remove, `orbit uninstall` and the app's
# Setup -> Uninstall all call this. The program, the `orbit` link, the launcher entry and the icon, the bar
# widget and its place on the bar, the Agents panel's record and Orbit's mark there, the app's folder (the
# rack file and the app's own SSH key), what it keeps while it runs ($XDG_RUNTIME_DIR), its shared SSH
# connections, and the package where one is installed. Root-owned parts go only where sudo needs no
# password; else the one command is said. Returns 1 when something had to stay.
orbit_app_remove_here() {
  [ -n "${HOME:-}" ] && [ "$HOME" != / ] && [ -d "$HOME" ] || { echo "No home folder: nothing removed."; return 1; }
  OB="$HOME/.local/bin"; OA="$HOME/.local/share/applications"; OI="$HOME/.local/share/icons/hicolor/scalable/apps"
  OC="${XDG_CONFIG_HOME:-$HOME/.config}"; OR="${XDG_RUNTIME_DIR:-}"; ostay=0
  [ -n "$OR" ] && [ -d "$OR" ] || OR=""
  # A second profile (ORBIT_APP_HOME, for trying things): only its own files go; the program stays.
  if [ -n "${ORBIT_APP_HOME:-}" ]; then
    if [ -d "$ORBIT_APP_HOME" ] && [ "$ORBIT_APP_HOME" != "$HOME" ]; then
      [ -f "$ORBIT_APP_HOME/id_ed25519" ] && for p in $(pgrep -u "$(id -u)" -f -- "$ORBIT_APP_HOME/id_ed25519" 2>/dev/null); do kill "$p" 2>/dev/null; done
      for f in rack.toml rack.toml.before rack.toml.new id_ed25519 id_ed25519.pub known_hosts askpass remote.toml power-ways power-ways.new still matrix zoom follow-theme; do rm -f -- "$ORBIT_APP_HOME/$f"; done
      for f in "$ORBIT_APP_HOME"/rack.toml.unreadable-* "$ORBIT_APP_HOME"/first-* "$ORBIT_APP_HOME"/login-*; do [ -f "$f" ] && rm -f -- "$f"; done
      rmdir "$ORBIT_APP_HOME" 2>/dev/null || true
      echo "removed the profile's files in $ORBIT_APP_HOME (a second profile: the program and the desktop's parts stay)"
    fi
    return 0
  fi
  if [ "$(uname)" = Darwin ]; then
    # macOS: the app bundle, the command links, the settings and key, the runtime files.
    OB="$HOME/.local/bin"; OC="${XDG_CONFIG_HOME:-$HOME/.config}"; ostay=0
    APP="$HOME/Applications/Orbit.app"
    # An open window closes first (it would write its files again).
    for b in "$APP/Contents/MacOS/orbit-app" "$OB/orbit-app"; do
      [ -x "$b" ] && "$b" --quit >/dev/null 2>&1 && { i=0; while [ -S "${TMPDIR:-/tmp}/orbit-app.sock" ] && [ $i -lt 40 ]; do sleep 0.25; i=$((i + 1)); done; break; }
    done
    # The rack's model at 127.0.0.1:18080 here: its launch agent goes before its tunnel ends.
    OU="$HOME/Library/LaunchAgents/com.github.0xS0nny.orbit.rack.plist"
    if [ -f "$OU" ]; then
      launchctl bootout "gui/$(id -u)/com.github.0xS0nny.orbit.rack" >/dev/null 2>&1
      rm -f -- "$OU" && echo "removed $OU (the rack's model at 127.0.0.1:18080 here)"
    fi
    [ -d "$HOME/Applications/Orbit.app" ] && rm -rf -- "$HOME/Applications/Orbit.app" && echo "removed $HOME/Applications/Orbit.app"
    for f in "$OB/orbit-app" "$OB/orbit-app.new"; do [ -e "$f" ] && rm -f "$f" && echo "removed $f"; done
    [ -L "$OB/orbit" ] && [ "$(readlink "$OB/orbit")" = orbit-app ] && rm -f "$OB/orbit" && echo "removed $OB/orbit (the short name)"
    [ -d "$OC/orbit-app" ] && rm -rf -- "$OC/orbit-app" && echo "removed $OC/orbit-app (the rack file and the app's key)"
    rm -f "${TMPDIR:-/tmp}/orbit-app.sock" "${TMPDIR:-/tmp}/orbit-app/status.json" 2>/dev/null
    rmdir "${TMPDIR:-/tmp}/orbit-app" 2>/dev/null
    return 0
  fi
  # An open window closes first (it would write its files again).
  if [ -n "$OR" ] && [ -S "$OR/orbit-app.sock" ]; then
    for b in "$OB/orbit-app" /usr/bin/orbit-app; do
      [ -x "$b" ] && "$b" --quit >/dev/null 2>&1 && { i=0; while [ -S "$OR/orbit-app.sock" ] && [ $i -lt 40 ]; do sleep 0.25; i=$((i + 1)); done; break; }
    done
  fi
  icon_styles_remove
  O2="$HOME/.local/share/icons/hicolor/256x256/apps"
  for f in "$OB/orbit-app" "$OB/orbit-app.new" "$OA/orbit-app.desktop" "$OA/orbit-app.desktop.new" "$OI/orbit-app.svg" "$O2/orbit-app.png"; do
    [ -e "$f" ] && rm -f "$f" && echo "removed $f"
  done
  [ -L "$OB/orbit" ] && [ "$(readlink "$OB/orbit")" = orbit-app ] && rm -f "$OB/orbit" && echo "removed $OB/orbit (the short name)"
  command -v update-desktop-database >/dev/null 2>&1 && { update-desktop-database -q "$OA" 2>/dev/null || true; }
  # The folders the installer made for these, where nothing else is in them now (rmdir takes empty ones only).
  [ -d "$OA" ] && [ -z "$(ls -A "$OA" 2>/dev/null | grep -vx 'mimeinfo.cache')" ] && rm -f "$OA/mimeinfo.cache"
  for d in "$OI" "${OI%/apps}" "$O2" "${O2%/apps}" "${OI%/scalable/apps}" "$HOME/.local/share/icons" "$OA"; do rmdir "$d" 2>/dev/null; done
  [ -d "$PLUGINS/orbit-app.bar" ] && echo "removed $PLUGINS/orbit-app.bar (the bar widget)"
  desktop_bits_remove
  old_name_remove
  # The rack's model at 127.0.0.1:18080 here (a computer that is not the head): its service goes before its tunnel ends.
  OU="$OC/systemd/user/orbit-app-rack.service"
  if [ -f "$OU" ]; then
    systemctl --user disable --now orbit-app-rack.service >/dev/null 2>&1
    rm -f -- "$OU" && echo "removed $OU (the rack's model at 127.0.0.1:18080 here)"
    systemctl --user daemon-reload >/dev/null 2>&1
  fi
  # Programs still holding the app's key (a chat's tunnel, a shared connection that waits) end now.
  if [ -f "$OC/orbit-app/id_ed25519" ]; then
    for p in $(pgrep -u "$(id -u)" -f -- "$OC/orbit-app/id_ed25519" 2>/dev/null); do kill "$p" 2>/dev/null; done
  fi
  if [ -n "$OR" ]; then
    for s in "$OR"/orbit-app-*; do
      [ -e "$s" ] || continue
      n=${s##*/}
      case "$n" in
        orbit-app-wait-* | orbit-app-home-* | orbit-app-x86_64.tar.gz | orbit-app-aarch64.tar.gz) rm -f -- "$s" ;;
        orbit-app-code-*) case "${n#orbit-app-code-}" in '' | *[!0-9]*) ;; *) rm -rf -- "$s" ;; esac ;;
        orbit-app-[0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f]-*)
          [ -S "$s" ] && { ssh -O exit -o ControlPath="$s" orbit-app >/dev/null 2>&1; rm -f -- "$s"; } ;;
      esac
    done
    rm -f -- "$OR/orbit-app.sock" "$OR/vade-app.sock" "$OR/orbit-app/status.json" "$OR/orbit-app/status.tmp"
    [ -d "$OR/orbit-app" ] && { rmdir "$OR/orbit-app" 2>/dev/null || true; }
  fi
  # The app's folder: its rack file, its own SSH key, the devices it trusts, its small settings.
  if [ -d "$OC/orbit-app" ]; then rm -rf -- "$OC/orbit-app" && echo "removed $OC/orbit-app (the rack file and the app's key)"; fi
  [ -d "$OC/vade-app" ] && rm -rf -- "$OC/vade-app" && echo "removed $OC/vade-app (the app's folder under its earlier name)"
  # The package (program, launcher entry, icon, Orbit's mark): only ours (an unrelated `orbit-app` would say otherwise).
  if command -v pacman >/dev/null 2>&1 && pacman -Qi orbit-app 2>/dev/null | grep -q 'rack of DGX Sparks'; then
    if sudo -n pacman -R --noconfirm orbit-app >/dev/null 2>&1; then echo "removed the orbit-app package"
    else echo "STAYS: the orbit-app package (it needs your password). Remove it with:  sudo pacman -R orbit-app"; ostay=1; fi
  fi
  # Orbit's mark in the Agents panel, where the installer put it (not a package's file).
  for f in "$ASSETS/orbit-app.svg" "$ASSETS/orbit-app-light.svg"; do
    [ -e "$f" ] || continue
    command -v pacman >/dev/null 2>&1 && pacman -Qqo "$f" >/dev/null 2>&1 && continue
    if rm -f -- "$f" 2>/dev/null || sudo -n rm -f -- "$f" 2>/dev/null; then echo "removed $f"
    else echo "STAYS: $f (a system folder). Remove it with:  sudo rm -f $f"; ostay=1; fi
  done
  return $ostay
}
