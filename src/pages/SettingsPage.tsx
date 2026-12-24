import { Box, Card, CardContent, FormControlLabel, Stack, Switch, MenuItem, TextField, ToggleButton, ToggleButtonGroup, Typography } from "@mui/material";
import type { ThemePref } from "../App";
import { ReactNode, useEffect, useRef, useState } from "react";
import { Alert, Button } from "@mui/material";
import { api } from "../api";
import { invoke } from "@tauri-apps/api/core";
import FolderField from "../components/FolderField";
import { CloudBrowse, CloudService, CopyFormat, DriveFolder, DriveStatus, Settings } from "../api";
import { FORMATS, formatInfo } from "../formats";
import { AboutSection } from "../components/Updates";
import { android, isIOS, isPhone, os } from "../platform";
import { usePlayer } from "../player/PlayerContext";
import { useVisPrefs, KeyboardStyle, VisPrefs } from "../vis/prefs";
import { setKeyboardLighting } from "../vis/keyboard";
import { KEY_SHOWS } from "../vis/keys/shows";
import { useLyricsOnline } from "../lyrics/lyrics";
import { PhoneCheckList } from "../phone/PhoneCheck";

/** Phone: the visualizer behind the menus. */
function BackgroundVisSection() {
  const [prefs, setPrefs] = useVisPrefs();
  return (
    <Section title="Visualizer behind the menus">
      <Toggle label="Run the visualizer dimmed behind the menus" checked={prefs.background} onChange={(v) => setPrefs({ background: v })} />
      <Typography variant="body2" color="text.secondary">
        It draws small and slowly back there, and stops when nothing is playing or the screen is off. Tap Visualizer for full quality.
      </Typography>
      <Stack direction="row" alignItems="center" spacing={1.5}>
        <Typography variant="body2">Frames a second</Typography>
        <ToggleButtonGroup exclusive size="small" value={prefs.backgroundFps} disabled={!prefs.background} aria-label="Background frames a second"
          onChange={(_, v) => v && setPrefs({ backgroundFps: v })}>
          {[15, 20, 30].map((f) => <ToggleButton key={f} value={f} sx={{ px: 2.5 }}>{f}</ToggleButton>)}
        </ToggleButtonGroup>
      </Stack>
    </Section>
  );
}

function LyricsSection() {
  const [online, setOnline] = useLyricsOnline();
  const [prefs, setPrefs] = useVisPrefs();
  return (
    <Section title="Lyrics">
      <Toggle label="Find lyrics online" checked={online} onChange={setOnline} />
      <Typography variant="body2" color="text.secondary">
        Lyrics in a song's own file, or in an .lrc file beside it, always show. With this on, eSync looks up the rest on LRCLIB, a free library its users write:
        it sends the playing song's artist, title, album and length, and nothing about you. What it finds is kept on this {isPhone ? "device" : "computer"}.
      </Typography>
      <Toggle label={isPhone ? "Show lyrics over the visualizer" : "Show lyrics over the full-screen visualizer and on the TV"} checked={prefs.lyrics} onChange={(v) => setPrefs({ lyrics: v })} />
    </Section>
  );
}

