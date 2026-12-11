# Notes: hardware, USB and skin findings

## Tested unit
- iPod Classic (Rockbox target `ipod6g`, S5L8702, 64 MB RAM), Rockbox bootloader in NOR flash (2017 build shipped by Rockbox Utility).
- ~2 TB flash mod. MBR with a single FAT32 partition (type 0x0B) at sector 63. **4096-byte logical sectors**, 16 KiB clusters. No Apple firmware partition (normal for an ipod6g Rockbox-only install).
- Library: ~23k FLAC files (~660 GB).

## USB identity (as seen by Windows)
| Mode | VID:PID | bcdDevice | iProduct | Interfaces |
|---|---|---|---|---|
| Apple disk mode (ROM) | 05AC:1261 | 0x0001 | "iPod" | MSC only |
| Rockbox 4.0 stock, USB HID on (default) | 05AC:1261 | 0x0100 | "Rockbox media player" | composite: MSC + HID |
| Rockbox 4.0 stock, USB HID off | 05AC:1261 | 0x0100 | "Rockbox media player" | MSC only |
| Rockbox 4.0 + this patch, HID off | **1209:0001** | 0x0100 | "Rockbox media player" | MSC only |

- With HID on, Windows binds Apple's `AppleIPod.sys` (installed by iTunes/Apple Devices) to the 05AC:1261 composite device. It fails with Code 10 and no drive appears. Fixes: turn off *Settings > General Settings > System > USB HID* (no rebuild needed), or use the patched build so the Apple driver never matches.
- Rockbox's USB serial number changes on every boot, so Windows creates a new device instance each time.
- Rockbox cannot change VID/PID at runtime. It's compiled in (`firmware/export/config/ipod6g.h`, `USB_VENDOR_ID` / `USB_PRODUCT_ID`, used only by `firmware/usbstack/usb_core.c`).
- Car head units built on Sunplus SDKs special-case Apple VIDs for CarPlay/iAP before `usb-storage` sees them. A non-Apple VID with interface class 08/06/50 should be handled as a USB stick (not yet verified in the car).

## Known Rockbox issues hit
- `*PANIC* audio_reset_buffer(): OOM!` on play, plus "No Media" over USB, after the database grew to ~23k entries with *Database > Load to RAM* on. Setting Load to RAM off fixed both.
- A database scan path list accidentally limited to a few folders makes most of the library invisible in the Database view. Set *Directories to Scan* to `/Music` and run *Initialize Now*.
- While the database is building, USB connections can show "No Media". Let it finish.

## Skin (theme) gotchas on Rockbox 4.0
- `%Cl(x,y,w,h,...)` coordinates are relative to the viewport that contains `%Cd`.
- Each viewport clears its own rectangle when drawn, so order matters: a later viewport erases an earlier one where they overlap.
- Images (`%xd`) are drawn after all viewport text, so text can't sit on top of an image. Use `%dr` rectangles (drawn immediately) for shapes behind text.
- Text lines clear the full viewport width with the background colour. For a coloured row background in a skinned list (`%Lb`), use `%Vg(start,end,text)` + `%Vs(gradient)`.
- No commas or `#` inside conditionals `%?..<..|..>`. `%t()` accepts one decimal place (`0.2`, not `0.15`).
- Status-bar (`.sbs`) viewports also draw on the WPS. Hide large ones there with `%?if(%cs,=,2)<|%Vd(x)>`.
- Progress bars with `slider` + `backdrop` images render badly. A plain `%pb(..., noborder)` in a viewport whose background is the track colour works.
- Fonts loaded with `%Fl(id,file,glyphs)`: keep the glyph cache small to save RAM.
