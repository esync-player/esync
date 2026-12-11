#!/bin/bash
cd ~/rockbox
echo "--- usages"
grep -rn -E "USB_VENDOR_ID|USB_PRODUCT_ID" firmware apps bootloader | grep -v "export/config/" | head -20
echo "--- ipod6g.h now"
grep -n -E "USB_VENDOR_ID|USB_PRODUCT_ID" firmware/export/config/ipod6g.h
for b in build-stock build-usbid; do
  echo "--- $b: search for descriptor VID bytes"
  python3 - "$HOME/$b/rockbox.ipod" <<'EOF'
import sys
d=open(sys.argv[1],'rb').read()
for name,pat in [("05AC:1261",bytes([0xAC,0x05,0x61,0x12])),("1209:0001",bytes([0x09,0x12,0x01,0x00]))]:
    print(name, [hex(i) for i in range(len(d)) if d.startswith(pat,i)][:5])
print("header", d[:8])
EOF
done