/** Computer: Logitech keyboard lights put on a show to the music. */
function KeyboardSection() {
  const [prefs, setPrefs] = useVisPrefs();
  const [status, setStatus] = useState<{ supported: boolean; active: boolean; message: string | null } | null>(null);
  useEffect(() => {
    const check = () => invoke<{ supported: boolean; active: boolean; message: string | null }>("kb_status").then(setStatus).catch(() => {});
    check();
    const t = window.setInterval(check, 2000);
    return () => window.clearInterval(t);
  }, []);
  if (status && !status.supported) return null;
  const change = (p: Partial<Pick<VisPrefs, "keyboard" | "keyboardStyle" | "keyboardCover">>) => {
    setPrefs(p);
    setKeyboardLighting({ ...prefs, ...p });
  };
  return (
    <Section title="Keyboard lighting">
      <Toggle label="Light up the keyboard to the music" checked={prefs.keyboard} onChange={(v) => change({ keyboard: v })} />
      <Typography variant="body2" color="text.secondary">
        For Logitech G keyboards with per-key lighting, like the G815 (Logitech G HUB must be running). While music plays, every key lights on its own,
        and drops flash the whole board. G HUB's own lighting comes back when the music stops.
      </Typography>
      {prefs.keyboard && (
        <>
          <Stack spacing={1}>
            <Typography variant="body2">Look</Typography>
            <ToggleButtonGroup exclusive size="small" value={prefs.keyboardStyle} onChange={(_, v) => v && change({ keyboardStyle: v })}
              aria-label="Keyboard light show" sx={{ flexWrap: "wrap" }}>
              {KB_STYLES.map(([v, name]) => <ToggleButton key={v} value={v} sx={{ px: 2 }}>{name}</ToggleButton>)}
            </ToggleButtonGroup>
            <Typography variant="body2" color="text.secondary">{KB_STYLES.find(([v]) => v === prefs.keyboardStyle)?.[2]}</Typography>
          </Stack>
          <Toggle label="Match the visualizer on screen" checked={prefs.keyboardMatch} onChange={(v) => setPrefs({ keyboardMatch: v })} />
          <Typography variant="body2" color="text.secondary">
            {`These visualizers have a keyboard show of their own, which takes over while one is showing: ${Object.keys(KEY_SHOWS).map((n) => n.replace("eSync · ", "")).join(", ")}.`}
          </Typography>
          <Toggle label="Colours from the album cover" checked={prefs.keyboardCover} onChange={(v) => change({ keyboardCover: v })} />
        </>
      )}
      {prefs.keyboard && status?.message && <Alert severity="info">{status.message}</Alert>}
      {prefs.keyboard && status?.active && <Typography variant="body2" color="success.main">Lighting the keyboard now.</Typography>}
    </Section>
  );
}

const KB_STYLES: [KeyboardStyle, string, string][] = [
  ["shockwave", "Shockwave", "Kicks roll shockwaves across the keys, snares slash across, hi-hats spark single keys."],
  ["ripples", "Ripples", "Every hit drops a ripple somewhere on the board, like rain on dark water."],
  ["comets", "Comets", "Kicks launch comets racing along the rows with long tails; snares send one up the board."],
  ["fire", "Fire", "Flames rise from the space bar, fed by the bass; kicks flare them up, snares throw sparks."],
  ["aurora", "Aurora", "Slow curtains of light sway across the keys and shimmer on every kick."],
  ["mix", "Mix", "Changes look on each drop and every 40 seconds or so."],
];

