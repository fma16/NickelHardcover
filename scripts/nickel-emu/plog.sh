#!/bin/sh
# Prints the plugin's own syslog lines from the running emulation (NickelHook init noise removed).
D=$(dirname "$(readlink -f "$0")")
E=${EMU:-$HOME/emu}
if [ -f "$E/firmware-version" ]; then
  cat "$E/rootfs/emu/syslog.log"
else
  "$D/in.sh" /sbin/logread 2>&1
fi | grep -a 'NickelHardcover' | grep -a -v 'NickelHook' | cat -v | cut -c1-${COLS:-260} | tail -${1:-15}
