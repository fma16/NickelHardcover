#!/usr/bin/env bash
# Installs KoboRoot.tgz (Qt 5) or BookwiseNickel-qt6.zip into disposable emulation.
# Restart Nickel afterwards: the plugin is loaded at startup.
# usage: EMU=... install.sh [KoboRoot.tgz|BookwiseNickel-qt6.zip]
set -euo pipefail
D=$(dirname "$(readlink -f "$0")")
E=${EMU:-$HOME/emu}
archive=${1:-$D/../../KoboRoot.tgz}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
adds=$E/onboard/.adds/NickelHardcover
mkdir -p "$adds"
if [[ $archive == *.zip ]]; then
  unzip -q "$archive" -d "$tmp"
  tar -xzf "$tmp/.kobo/Kobo.tgz" -C "$tmp"
  install -D "$tmp/imageformats/libhardcover.so" "$E/rootfs/usr/local/Kobo/imageformats/libhardcover.so"
  cp -f "$tmp/.adds/NickelHardcover/"* "$adds/"
else
  tar -xzf "$archive" -C "$tmp"
  install -D "$tmp/usr/local/Kobo/imageformats/libhardcover.so" "$E/rootfs/usr/local/Kobo/imageformats/libhardcover.so"
  cp -f "$tmp/mnt/onboard/.adds/NickelHardcover/"* "$adds/"
fi
# The hook starts ".adds/NickelHardcover/CLI" (hook/src/files.h) while the archive ships
# "cli": the same file on the Kobo's FAT storage, two different names here.
cp -f "$adds/cli" "$adds/CLI"
ls -l "$E/rootfs/usr/local/Kobo/imageformats/libhardcover.so" "$adds"
