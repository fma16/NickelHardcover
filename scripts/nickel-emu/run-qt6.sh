#!/usr/bin/env bash
# One Qt 6 guest at a time (VNC port 5900). Stop with: amp orb service stop nickel-qt6
set -euo pipefail
D=$(dirname "$(readlink -f "$0")")
E=${EMU:-$HOME/emu-6.0.279225}
test -f "$E/firmware-version" || { echo 'Run setup-qt6.sh first.' >&2; exit 1; }
amp orb service stop nickel-qt6 >/dev/null 2>&1 || true
cp "$D/emu-start-qt6.sh" "$E/rootfs/emu-start-qt6.sh"
exec amp orb service start nickel-qt6 --command "EMU='$E' exec '$D/enter.sh' /emu-start-qt6.sh > '$E/logs/nickel.log' 2>&1"
