# eSync brand

Crimson `#D90429` (`#E1062C` on dark screens) on matte obsidian `#0A0A0C`, titanium white `#F2F2F4` text and gunmetal `#23252A` hairlines. Tokens: `brand-tokens.json`. The app's colours live in `src/theme.ts` (`BRAND`).

- `svg/`: master vectors. Hero mark (48 px and up), micro mark (16 to 32 px, a crimson `>` in a dark box) and the one-colour status mark.
- `github/`: README banner, avatar and hero images.
- `esync_menubarTemplate*.png`, `esync-tray.ico`: Mac menu bar and Windows tray icons, for when the app gets a tray icon.
- `play-store-512.png`: Android store listing icon.

Where the artwork is used:

| Place | Files |
| --- | --- |
| Windows app, taskbar, installer | `src-tauri/icons/icon.ico` (micro mark at 16 to 32 px, hero mark above), `src-tauri/windows/nsis-*.bmp` |
| Mac app | `src-tauri/icons/icon.icns` |
| Android launcher and notification | `src-tauri/icons/android/` (adaptive icon with a themed monochrome layer, `ic_stat_esync`) |
| Roku TV visualizer channel | `crates/core/roku/images/` |
| iPod Material theme | `firmware/themes/Material/` (recoloured; `firmware/scripts/make-material.sh` makes its images) |
