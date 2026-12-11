#!/bin/bash
# Make a branch off v4.0-final with a non-Apple USB VID/PID for ipod6g.
# 0x1209 = pid.codes open-source VID, 0x0001 = its test/private-use PID.
set -eu
cd ~/rockbox
git checkout -q -B ipod6g-usbid v4.0-final
sed -i 's/^#define USB_VENDOR_ID 0x05AC$/#define USB_VENDOR_ID 0x1209/; s/^#define USB_PRODUCT_ID 0x1261$/#define USB_PRODUCT_ID 0x0001/' firmware/export/config/ipod6g.h
git diff --stat
git diff
git -c user.name=local -c user.email=local@localhost commit -qam "ipod6g: use non-Apple USB VID/PID (1209:0001) so car head units mount it as plain mass storage"
git log -1 --oneline
