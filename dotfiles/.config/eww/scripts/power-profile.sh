#!/usr/bin/env bash
# `get`: prints true when power-profiles-daemon is in power-saver mode.
# `toggle`: switches between power-saver and balanced.
set -euo pipefail

property=(org.freedesktop.UPower.PowerProfiles /org/freedesktop/UPower/PowerProfiles
  org.freedesktop.UPower.PowerProfiles ActiveProfile)
# busctl instead of powerprofilesctl: this runs on every poll and powerprofilesctl starts Python.
active=$(busctl get-property "${property[@]}" 2>/dev/null || echo 's "unavailable"')

case "${1:-}" in
  get) [[ $active == 's "power-saver"' ]] && echo true || echo false ;;
  toggle)
    [[ $active == 's "power-saver"' ]] && next=balanced || next=power-saver
    busctl set-property "${property[@]}" s "$next" ;;
  *) echo "Usage: power-profile.sh {get|toggle}" >&2; exit 2 ;;
esac
