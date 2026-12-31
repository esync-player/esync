<p align="center"><img src="brand/github/esync-readme-banner.png" alt="eSync: unplug the feed, own the drive" width="100%"></p>

# eSync

A free music player and library app for Windows, Mac and Fedora Linux, with an AI DJ that builds radio-style shows from your own music, and two-way sync to an iPod running [Rockbox](https://www.rockbox.org/).

Everything runs on your computer. The DJ's AI and voices are free downloads that work offline; nothing about your library is uploaded.

## Download

Get the newest installer from [Releases](https://github.com/esync-player/esync/releases/latest):

- **Windows 10/11:** `eSync-<version>-setup.exe`. Installs for your user only (no admin needed) and updates itself.
- **Mac (Apple silicon, macOS 11+):** `eSync-<version>-mac.dmg`. Open it and drag eSync to Applications. The app isn't signed with an Apple Developer ID, so the first time you open it macOS blocks it: open **System Settings › Privacy & Security**, click **Open Anyway** next to "eSync was blocked", and confirm. After that it opens normally and updates itself.
- **Fedora Linux (64-bit Intel or AMD):** `eSync-<version>-fedora.rpm`. Double-click it and press Install (or run `sudo dnf install ./eSync-<version>-fedora.rpm`). It updates itself, asking for your password each time.

## Getting started

1. On first launch, pick the folder that holds your music (subfolders included). FLAC, MP3, AAC/M4A, Ogg, Opus and WAV all work.
2. The Library page reads your songs once. Give songs star ratings: the DJ leans on your favorites.
3. On the DJ page, press **Set up the DJ voice** (a one-time download, about 5 GB), then optionally **Get the studio voice** (3.6 GB, needs an NVIDIA graphics card on Windows or an Apple silicon Mac). Press **New show**, then **Play show**.
4. Have an iPod with Rockbox? Turn on "I have an iPod running Rockbox" in Settings to get the Device, Sync and Themes pages.

16 GB of memory is recommended for the AI intros and the studio voice. Without them the DJ uses its written intros.

## What's in it

- **Library and player:** browse, rate, edit tags, play (bit-perfect exclusive output on Windows), playlists and smart playlists, a tool that tidies album folders and track numbers (every change shown first and undoable), and eSync's own music visualizers that can stream to a Roku TV.
- **Lyrics:** words that scroll in time with the song in the main window, the mini player, the phone app, and over the visualizer (full screen and on the TV). They come from the song's tags or an `.lrc` file beside it, or, if you turn it on, from [LRCLIB](https://lrclib.net), a community library. Click a line to jump there.
- **DJ:** stations (Deep Cuts, Rediscover, Heavy Rotation, Forgotten Favorites, Fresh Arrivals) and shows of short themed sets with a spoken intro for each: a year, an album run, a featured guest, two artists who worked together, mood sets (the app listens to each song once to tell bright from dark and calm from intense), birthdays and album anniversaries of your artists, new albums coming from your favorites and music news that mentions them (from MusicBrainz, Wikidata and public music-news feeds; can be turned off). Pick your star sign for a daily set in its mood. Every pick says why it was chosen, skips count, and songs can be banned.
- **Ask the DJ:** type a mood, moment, artist, genre or era in plain words ("calm rainy night", "start mellow and build up, 45 minutes") and get a show made for it, each set taking a different side of the scene ("Snow coming down", "By the fire"). Songs are matched by style as well as by how they sound, and on a computer with the DJ's AI set up, it checks each song against its set. Songs crossfade, and the DJ talks over the ends; albums played in order stay gapless.
- **DJ voice:** a small language model (Llama 3.1 8B through llama.cpp) writes each intro from the set's facts, and a local voice reads it: 15 Kokoro voices, or the Maya1 studio voice. An Android phone can run the Kokoro voice Fenrir itself (a one-time download on the DJ page). Intros never invent facts; if the AI isn't available the DJ uses written lines.
- **iPod sync (Rockbox):** fast delta sync that detects renames and moves, two-way playlist sync, star ratings and play counts both ways, album art, optional conversion for the iPod copy, DJ shows with spoken intros on the iPod, built-in Rockbox themes, and firmware install with backup and restore for the iPod Classic.
- **iPod from an Android phone:** plug a Rockbox iPod into the phone and pick playlists, albums, artists or songs under Library > iPod. It only adds music; the computer's sync stays in charge.
- **Winamp, optional:** import ratings, play counts and playlists from Winamp on Windows.

## Your data

Settings, the library database and the DJ's history live in the app's data folder (`%APPDATA%\dev.rbsync.app` on Windows, `~/Library/Application Support/dev.rbsync.app` on Mac, `~/.local/share/dev.rbsync.app` and `~/.config/dev.rbsync.app` on Linux); the DJ's downloads live in the local data folder (`dj-voice`). Online lookups send only artist names (to MusicBrainz and Wikidata) and fetch public news feeds; turn them off on the DJ page. "Find lyrics online" (off until you turn it on) sends the playing song's artist, title, album and length to LRCLIB.

## Develop

Requirements: Rust (stable), Node 20+, and on Windows the WebView2 runtime.

```sh
npm install
npm run tauri dev      # run the app with live reload
npm run tauri build    # build an installer (add --no-bundle to skip signing)
cargo test -p rbsync_core
```

Code layout: `crates/core` (library, sync, DJ, firmware), `crates/player` (audio playback and analysis), `crates/maya` (studio-voice decoder), `src-tauri` (the app), `src` (the React/MUI interface), `firmware` (Rockbox patches, themes and the firmware build).

Every merge to `main` runs the *Release* workflow: it builds the Windows installer and the Mac app, signs them with the updater key (the `TAURI_SIGNING_PRIVATE_KEY` secret), and publishes them as a release and on the `app-updates` branch, which installed copies check every six hours. The Firmware workflow builds the Rockbox packages onto the `firmware-builds` branch.

## License

eSync is MIT licensed (see `LICENSE`). The Rockbox patches in `firmware/` are under Rockbox's GPL-2.0. The DJ downloads third-party models under their own licenses: Llama 3.1 (Llama 3.1 Community License), Kokoro (Apache-2.0), Maya1 (Apache-2.0), SNAC (MIT) and, to hear how songs feel, vibe-embed (Apache-2.0). The Android app includes sherpa-onnx (Apache-2.0) and ONNX Runtime (MIT). Pronunciations of names come from the CMU Pronouncing Dictionary (`crates/core/data/CMUDICT-LICENSE`).
