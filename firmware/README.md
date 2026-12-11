# iPod Classic Rockbox firmware work

This folder holds the Rockbox firmware work done for a modded iPod Classic. It has three parts:

1. **A one-line firmware patch.** Rockbox normally identifies itself over USB with Apple's ID (`05AC:1261`). The patch makes it use a generic ID (`1209:0001`) instead, so car stereos and PCs treat the iPod as a plain USB drive rather than routing it to their Apple/CarPlay handling. It's based on the official **Rockbox 4.0 release** (git tag `v4.0-final`).
2. **An extended build (`ipod6g-custom`)**: 7 patches on newer upstream Rockbox. They contain the same USB-ID change, an out-of-memory fix, faster database lookups, smoother buffering, and a new **Shuffle Radio** feature. See [Extended build](#extended-build-ipod6g-custom). This is what the tested iPod runs now.
3. **Eleven original themes** (skins), with the scripts that generate, check and preview them.

Upstream Rockbox is GPL-2.0-or-later, and so are the patches.

## Target hardware

| | |
|---|---|
| Device | iPod Classic, 6th or 7th generation (80/120/160 GB era, "6G/6.5G/7G") |
| Rockbox target | `ipod6g` (SoC Samsung S5L8702) |
| Screen | 320×240 colour |
| Tested unit | 2 TB flash storage mod, MBR + one FAT32 partition with 4096-byte logical sectors |

Other iPods (Video, Nano, Mini, 1G–4G) use different Rockbox targets. **Do not install this build on them.**

## What's in here

```
firmware/
  patches/0001-ipod6g-non-Apple-usb-id.patch   the USB-ID change on Rockbox 4.0 (2 lines in ipod6g.h)
  patches/ipod6g-custom/0001..0007-*.patch     extended build: apply in order on upstream eafcc2c9de
  scripts/                                     build, verify, simulator and theme tools
  themes/<Name>/.rockbox/...                   theme files, laid out like the iPod's .rockbox folder
  docs/NOTES.md                                hardware/USB findings and Rockbox skin gotchas
```

## Using it from the eSync app

The app in this repository manages all of this, so none of the steps below have to be done by hand:

- **Themes:** all eleven themes are built into the app's Themes page (fonts included, with previews). Activate one and restart the iPod.
- **Firmware:** the Device page shows which build is installed and installs or rolls back a `rockbox.zip` with a backup. `builds.json` lists the builds (`custom` = the extended build below, `usbid`, `stock`), and the **Firmware** GitHub workflow (`.github/workflows/firmware.yml`, which runs `scripts/ci-build.sh`) builds `rockbox-custom.zip` and `rockbox-usbid.zip` whenever the patches change. Each package carries `.rockbox/rbsync-firmware.json` so the app knows which build it is.

To change the firmware, add or edit a patch in `patches/` (or `patches/ipod6g-custom/`), push, and install the new zip from the workflow run.

### Where the patches live

`patches/` in this repository is the **single source of truth**: it's what gets reviewed, what the Firmware workflow builds, and (from `main` only) what the app offers to install. Full Rockbox trees (a local checkout or a fork) are working copies made from it, so they can't drift unnoticed:

```bash
scripts/patches-to-branch.sh ~/rockbox-custom custom      # tree := base + our patches (branch rbsync-custom)
# ...edit, commit, build and test in the tree...
scripts/branch-to-patches.sh ~/rockbox-custom custom      # write the commits back to patches/ipod6g-custom/
```

Then commit the patch files here and open a pull request. Don't keep separate copies of the patches anywhere else.

To regenerate the theme extras after changing a theme: `scripts/stock-fonts.sh` (copies the stock Rockbox fonts a theme uses into it) and `scripts/previews.sh [Theme ...]` (simulator screenshots: `preview.png` and `preview-menu.png`).

## Build the firmware

The build needs Linux. On Windows, WSL2 with Ubuntu works (that's what was used here).

```bash
# 1. tools
sudo apt install build-essential git texinfo bison flex libgmp-dev libmpfr-dev libmpc-dev \
                 zlib1g-dev zip perl wget curl automake autoconf libtool libtool-bin python3

# 2. Rockbox source at the 4.0 release (git.rockbox.org may refuse clones; the GitHub mirror works)
git clone https://github.com/Rockbox/rockbox.git ~/rockbox
cd ~/rockbox && git checkout -b ipod6g-usbid v4.0-final

# 3. the ARM cross-compiler Rockbox 4.0 expects (gcc 4.9.4), takes ~10-30 min
sudo mkdir -p /opt/rbdev && sudo chown $USER /opt/rbdev
cd ~/rockbox/tools && ./rockboxdev.sh --target=a --prefix=/opt/rbdev

# 4. apply the patch
cd ~/rockbox && git am /path/to/firmware/patches/0001-ipod6g-non-Apple-usb-id.patch

# 5. build (normal build for ipod6g)
bash /path/to/firmware/scripts/build.sh build-usbid
#    output: ~/build-usbid/rockbox.ipod  (+ rockbox-info.txt)

# 6. confirm the new USB ID is really in the binary
bash /path/to/firmware/scripts/verify-usbid.sh
```

`scripts/build.sh <dir>` configures `--target=ipod6g --type=N` in `~/<dir>` and runs `make`. For the full `.rockbox` package (codecs, plugins) run `make zip` in that build folder.

## Extended build (ipod6g-custom)

Base: upstream Rockbox master at commit `eafcc2c9de` (2026-11-21, "manual: remove hwcodec screenshots and plugin doc"), i.e. `v4.0-final` + 2267 upstream commits. Apply the series in order:

| Patch | What it does |
|---|---|
| 0001 | Same non-Apple USB ID (`1209:0001`) as above |
| 0002 | **No more OOM panic.** The database commit no longer grabs all free memory; *Load to RAM* is skipped when the database would take more than ¼ of RAM; `audio_reset_buffer()` refuses to play (with a message) instead of panicking |
| 0003 | **Shuffle Radio** (root menu): endless shuffle that keeps a short queue (adds 15 when fewer than 5 remain) instead of loading the whole library into the playlist. Modes: True Random (no repeats, remembered across reboots), Radio Mix, Genre, Genre Drift, Decade, Time Machine, Singles & EPs, Album Sampler, Album Shuffle, Rediscover, Favorites. State in `.rockbox/shuffle_radio.dat` |
| 0004 | Database: in-memory CRC32 → offset filename index (8 bytes/track) so lookups don't scan the whole filename file when the RAM cache is off |
| 0005 | Buffering: wait on a semaphore instead of spinning with `sleep(0)` |
| 0006 | Shuffle Radio: specific "database not ready" messages; doesn't stop music first |
| 0007 | Shuffle Radio: acknowledge USB connect, which fixed "USB screen shows but no drive (Code 10)" |

```bash
cd ~/rockbox && git fetch origin && git checkout -b ipod6g-custom eafcc2c9de
git am /path/to/firmware/patches/ipod6g-custom/*.patch
mkdir -p ~/build-custom && cd ~/build-custom
../rockbox/tools/configure --target=ipod6g --type=N && make -j"$(nproc)" && make zip
```

It was built with the same gcc 4.9.4 toolchain as above. Note that `tools/rockboxdev.sh` at this base now builds gcc 9.5.0 by default, and either should work. Install the same way as below, but because `make zip` produces a full `rockbox.zip`, unzip it over the iPod's `.rockbox/` folder so plugins and codecs match the new core. Back up `.rockbox/` first.

Status: the series applies cleanly to `eafcc2c9de` and reproduces the branch exactly. A build of it (rockbox.ipod 1,167,956 B) was installed on the tested iPod on 2026-11-22. The fixes in 0002 and 0007 address problems seen on that unit. A long-term on-device test of Shuffle Radio's modes hasn't been recorded.

## Install on the iPod

This assumes Rockbox (bootloader + 4.0) is **already installed** with the official Rockbox Utility. This work never touches the bootloader.

1. Connect the iPod in Rockbox's USB mode (or disk mode: hold **Select + Play** while it boots).
2. **Back up** `.rockbox/rockbox.ipod`, `.rockbox/rockbox-info.txt` and `.rockbox/config.cfg` to the PC.
3. Copy the new `rockbox.ipod` (and `rockbox-info.txt`) into `.rockbox/` on the iPod, replacing the old ones.
4. Eject, unplug, reboot (hold **Menu + Select**).
5. Plug in again. It should now enumerate as `USB\VID_1209&PID_0001`, and Windows uses its built-in USB storage driver.

**Undo:** copy the backed-up `rockbox.ipod` back (via Rockbox USB mode or disk mode) and reboot.

### Install a theme

Copy the contents of `themes/<Name>/.rockbox/` onto the iPod's `.rockbox/` folder, then choose it in **Settings > Theme Settings > Browse Theme Files**. Each theme folder includes every font it uses (generated by the scripts below and committed, so a theme works on an iPod without Rockbox's font pack).

## Themes

| Theme | Idea |
|---|---|
| Plain / Plain Dark | quiet list UI, one accent colour, no images |
| Material | Material Design 3 dark palette, Roboto, rounded selection pill |
| Phosphor | green-screen terminal, ASCII progress bar, blinking cursor |
| Broadsheet | newspaper front page, serif headline, byline |
| Nightdrive | synthwave sunset + perspective grid |
| Side A | Now Playing is a cassette with spinning reels |
| Blueprint | drafting sheet with a grid, title block and spec table |
| Grid | Swiss poster, giant track number, title at the bottom |
| Pixel Quest | 8-bit RPG boxes, hearts for battery, EXP bar |
| Late Night | spinning vinyl record with the cover art on the label |

All of them keep the **top-left ~40×32 px** of the screen free of information (the tested unit's screen is damaged there) and avoid full-screen backdrops to save RAM.

Theme tooling (run inside WSL/Linux; paths default to this folder):

```bash
sudo apt install python3-pil imagemagick libsdl2-dev xvfb xdotool libfreetype-dev pkg-config \
                 fonts-roboto fonts-dejavu-core fonts-ibm-plex fonts-league-spartan fonts-lato
gcc -O2 -o ~/convttf ~/rockbox/tools/convttf.c $(pkg-config --cflags --libs freetype2)

bash scripts/fonts.sh        # Roboto .fnt for Material
bash scripts/fonts8.sh       # fonts for the eight newer themes -> themes/_fonts
python3 scripts/gen8.py      # (re)generate the eight newer themes
bash scripts/make-dark.sh    # Plain Dark from Plain
bash scripts/make-material.sh
bash scripts/check8.sh       # validate with Rockbox's checkwps (build it via tools/checkwps/buildall.sh)
```

Preview without the iPod: `scripts/build-sim.sh` builds the `ipod6g` UI simulator, and `scripts/sim.sh` / `scripts/preview8.sh` run it headless (Xvfb), press keys and take screenshots. The simulator needs a few music files in `~/build-sim/simdisk/Music/` for Now Playing screens.

## What works

- Patched 4.0 build boots and plays on the tested iPod. It enumerates as `1209:0001`, plain USB mass storage. Windows mounts it with the stock USBSTOR driver, so no Apple driver and no switching to disk mode.
- All themes pass Rockbox's `checkwps` and render correctly in the `ipod6g` simulator. They were copied to the iPod.

## Unfinished / not verified

- **Car head units not tested yet.** Making it mount the iPod was the reason for the USB-ID change, but no in-car test has happened.
- Themes were only checked in the simulator, not reviewed on the real screen (colours, contrast, animation speed).
- Apple disk mode still reports Apple's ID `05AC:1261`. That mode lives in the iPod's ROM and isn't changed by this.
- Every future Rockbox update needs the patch re-applied and a rebuild. Rockbox Utility may no longer auto-detect the iPod by USB ID (select the drive manually).
- Extended build: it's based on a development snapshot of Rockbox rather than a release, so expect upstream bugs too. Shuffle Radio hasn't had a long-term test, and none of the 7 patches have been submitted upstream.
- **Patch 0005 (buffering semaphore) is unmeasured.** It should save CPU and battery while a song waits for disk data, but nobody has measured that on the iPod. If it ever misbehaves, the worst case is the old behaviour, because the wait times out after one tick. To measure it, build `custom` once with and once without `0005` (delete the file from a scratch copy of the patch folder and run `ci-build.sh`), then on the iPod compare, for each build: *System > Debug > View CPU stats* during playback of a long FLAC/MP3 album, and a full-battery rundown with the same album on repeat and the screen off. Keep whichever is better; drop the patch if there's no measurable difference.

## Risks

- **Bricking: low.** Only `rockbox.ipod` (a file on the disk) is replaced. The bootloader in flash is never touched, and disk mode (Select + Play at boot) always works for putting the old file back. A wrong-target build (e.g. for another iPod model) could fail to boot, but disk mode still recovers it.
- **Data loss: possible if you're careless, not caused by the patch itself.** Back up the music library before any repartitioning or reformatting (none is needed here). Never let Windows "format" the drive if it shows "No Media".
- **Extended build replaces more files:** unzipping `rockbox.zip` overwrites the stock `.rockbox` contents (codecs, plugins, default themes), though not `config.cfg` or the database. Mixing an old core with new plugins (or vice versa) can crash, so keep the whole `.rockbox` backup for rollback.
- **Memory:** with a large library (~23k tracks), *Database > Load to RAM: Yes* caused an `audio_reset_buffer(): OOM!` panic and "No Media" over USB. Keep Load to RAM off. Heavy themes with big images use RAM too.
- **Settings file:** Rockbox rewrites `config.cfg` from memory when settings are saved. If you edit it on a PC, hard-reset (Menu + Select) before touching any menu or your edit is lost.
- **USB ID `1209:0001`** is pid.codes' shared test/private-use ID. It's fine for personal use, but don't ship a product with it.

## Font licences

The `.fnt` files are generated from these fonts and committed inside each theme. Stock Rockbox fonts (Terminus, Adobe Helvetica, Artwiz Snap, Jackash) are converted from Rockbox's own `fonts/*.bdf` by `scripts/stock-fonts.sh`. Sources: Roboto (Apache 2.0), DejaVu (Bitstream Vera licence), IBM Plex, League Spartan, Lato (SIL OFL 1.1), URW base35 (AGPL with font exception). Terminus, Adobe Helvetica and Artwiz/Jackash bitmaps ship with Rockbox itself.
