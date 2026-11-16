#!/bin/sh
# Emulator only. The production package contains neither this script nor the VNC backend.
export PATH=/sbin:/bin:/usr/sbin:/usr/bin
export PRODUCT=spaKoboBW PLATFORM=MT8113T-ntx INTERFACE=wlan0 WIFI=MT8113T WIFI_MODULE=wlan_drv_gen4m
export NICKEL_HOME=/mnt/onboard/.kobo LD_LIBRARY_PATH=/usr/local/Kobo LANG=en_US.UTF-8
export QT_IM_MODULE= QT_QPA_GENERIC_PLUGINS= QTWEBENGINE_DISABLE_SANDBOX=1
# Firmware 5 opens multiple WebEngine profiles; --single-process aborts there.
export QTWEBENGINE_CHROMIUM_FLAGS='--no-sandbox --no-zygote --disable-gpu'
export KOBO_DEBUG_STDOUT=1
[ -n "$EMU_QT_DEBUG" ] && export QT_DEBUG_PLUGINS=1
mkdir -p /run/kobo/udev
ln -sf /emu/hwstatus /tmp/nickel-hardware-status
: > /emu/syslog.log
/sbin/syslogd -O /emu/syslog.log -s 0
cd /usr/local/Kobo
echo $$ > /emu/nickel.pid
exec ./nickel -platform vnc:size=1072x1448:port=5900
