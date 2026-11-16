#!/bin/sh
# Sends a hardware event line to emulated Nickel, e.g. hw.sh usb plug add | hw.sh usb plug remove
E=${EMU:-$HOME/emu}
if [ -f "$E/firmware-version" ] && "$(dirname "$0")/in.sh" test -p /run/kobo/udev/fifo; then
  # Firmware 6 moved its FIFO into the guest's private /run mount; 5 still uses /tmp.
  exec timeout 5 "$(dirname "$0")/in.sh" sh -c 'echo "$1" > /run/kobo/udev/fifo' sh "$*"
fi
timeout 5 sh -c 'echo "$1" > "$2"' sh "$*" "$E/rootfs/emu/hwstatus"