export default function SettingsPage({ settings, onChange, themePref, onThemeChange, windows }: {
  settings: Settings;
  onChange: (s: Settings) => void;
  themePref: ThemePref;
  onThemeChange: (p: ThemePref) => void;
  /** The computer: its Windows section. */
  windows?: ReactNode;
}) {
  const set = <K extends keyof Settings>(k: K, v: Settings[K]) => onChange({ ...settings, [k]: v });
  return (
    <Stack spacing={isPhone ? 2 : 3} sx={{ maxWidth: 760 }}>
      <Section title="Appearance">
        <ToggleButtonGroup exclusive value={themePref} onChange={(_, v) => v && onThemeChange(v)} aria-label="Theme" size="small">
          <ToggleButton value="light" sx={{ px: 3 }}>Light</ToggleButton>
          <ToggleButton value="dark" sx={{ px: 3 }}>Dark</ToggleButton>
          <ToggleButton value="system" sx={{ px: 3 }}>{isPhone ? "Match phone" : os === "macos" ? "Match macOS" : os === "linux" ? "Match system" : "Match Windows"}</ToggleButton>
        </ToggleButtonGroup>
        {!isPhone && <Typography variant="body2" color="text.secondary">For eSync's standard look. Skins have colours of their own.</Typography>}
      </Section>

      {windows}

      {/* Android phones differ; every iPhone and iPad that runs eSync has it all. */}
      {isPhone && !isIOS && (
        <Section title="This phone">
          <PhoneCheckList />
        </Section>
      )}

      {isPhone && <BackgroundVisSection />}

      <LyricsSection />

      {!isPhone && <KeyboardSection />}

      {isPhone && (
        <Section title="Music on this phone">
          {isIOS ? (
            <Typography variant="body2" color="text.secondary">{"In the Files app: On My iPhone (or iPad) › eSync › Music. Copy your songs there from a computer (Finder, or the Apple Devices app on Windows), or save them there from any app."}</Typography>
          ) : (
            <FolderField label="Music folder" value={settings.library_root} onChange={(v) => set("library_root", v)}
              helperText="The folder on this phone that holds your songs, subfolders included. Copy music here from your computer." />
          )}
          <MusicAccess />
        </Section>
      )}

      {isPhone && (
        <Section title="Music in the cloud">
          <DriveSection onLibraryMoved={() => api.getSettings().then(onChange)} />
        </Section>
      )}

      {!isPhone && <>
      <Section title="Library">
        <FolderField label="Music library folder" value={settings.library_root} onChange={(v) => set("library_root", v)}
          helperText="Everything in here is mirrored to the iPod's Music folder." />
        <Toggle label="I have an iPod running Rockbox (adds the iPod window)" checked={settings.ipod} onChange={(v) => set("ipod", v)} />
        <Toggle label="Remove songs from the iPod when they're deleted from the library" checked={settings.delete_removed} onChange={(v) => set("delete_removed", v)} />
        <Toggle label="Verify every copy with a checksum (slower)" checked={settings.verify_hash} onChange={(v) => set("verify_hash", v)} />
        <Toggle label="Update the Rockbox database after each sync (keeps play counts and ratings)" checked={settings.rebuild_database} onChange={(v) => set("rebuild_database", v)} />
        <TextField type="number" label="Copy at most this many GB per sync (0 = no limit)" value={settings.batch_gb ?? 0}
          onChange={(e) => set("batch_gb", Math.max(0, Math.floor(Number(e.target.value) || 0)))}
          helperText="Big syncs run in smaller batches. Whatever is left is copied by the next sync." sx={{ maxWidth: 360 }} />
      </Section>

      <Section title="Phone app">
        <Toggle label="Share with eSync on my phone" checked={settings.share_with_phone ?? false} onChange={(v) => set("share_with_phone", v)} />
        <Typography variant="body2" color="text.secondary">
          For a library folder that Google Drive, Dropbox, OneDrive or Nextcloud backs up: eSync leaves your ratings, play counts and song details in a small
          ".esync" folder inside it, and brings back what you rated and played on the phone.
        </Typography>
      </Section>

      <Section title="CD rips">
        <Toggle label="Watch for new CD rips and offer to fix their albums" checked={settings.rip_watch ?? true} onChange={(v) => set("rip_watch", v)} />
        <Typography variant="body2" color="text.secondary">
          When a rip finishes in your library folder (for example with Exact Audio Copy), eSync checks the rip log and offers to fit the CD into
          the album: CD tracks first, songs only on the other copy after them, file names, tags and a cover.
        </Typography>
        <Toggle label="Fix good rips on their own (eSync still asks when an older copy would be replaced or the rip log shows errors)" checked={settings.rip_auto_fix ?? true} onChange={(v) => set("rip_auto_fix", v)} />
        <Toggle label="Pause Google Drive, OneDrive and Dropbox while an album is being fixed (they start again afterwards)" checked={settings.pause_cloud ?? true} onChange={(v) => set("pause_cloud", v)} />
        <FolderField label="Set-aside folder" value={settings.set_aside_dir ?? ""} onChange={(v) => set("set_aside_dir", v)}
          helperText={settings.set_aside_dir ? "Older copies replaced by a CD go here, nothing is deleted." : "Older copies replaced by a CD go here, nothing is deleted. Empty: a folder next to your library, named after it with \"-Set-Aside\"."} />
      </Section>

      <Section title="Album art">
        <Toggle label="Add cover art for Rockbox (cover.jpg in each album folder)" checked={settings.art_enabled} onChange={(v) => set("art_enabled", v)} />
        {settings.art_enabled && (
          <TextField select label="Cover size" value={settings.art_max_size} onChange={(e) => set("art_max_size", Number(e.target.value))}
            helperText="Covers are saved as baseline JPEGs, the only kind Rockbox can show. Your library files aren't changed." sx={{ maxWidth: 360 }}>
            {[200, 250, 300, 400, 500].map((n) => <MenuItem key={n} value={n}>{n} × {n}{n === 300 ? " (recommended)" : ""}</MenuItem>)}
          </TextField>
        )}
      </Section>

      <Section title="Transcoding">
        <TextField select label="Default iPod format" value={settings.transcode} onChange={(e) => set("transcode", e.target.value as CopyFormat)} sx={{ maxWidth: 420 }}
          helperText={`${formatInfo(settings.transcode).help} Each iPod can have its own format on the Sync page.`}>
          {FORMATS.map((f) => <MenuItem key={f.value} value={f.value}>{f.label}</MenuItem>)}
        </TextField>
        {settings.transcode !== "off" && <FfmpegStatus />}
      </Section>

      <Section title="Playlists and ratings">
        <FolderField label="Playlist folder" value={settings.extra_playlist_dir} onChange={(v) => set("extra_playlist_dir", v)}
          helperText="Your playlists are .m3u8 files here. Any .m3u or .m3u8 file you put here is a playlist too." />
        <Toggle label="Sync star ratings and play counts both ways with the iPod" checked={settings.sync_ratings} onChange={(v) => set("sync_ratings", v)} />
      </Section>

      <Section title="Winamp (optional)">
        <Typography variant="body2" color="text.secondary">
          Your ratings, play counts and playlists are kept here, so Winamp isn't needed. If you also use Winamp, you can bring its
          ratings and playlists in, or keep it up to date with yours.
        </Typography>
        <FolderField label="Winamp playlist folder" value={settings.winamp_dir} onChange={(v) => set("winamp_dir", v)}
          helperText="Usually %APPDATA%\Winamp\Plugins\ml\playlists. Its library is in the folder above it." />
        <WinampImport />
        <Toggle label="Keep Winamp updated with my ratings and play counts" checked={settings.winamp_export} onChange={(v) => set("winamp_export", v)} />
      </Section>
      </>}

      <Section title="About and updates">
        <AboutSection />
      </Section>
    </Stack>
  );
}


function FfmpegStatus() {
  const [path, setPath] = useState<string | null | undefined>(undefined);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const install = async () => {
    setBusy(true);
    setError(null);
    try {
      setPath(await api.installFfmpeg());
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };
  // Install automatically the first time a conversion format is chosen.
  useEffect(() => {
    api.ffmpegStatus().then((p) => {
      setPath(p);
      if (!p) install();
    }).catch(() => setPath(null));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  if (path === undefined) return null;
  if (path) return <Alert severity="success">ffmpeg is installed and ready.</Alert>;
  if (busy) return <Alert severity="info">Installing ffmpeg for you. This takes about a minute.</Alert>;
  return (
    <Alert severity="warning" action={<Button color="inherit" onClick={install}>Try again</Button>}>
      ffmpeg couldn't be installed automatically.{error && ` ${error}`}
    </Alert>
  );
}

function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <Card sx={{ bgcolor: "background.paper" }}>
      <CardContent>
        <Typography variant="h6" sx={{ mb: 2 }}>{title}</Typography>
        <Stack spacing={2}>{children}</Stack>
      </CardContent>
    </Card>
  );
}

function WinampImport() {
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<{ ok: boolean; text: string } | null>(null);
  const run = async () => {
    setBusy(true);
    setMsg(null);
    try {
      const r = await api.winampImport();
      const kept = r.playlists_kept ? ` (${r.playlists_kept} you already had were left alone)` : "";
      setMsg({ ok: true, text: `Brought in ${r.ratings} rating(s), ${r.plays} play count(s) and ${r.playlists} playlist(s)${kept}.` });
    } catch (e) {
      setMsg({ ok: false, text: String(e) });
    } finally {
      setBusy(false);
    }
  };
  return (
    <Stack spacing={1} alignItems="flex-start">
      <Button variant="outlined" onClick={run} disabled={busy}>{busy ? "Importing…" : "Import from Winamp"}</Button>
      <Typography variant="caption" color="text.secondary">
        Winamp's ratings replace these where Winamp's were changed more recently, play counts keep the higher number, and playlists you don't have yet are copied in.
      </Typography>
      {msg && <Alert severity={msg.ok ? "success" : "warning"}>{msg.text}</Alert>}
    </Stack>
  );
}

/** Phone: Android asks once whether eSync may read the music folders. */
function MusicAccess() {
  const [ok, setOk] = useState(() => android?.hasMusicAccess() ?? true);
  useEffect(() => {
    const again = () => setOk(android?.hasMusicAccess() ?? true);
    document.addEventListener("visibilitychange", again);
    return () => document.removeEventListener("visibilitychange", again);
  }, []);
  if (ok) return null;
  return (
    <Alert severity="warning" action={<Button color="inherit" onClick={() => android?.askMusicAccess()}>Allow</Button>}>
      eSync can't see your music yet. Allow access, then come back.
    </Alert>
  );
}

const SERVICES: { id: CloudService; name: string; hint?: string }[] = [
  { id: "google", name: "Google Drive" },
  { id: "dropbox", name: "Dropbox" },
  { id: "onedrive", name: "OneDrive" },
  { id: "webdav", name: "Nextcloud / WebDAV", hint: "Nextcloud, ownCloud, a home NAS (Synology, QNAP), pCloud, Koofr and other WebDAV servers" },
];

const openPage = (url: string) => {
  if (android) android.openUrl(url);
  else window.open(url, "_blank");
};

/** Phone: play the music folder kept on a cloud service (Google Drive, Dropbox, OneDrive, WebDAV), streaming or downloaded, like a music service. */
function DriveSection({ onLibraryMoved }: { onLibraryMoved: () => void }) {
  const [st, setSt] = useState<DriveStatus | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [name, setName] = useState("Music");
  const [found, setFound] = useState<DriveFolder[] | null>(null);
  const [dl, setDl] = useState<{ done: number; total: number } | null>(null);
  const [pick, setPick] = useState<CloudService | null>(null);
  const [dav, setDav] = useState({ url: "", user: "", password: "" });

  const { setTracks } = usePlayer();
  const reload = () => api.libraryLoad().then(setTracks);
  const refresh = () => api.driveStatus().then((s) => {
    setSt(s);
    if (s.sign_in_error) setError(s.sign_in_error);
  }).catch(() => {});
  useEffect(() => {
    refresh();
    const t = setInterval(refresh, 3000);
    const u1 = api.onDriveSync((p) => setBusy(`${p.step}… (${p.songs.toLocaleString()} songs)`));
    const u2 = api.onDriveProgress((p) => {
      setDl(p.total > 0 && p.done < p.total ? p : null);
      if (p.error) setError(p.error);
    });
    return () => { clearInterval(t); u1.then((f) => f()); u2.then((f) => f()); };
  }, []);

  const run = async (label: string, f: () => Promise<unknown>) => {
    setBusy(label);
    setError(null);
    try { await f(); } catch (e) { setError(String(e)); } finally { setBusy(null); refresh(); }
  };

  // Signed in to Google Drive and no folder yet: look for "Music" right away.
  const autoFound = useRef(false);
  useEffect(() => {
    if (!st?.signed_in || st.enabled || st.service !== "google" || found || autoFound.current) return;
    autoFound.current = true;
    run("Looking on Drive…", async () => setFound(await api.driveFindFolders(name)));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [st?.signed_in, st?.enabled, st?.service]);

  if (!st) return null;
  const service = pick ?? st.service;
  const serviceName = SERVICES.find((x) => x.id === service)?.name ?? st.service_name;

  const signIn = (k: CloudService) => run("", async () => {
    const url = await api.cloudSignIn(k);
    if (k === "google") {
      android?.driveSignIn?.();
      setTimeout(() => { const e = android?.driveError?.(); if (e) setError(e); }, 8000);
    } else if (url) {
      openPage(url);
    }
    setPick(null);
  });

  const useFolder = (id: string, folderName: string) => run(`Reading your music on ${serviceName}…`, async () => {
    await api.driveUseFolder(id, folderName);
    onLibraryMoved();
    await api.driveSync();
    await reload();
  });

  const choosing = !st.signed_in && !st.enabled || pick !== null;

  return (
    <Stack spacing={1.5}>
      <Typography variant="body2" color="text.secondary">
        Play the music folder you keep in the cloud. Songs stream when you play them and stay on the phone for next time.
        Pick albums or playlists to download for when you're offline. Ratings, plays and likes travel to eSync on your computer through the same folder.
      </Typography>

      {choosing && (
        <Stack spacing={1}>
          <Typography variant="body2">Where is your music?</Typography>
          <ToggleButtonGroup exclusive size="small" value={service} onChange={(_, v) => v && setPick(v)} sx={{ flexWrap: "wrap" }}>
            {/* Services this copy of eSync can't sign in to (no app key built in) aren't offered. */}
            {SERVICES.filter((x) => st.available.includes(x.id)).map((x) => (
              <ToggleButton key={x.id} value={x.id} sx={{ textTransform: "none", px: 1.5 }}>{x.name}</ToggleButton>
            ))}
          </ToggleButtonGroup>
          {SERVICES.find((x) => x.id === service)?.hint && <Typography variant="body2" color="text.secondary">{SERVICES.find((x) => x.id === service)?.hint}.</Typography>}
          {service !== "webdav" && (
            <Button variant="contained" disabled={!!busy || !st.available.includes(service)} onClick={() => signIn(service)} sx={{ alignSelf: "flex-start" }}>
              Sign in with {serviceName}
            </Button>
          )}
          {service !== "webdav" && (service !== "google" || isIOS) && (
            <Typography variant="body2" color="text.secondary">
              {st.signing_in ? `Finish signing in to ${serviceName} in the browser, then come back here.` : `${serviceName}'s sign-in page opens in your browser.`}
            </Typography>
          )}
          {service === "webdav" && (
            <Stack spacing={1}>
              <TextField size="small" label="Server address" placeholder="https://cloud.example.com/remote.php/dav/files/you/" value={dav.url}
                onChange={(e) => setDav({ ...dav, url: e.target.value })} inputProps={{ autoCapitalize: "none", autoCorrect: "off" }}
                helperText="Nextcloud shows it under Files › Settings › WebDAV." />
              <TextField size="small" label="User name" value={dav.user} onChange={(e) => setDav({ ...dav, user: e.target.value })} inputProps={{ autoCapitalize: "none", autoCorrect: "off" }} />
              <TextField size="small" label="Password" type="password" value={dav.password} onChange={(e) => setDav({ ...dav, password: e.target.value })}
                helperText="On Nextcloud, make an app password under Settings › Security." />
              <Button variant="contained" sx={{ alignSelf: "flex-start" }} disabled={!!busy || !dav.url.trim() || !dav.user.trim()}
                onClick={() => run("Connecting…", async () => { await api.cloudWebdav(dav.url, dav.user, dav.password); setPick(null); })}>
                Connect
              </Button>
            </Stack>
          )}
          {pick !== null && st.signed_in && <Button color="inherit" sx={{ alignSelf: "flex-start" }} onClick={() => setPick(null)}>Cancel</Button>}
        </Stack>
      )}

      {!choosing && !st.signed_in && st.enabled && (
        <Button variant="contained" onClick={() => signIn(st.service)} sx={{ alignSelf: "flex-start" }}>Sign in with {st.service_name}</Button>
      )}

      {!choosing && st.signed_in && (
        <Typography variant="body2">
          Using <b>{SERVICES.find((x) => x.id === st.service)?.name}</b>{st.who ? ` (${st.who})` : ""}.
        </Typography>
      )}

      {!choosing && st.signed_in && !st.enabled && st.service === "google" && (
        <Stack spacing={1}>
          <Stack direction="row" spacing={1}>
            <TextField size="small" label="Music folder on Drive" value={name} onChange={(e) => setName(e.target.value)} sx={{ flex: 1 }} />
            <Button variant="outlined" disabled={!!busy || !name.trim()} onClick={() => run("Looking on Drive…", async () => setFound(await api.driveFindFolders(name)))}>Find</Button>
          </Stack>
          {found && found.length === 0 && <Typography variant="body2">No folder called "{name}" on your Drive.</Typography>}
          {!found && <Typography variant="body2">Next: find your music folder on Drive (the one Google Drive copies from your computer), then pick it.</Typography>}
          {found && found.length > 0 && <Typography variant="body2">Pick your music library. The first one, with the most artist folders, is most likely it.</Typography>}
          {found?.map((f, i) => (
            <Button key={f.id} variant="outlined" sx={{ justifyContent: "flex-start", textTransform: "none" }} disabled={!!busy}
              onClick={() => useFolder(f.id, f.name)}>
              <Box sx={{ textAlign: "left" }}>
                <Box>{f.name}{i === 0 && f.subfolders > 0 ? "  ★ most likely" : ""}</Box>
                <Typography variant="body2" color="text.secondary">{f.place} · {f.subfolders.toLocaleString()} folders inside</Typography>
              </Box>
            </Button>
          ))}
        </Stack>
      )}

      {!choosing && st.signed_in && !st.enabled && st.service !== "google" && (
        <FolderBrowser serviceName={st.service_name} busy={!!busy} onPick={useFolder} onError={setError} />
      )}

      {!choosing && st.enabled && (
        <Stack spacing={1}>
          <Typography variant="body2">
            <b>{st.folder || "Music folder"}</b>: {st.songs.toLocaleString()} songs, {st.on_phone.toLocaleString()} on this phone
            ({st.used_gb.toFixed(1)} of {st.cache_gb} GB), {st.downloads.toLocaleString()} kept for offline.
          </Typography>
          <Typography variant="body2" color="text.secondary">
            {st.last_sync ? `Last checked ${new Date(st.last_sync * 1000).toLocaleString()}.` : "Not checked yet."}{" "}
            {st.pc_shared ? "Your computer's ratings and plays are included." : "Turn on \"Share with the phone\" in eSync on your computer to bring its ratings and plays."}
          </Typography>
          {dl && <Typography variant="body2">Downloading {dl.done} of {dl.total}…</Typography>}
          <TextField select size="small" label="Room for music on this phone" value={st.cache_gb} sx={{ maxWidth: 260 }}
            onChange={(e) => run("", () => api.driveSetCache(Number(e.target.value)))}>
            {[2, 5, 10, 20, 50, 100, 200].map((g) => <MenuItem key={g} value={g}>{g} GB</MenuItem>)}
          </TextField>
          <Stack direction="row" spacing={1} flexWrap="wrap" useFlexGap>
            <Button variant="outlined" disabled={!!busy || !st.signed_in} onClick={() => run(`Checking ${st.service_name}…`, async () => {
              await api.driveSync();
              await reload();
            })}>Check for new music</Button>
            <Button color="inherit" disabled={!!busy} onClick={() => run("", async () => {
              await api.driveUseFolder(null, null);
              onLibraryMoved();
              await reload();
            })}>Use the phone's own folder</Button>
          </Stack>
        </Stack>
      )}

      {!choosing && (st.signed_in || st.enabled) && (
        <Stack direction="row" spacing={1} flexWrap="wrap" useFlexGap>
          <Button size="small" color="inherit" disabled={!!busy} onClick={() => { setPick(st.service); setFound(null); autoFound.current = false; }}>Use another service</Button>
          {(st.service !== "google" || isIOS) && (
            <Button size="small" color="inherit" disabled={!!busy} onClick={() => run("", async () => {
              await api.cloudSignOut();
              onLibraryMoved();
              await reload();
            })}>Sign out</Button>
          )}
        </Stack>
      )}

      {busy && <Typography variant="body2" color="text.secondary">{busy}</Typography>}
      {error && <Alert severity="error">{error}</Alert>}
    </Stack>
  );
}

/** Browse folders on Dropbox, OneDrive or a WebDAV server to pick the music folder. */
function FolderBrowser({ serviceName, busy, onPick, onError }: {
  serviceName: string;
  busy: boolean;
  onPick: (id: string, name: string) => void;
  onError: (e: string) => void;
}) {
  // The folders opened so far, top first.
  const [trail, setTrail] = useState<{ id: string | null; name: string }[]>([{ id: null, name: serviceName }]);
  const [here, setHere] = useState<CloudBrowse | null>(null);
  const [loading, setLoading] = useState(false);
  const at = trail[trail.length - 1];

  useEffect(() => {
    setLoading(true);
    setHere(null);
    api.cloudBrowse(at.id).then(setHere).catch((e) => onError(String(e))).finally(() => setLoading(false));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [at.id]);

  return (
    <Stack spacing={1}>
      <Typography variant="body2">Next: open your music folder (the one {serviceName} copies from your computer), then choose "Use this folder".</Typography>
      <Stack direction="row" spacing={0.5} flexWrap="wrap" useFlexGap alignItems="center">
        {trail.map((t, i) => (
          <Box key={i} component="span" sx={{ display: "inline-flex", alignItems: "center" }}>
            {i > 0 && <Typography component="span" color="text.secondary" sx={{ mx: 0.5 }}>›</Typography>}
            <Button size="small" sx={{ textTransform: "none", minWidth: 0 }} disabled={i === trail.length - 1} onClick={() => setTrail(trail.slice(0, i + 1))}>{t.name}</Button>
          </Box>
        ))}
      </Stack>
      {here && trail.length > 1 && (
        <Button variant="contained" disabled={busy} sx={{ alignSelf: "flex-start" }} onClick={() => onPick(here.id, at.name)}>
          Use this folder ({here.folders.length.toLocaleString()} folders inside)
        </Button>
      )}
      {loading && <Typography variant="body2" color="text.secondary">Opening…</Typography>}
      {here && here.folders.length === 0 && <Typography variant="body2" color="text.secondary">No folders in here.</Typography>}
      <Stack spacing={0.5}>
        {here?.folders.map((f) => (
          <Button key={f.id} variant="outlined" sx={{ justifyContent: "flex-start", textTransform: "none" }} disabled={busy}
            onClick={() => setTrail([...trail, { id: f.id, name: f.name }])}>
            {f.name}
          </Button>
        ))}
      </Stack>
    </Stack>
  );
}

function Toggle({ label, checked, onChange }: { label: string; checked: boolean; onChange: (v: boolean) => void }) {
  return <FormControlLabel control={<Switch checked={checked} onChange={(e) => onChange(e.target.checked)} />} label={label} />;
}
