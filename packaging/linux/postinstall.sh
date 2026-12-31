#!/bin/sh
# Lets the chat buttons work without a restart.
if [ -S /run/udev/control ]; then
    modprobe uinput
    udevadm control --reload
    udevadm trigger --action=change --sysname-match=uinput
fi 2>/dev/null || true

echo "==> kingsmerchant needs a KDE Plasma 6 Wayland session. Start it from the app menu."
