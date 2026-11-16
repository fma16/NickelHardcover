#!/usr/bin/env bash
# Genuine Qt 6 Nickel, with disposable sideloaded storage. No Kobo account needed.
# Firmware stays outside Git. VNC_PLUGIN must be Nickelite's rebuilt touch/repaint backend.
set -euo pipefail
D=$(dirname "$(readlink -f "$0")")
version=${1:-6.0.279225}
E=${EMU:-$HOME/emu-$version}
case "$version" in
  5.18.270971)
    url=https://ereaderfiles.kobo.com/firmwares/kobo12/Aug2026/qt6-update-5.18.270971.zip
    zip_hash=54ca98d7ffb8f7dd1f3edd92e854991a83593f261fed69d1c38b565f41517ef2
    nickel_hash=d3f39148d52779e3fad3bd4e642aa707c80324739a4ac1bfd0feae6e56f41f37 ;;
  6.0.274403)
    url=https://ereaderfiles.kobo.com/firmwares/kobo12/Sep2026/qt6-update-6.0.274403.zip
    zip_hash=31d1462b3c7ae9f850c04b752b654404407cc4605c50885318a876ddb3b9ce47
    nickel_hash=b22059eb126d355312f69abb9d1cafc72f0cf54ed4ffe5607eadda2d65670df7 ;;
  6.0.279225)
    url=https://ereaderfiles.kobo.com/firmwares/kobo12/Oct2026/qt6-update-6.0.279225.zip
    zip_hash=48b777179a79f68a5d1216e2a8ae20936f1bfacb6c5595351c9a6104b058f2ac
    nickel_hash=82c877261652bec2a7d601b1ac3007f48bd6f3b39dd1950b19d0869cb29a7a44 ;;
  *) echo "Unsupported firmware: $version" >&2; exit 1 ;;
esac
for command in curl unzip zstd sha256sum /usr/sbin/debugfs /usr/bin/qemu-arm-static; do
  command -v "$command" >/dev/null || { echo "Missing $command (install qemu-user-static zstd unzip e2fsprogs)" >&2; exit 1; }
done
"$D/binfmt.sh"
mkdir -p "$E/fw" "$E/logs"
if [[ ! -f $E/fw/firmware.zip ]]; then
  curl -fL --retry 3 "$url" -o "$E/fw/firmware.zip.part"
  mv "$E/fw/firmware.zip.part" "$E/fw/firmware.zip"
fi
echo "$zip_hash  $E/fw/firmware.zip" | sha256sum -c -
R=$E/rootfs
if [[ ! -x $R/usr/local/Kobo/nickel ]]; then
  unzip -p "$E/fw/firmware.zip" update.tar | tar -xOf - rootfs.img | zstd -dc > "$E/fw/rootfs.raw"
  mkdir -p "$R"
  /usr/sbin/debugfs -R "rdump / $R" "$E/fw/rootfs.raw" 2> "$E/fw/debugfs.log"
fi
echo "$nickel_hash  $R/usr/local/Kobo/libnickel.so.1.0.0" | sha256sum -c -
if [[ -n ${VNC_PLUGIN:-} ]]; then
  install -m755 "$VNC_PLUGIN" "$R/usr/lib/plugins/platforms/libqvnc.so"
else
  echo 'VNC_PLUGIN not supplied: the stock backend may display a blank screen.' >&2
fi

# Both battery names are used across the three firmware images.
B=$E/fakesys/devices/platform/pmic_battery.1/power_supply/battery
mkdir -p "$B" "$E/fakedev" "$R/emu" "$E/onboard/.kobo/Kobo"
printf '100\n' > "$B/capacity"
printf 'Full\n' > "$B/status"
printf '0\n' > "$B/time_to_full_now"
printf '4200000\n' > "$B/voltage_now"
printf '1\n' > "$B/present"
ln -sfn battery "$(dirname "$B")/mc13892_bat"
[[ -p $R/emu/hwstatus ]] || mkfifo "$R/emu/hwstatus"
config="$E/onboard/.kobo/Kobo/Kobo eReader.conf"
if [[ ! -e $config ]]; then
  printf '[ApplicationPreferences]\nCurrentLocale=en_US\nReadABookShown2=true\nSideloadedMode=true\n' > "$config"
fi
printf '%s\n' "$version" > "$E/firmware-version"
echo "Qt 6 emulation ready in $E (no hardware or cloud validation)."
