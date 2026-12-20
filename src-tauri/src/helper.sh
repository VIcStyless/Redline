#!/bin/sh
# Redline root helper. Started once per game session with pkexec, it reads one command per
# line on stdin and answers on stdout. Every change is pushed to an undo stack first:
# RESTORE (or stdin closing because Redline exited or crashed) undoes everything in
# reverse order. It only writes to a short allow-list of sysfs files.
set -f
umask 077
PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
UNDO=$(mktemp /run/redline-undo.XXXXXX) || exit 1
RULE=/etc/ananicy.d/99-redline.rules

say() { printf '%s\n' "$*"; }

allowed() {
  case "$1" in *..*|*//*|*' '*) return 1 ;; esac
  case "$1" in
    /sys/devices/system/cpu/cpu[0-9]*/cpufreq/scaling_governor) return 0 ;;
    /sys/devices/system/cpu/cpu[0-9]*/cpufreq/energy_performance_preference) return 0 ;;
    /sys/devices/platform/asus-nb-wmi/hwmon/hwmon[0-9]*/pwm1_enable) return 0 ;;
    /sys/bus/pci/devices/????:??:??.?/power/control) return 0 ;;
    /sys/bus/pci/devices/????:??:??.?/power_dpm_force_performance_level) return 0 ;;
    /sys/class/thermal/cooling_device[0-9]*/cur_state)
      [ "$(cat "${1%/cur_state}/type" 2>/dev/null)" = "TCC Offset" ] && return 0 ;;
  esac
  return 1
}
okval() { case "$1" in ''|*[!a-z0-9_]*) return 1 ;; esac; return 0; }
okiface() { case "$1" in ''|*[!a-zA-Z0-9_.-]*) return 1 ;; esac; return 0; }
push() { printf '%s\n' "$*" >>"$UNDO"; say "SNAP $*"; }

w() { # w path value  (write without snapshot)
  allowed "$1" && okval "$2" && printf '%s' "$2" >"$1" 2>/dev/null
}

do_set() {
  if ! allowed "$1" || ! okval "$2"; then say "ERR rechazado: $1"; return; fi
  old=$(cat "$1" 2>/dev/null) || { say "ERR no se puede leer $1"; return; }
  push W "$1" "$old"
  if printf '%s' "$2" >"$1" 2>/dev/null; then say OK; else say "ERR no se pudo escribir $1"; fi
}

do_gov() {
  okval "$1" || { say "ERR gobernador"; return; }
  # Globbing is off for the whole script (set -f) so command arguments are never
  # expanded; this loop is the one place that needs it.
  set +f
  dirs=$(echo /sys/devices/system/cpu/cpu[0-9]*/cpufreq)
  set -f
  for c in $dirs; do
    [ -d "$c" ] || continue
    # EPP goes on the stack first so the governor is restored before it.
    [ -e "$c/energy_performance_preference" ] && push W "$c/energy_performance_preference" "$(cat "$c/energy_performance_preference")"
    push W "$c/scaling_governor" "$(cat "$c/scaling_governor")"
    printf '%s' "$1" >"$c/scaling_governor" 2>/dev/null || { say "ERR gobernador $c"; return; }
  done
  say OK
}

do_wifi() {
  okiface "$1" || { say "ERR interfaz"; return; }
  old=$(iw dev "$1" get power_save 2>/dev/null | awk -F': ' '{print $2}')
  [ -n "$old" ] || { say "ERR iw"; return; }
  push WIFI "$1" "$old"
  iw dev "$1" set power_save off && say OK || say "ERR iw set"
}

scx_wait() { i=0; while [ "$i" -lt 40 ]; do [ "$(cat /sys/kernel/sched_ext/state)" = "$1" ] && return 0; sleep 0.25; i=$((i+1)); done; return 1; }

do_scx() {
  st=$(cat /sys/kernel/sched_ext/state 2>/dev/null) || { say "ERR sin sched_ext"; return; }
  [ "$st" = disabled ] || { say "ERR ya hay un planificador sched_ext"; return; }
  push SCX disabled
  timeout 25 scxctl start -s lavd -m gaming >/dev/null 2>&1
  scx_wait enabled && say OK || say "ERR scx_lavd no arrancó"
}

do_rule() {
  [ -e "$RULE" ] && { say OK; return; }
  systemctl is-active -q ananicy-cpp && push ANANICY restart
  push RULE absent
  printf '%s\n' '{ "name": "FortniteClient-", "type": "Game" }' \
                '{ "name": "FortniteClient-Win64-Shipping.exe", "type": "Game" }' \
                '{ "name": "FortniteClient-Win64-Shipping_EAC_EOS.exe", "type": "Game" }' >"$RULE"
  chmod 644 "$RULE"
  systemctl is-active -q ananicy-cpp && systemctl restart ananicy-cpp
  say OK
}

undo_line() { # one undo record: KIND A B
  case "$1" in
    W) w "$2" "$3" ;;
    WIFI) okiface "$2" && okval "$3" && iw dev "$2" set power_save "$3" ;;
    SCX) if [ "$(cat /sys/kernel/sched_ext/state 2>/dev/null)" != disabled ]; then timeout 25 scxctl stop >/dev/null 2>&1; scx_wait disabled; fi ;;
    RULE) rm -f "$RULE" ;;
    ANANICY) systemctl is-active -q ananicy-cpp && systemctl restart ananicy-cpp ;;
  esac
}

restore() {
  [ -s "$UNDO" ] || return 0
  tac "$UNDO" | while read -r k a b; do undo_line "$k" "$a" "$b"; done
  : >"$UNDO"
}

finish() { restore; rm -f "$UNDO"; }
trap 'finish; exit 0' TERM INT HUP

say READY
while IFS= read -r line; do
  # shellcheck disable=SC2086
  set -- $line
  cmd=${1:-}; [ $# -gt 0 ] && shift
  case "$cmd" in
    SET) do_set "${1:-}" "${2:-}" ;;
    GOV) do_gov "${1:-}" ;;
    WIFI) do_wifi "${1:-}" ;;
    SCX) do_scx ;;
    RULE) do_rule ;;
    UNDO) undo_line "${1:-}" "${2:-}" "${3:-}"; say OK ;;
    RESTORE) restore; say DONE ;;
    QUIT) break ;;
    PING) say PONG ;;
    *) say "ERR comando desconocido" ;;
  esac
done
finish
say BYE
