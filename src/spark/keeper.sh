#!/bin/bash
# orbit-app keeper: the one thing of the Orbit app that stays on, on the device that runs the rack.
# Once a minute it writes one line to ~/.orbit-app/history: the time, whether a model is ready,
# its name, the tokens written and read since the engine started (from Vade's own /metrics),
# the watts of the Sparks' graphics cards, and the rack's watts at the wall where a meter
# measures them and the plug's energy counter ("-" where none does). And it brings the model back after a power cut:
# if the app left a start in ~/.orbit-app/wanted, nothing runs, and this device started less
# than half an hour ago, it runs that start again (at most three times a day). When only this
# device restarted and Vade says the model the Sparks kept needs attention, it runs vade down
# first, as Vade asks.
#
#   keeper.sh          keep going, once a minute (what the service runs)
#   keeper.sh once     one line, then stop
D=${ORBIT_APP_KEEP:-$HOME/.orbit-app}
mkdir -p "$D"
export PATH="$HOME/.local/bin:$HOME/.vade/bin:$PATH"

# Runs a command on a Spark; "localhost" is this device itself (a Spark that runs the rack).
on() {
  local s=$1; shift
  if [ "$s" = localhost ]; then bash -c "$*"; else ssh -o BatchMode=yes -o ConnectTimeout=4 "$s" "$@"; fi
}

once() {
  local now status ready model endpoint out=0 in=0 watts=0 m s w
  now=$(date +%s)
  # The app's own start or stop runs: Vade is not asked now (with copies, its status takes each
  # Spark's lock, and the start would find one locked), and nothing is started by this either.
  local f p busy=
  for f in "$D/start.pid" "$D/stop.pid"; do p=$(cat "$f" 2>/dev/null) && kill -0 "$p" 2>/dev/null && busy=1; done
  if [ -n "$busy" ]; then status=; else status=$(vade status --json 2>/dev/null); fi
  # A Spark busy with another of Vade's operations: asked once more, as Vade advises.
  case "$status" in *"Retry shortly"*) sleep 2; status=$(vade status --json 2>/dev/null);; esac
  ready=0; echo "$status" | grep -q '"ready":true' && ready=1
  model=$(echo "$status" | sed -n 's/.*"model":"\([^"]*\)".*/\1/p' | head -1)
  endpoint=$(echo "$status" | sed -n 's/.*"endpoint":"\([^"]*\)".*/\1/p' | head -1)
  if [ "$ready" = 1 ] && [ -n "$endpoint" ]; then
    m=$(curl -fsS --max-time 5 "${endpoint%/v1}/metrics" 2>/dev/null)
    out=$(echo "$m" | awk '/^vade_tokens_completion_total/{s+=$NF}END{printf "%.0f", s}')
    in=$(echo "$m" | awk '/^vade_tokens_prompt_total/{s+=$NF}END{printf "%.0f", s}')
  fi
  # The Sparks as this device types them after ssh, one per line, written by the app.
  for s in $(cat "$D/sparks" 2>/dev/null); do
    w=$(on "$s" 'timeout 8 nvidia-smi --query-gpu=power.draw --format=csv,noheader,nounits' 2>/dev/null | head -1)
    watts=$(awk -v a="$watts" -v b="${w:-0}" 'BEGIN{printf "%.1f", a+b}')
  done
  # The rack at the wall: the Matter reader's last minute (while it is fresh), else the meter
  # command (one number in watts, for a Shelly, a Tasmota or any meter an agent wrote it for).
  # And the plug's own energy counter (kWh), where it has one: it keeps counting while nothing
  # here writes, so a gap is filled with what the plug measured.
  local wall=- counter=- age
  if [ -s "$D/meter.json" ]; then
    age=$(( now - $(stat -c %Y "$D/meter.json" 2>/dev/null || echo 0) ))
    if [ "$age" -lt 120 ]; then
      wall=$(sed -n 's/.*"avg":\([0-9.]*\).*/\1/p' "$D/meter.json")
      counter=$(sed -n 's/.*"kwh":\([0-9.]*\).*/\1/p' "$D/meter.json"); [ -n "$counter" ] || counter=-
    fi
  fi
  if [ -z "$wall" ] || [ "$wall" = - ]; then
    wall=-
    [ -x "$D/meter-command" ] && wall=$(timeout 10 "$D/meter-command" 2>/dev/null | grep -oE '[0-9]+(\.[0-9]+)?' | head -1)
    [ -n "$wall" ] || wall=-
  fi
  echo "$now $ready ${model:--} ${out:-0} ${in:-0} $watts $wall $counter" >> "$D/history"

  # Coming back after a power cut, or after this device alone restarted (an update, say) while
  # the Sparks kept the model: Vade then says it runs but is not healthy (its connection from
  # here is gone) and asks for vade down before another start. That is done here, as it asks.
  # Its errors count only when seen two minutes in a row, so that nothing passing is taken for it.
  [ -z "$busy" ] && [ -s "$D/wanted" ] && [ "$ready" = 0 ] || { rm -f "$D/unhealthy"; return 0; }
  local unhealthy=
  if echo "$status" | grep -q '"errors":\["' && ! echo "$status" | grep -q 'Retry shortly'; then
    unhealthy=1
  else
    rm -f "$D/unhealthy"
  fi
  if echo "$status" | grep -q '"phase":"\(starting\|loading\|running\|ready\)"'; then
    [ -n "$unhealthy" ] || return 0
    [ -e "$D/unhealthy" ] || { touch "$D/unhealthy"; return 0; }
  fi
  # Half an hour from when the system started, not from power-on: a wait at the disk's password
  # prompt (before the system starts) does not count. (ORBIT_APP_SINCE_BOOT: for the tests.)
  local up boot since; up=$(awk '{print int($1)}' /proc/uptime)
  boot=$(systemctl show -p UserspaceTimestampMonotonic --value 2>/dev/null)
  case "$boot" in '' | *[!0-9]*) boot=0 ;; esac
  since=${ORBIT_APP_SINCE_BOOT:-$((up - boot / 1000000))}
  [ "$since" -lt 1800 ] || return 0
  local today; today=$(date +%F)
  local tries; tries=$(grep -c "^$today" "$D/comebacks" 2>/dev/null)
  [ "${tries:-0}" -lt 3 ] || return 0
  for s in $(cat "$D/sparks" 2>/dev/null); do
    on "$s" true 2>/dev/null || return 0
  done
  echo "$today $(date +%T) $(cat "$D/wanted")" >> "$D/comebacks"
  if [ -n "$unhealthy" ]; then
    rm -f "$D/unhealthy"
    echo "$today $(date +%T) Vade said it needs attention: vade down first" >> "$D/comeback.log"
    vade down >> "$D/comeback.log" 2>&1
  fi
  # The words are the app's own start, as it ran it.
  vade $(cat "$D/wanted") >> "$D/comeback.log" 2>&1
}

case "${1:-}" in
  once) once ;;
  *) while :; do once; sleep 60; done ;;
esac
