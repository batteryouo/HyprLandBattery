#!/usr/bin/env bash
# Run by swaync when a notification is clicked: focuses the sending app's window,
# for apps whose own activation request Hyprland only marks as urgent.
set -euo pipefail
app=${SWAYNC_DESKTOP_ENTRY:-${SWAYNC_APP_NAME:-}}
# The name comes from the notification sender and is spliced into a Lua expression.
[[ $app =~ ^[A-Za-z0-9._-]+$ ]] || exit 0
exec hyprctl dispatch "hl.dsp.focus({ window = \"class:(?i)^${app}\$\" })"
