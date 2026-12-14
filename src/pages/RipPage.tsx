import { useCallback, useEffect, useRef, useState } from "react";
import { Alert, Box, Button, CircularProgress, InputBase, LinearProgress, MenuItem, Stack, TextField, Typography } from "@mui/material";
import AlbumIcon from "@mui/icons-material/Album";
import RefreshIcon from "@mui/icons-material/Refresh";
import { api, CdDisc, CdDrive, CdLibraryMatch, CdOffsetGuess, CdRelease, RipDone, RipProgress, Settings } from "../api";
import { RipDialog } from "../components/RipDialog";
import type { Notify } from "../App";

/** How often the drives are checked for a new disc while the page is open. */
const POLL_MS = 4000;

function clock(sec: number): string {
  const m = Math.floor(sec / 60);
  const s = Math.floor(sec % 60);
  return `${m}:${String(s).padStart(2, "0")}`;
}

function releaseLabel(r: CdRelease): string {
  const bits = [r.date.slice(0, 4), r.country, r.label, r.discs > 1 ? `disc ${r.disc} of ${r.discs}` : ""].filter(Boolean);
  return `${r.title}${bits.length ? ` (${bits.join(", ")})` : ""}${r.exact ? "" : " - similar disc"}`;
}

interface Album {
  artist: string;
  album: string;
  year: string;
  songs: { number: number; title: string; artist: string }[];
}

function albumFrom(disc: CdDisc, r: CdRelease | null): Album {
  const audio = disc.tracks.filter((t) => t.audio);
  return {
    artist: r?.artist ?? "",
    album: r?.title ?? "",
    year: r?.date.slice(0, 4) ?? "",
    songs: audio.map((t, i) => {
      const info = r?.tracks.find((x) => x.number === i + 1);
      return { number: t.number, title: info?.title || `Track ${t.number}`, artist: info?.artist || r?.artist || "" };
    }),
  };
}

const STAGE: Record<RipProgress["stage"], string> = {
  test: "first read",
  copy: "second read, to check the first",
  reread: "reading a few spots again",
  verify: "didn't match other rips of this CD, reading it again",
  save: "saving",
  check: "checking the rip with the CUETools database",
};

export default function RipPage({ settings, onChange, notify }: { settings: Settings; onChange: (s: Settings) => void; notify: Notify }) {
  const [drives, setDrives] = useState<CdDrive[] | null>(null);
  const [drivePath, setDrivePath] = useState<string>("");
  const [disc, setDisc] = useState<CdDisc | null>(null);
  const [reading, setReading] = useState(false);
  const [readError, setReadError] = useState<string | null>(null);
  const [pick, setPick] = useState(0);
  const [cover, setCover] = useState<string | null>(null);
  const [match, setMatch] = useState<CdLibraryMatch | null>(null);
  const [album, setAlbum] = useState<Album | null>(null);
  const [guess, setGuess] = useState<CdOffsetGuess | null>(null);
  const [offsetText, setOffsetText] = useState("");
  const [progress, setProgress] = useState<RipProgress | null>(null);
  const [ripping, setRipping] = useState(false);
  const [done, setDone] = useState<RipDone | null>(null);
  const [review, setReview] = useState<string | null>(null);
  // The disc that was read, so a disc swap is noticed.
  const readFor = useRef<string>("");

  const read = useCallback(async (path: string) => {
    setReading(true);
    setReadError(null);
    setDone(null);
    try {
      const d = await api.cdRead(path);
      setDisc(d);
      setPick(0);
      setMatch(d.in_library);
      setAlbum(albumFrom(d, d.releases[0] ?? null));
      readFor.current = path;
    } catch (e) {
      setDisc(null);
      setReadError(String(e));
    } finally {
      setReading(false);
    }
  }, []);

  // Look for drives and discs; read a disc as soon as one is in. Not while
  // ripping: the drive is busy.
  useEffect(() => {
    if (ripping) return;
    let stop = false;
    const look = async () => {
      try {
        if (await api.cdRipBusy()) {
          // Still ripping from before the page was left.
          if (!stop) setRipping(true);
          return;
        }
        const list = await api.cdDrives();
        if (stop) return;
        setDrives(list);
        const chosen = list.find((d) => d.path === drivePath) ?? list.find((d) => d.has_audio_cd) ?? list[0];
        if (!chosen) return;
        if (chosen.path !== drivePath) setDrivePath(chosen.path);
        if (!chosen.has_audio_cd) {
          if (readFor.current) {
            readFor.current = "";
            setDisc(null);
            setAlbum(null);
            setCover(null);
            setReadError(null);
            setDone(null);
          }
        } else if (!readFor.current && !reading) {
          readFor.current = chosen.path;
          read(chosen.path);
        }
      } catch (e) {
        if (!stop) setDrives([]);
        if (!stop) notify(String(e), "error");
      }
    };
    look();
    const t = window.setInterval(look, POLL_MS);
    return () => {
      stop = true;
      window.clearInterval(t);
    };
  }, [drivePath, reading, ripping, read, notify]);

  // The drive's read offset: saved, or from older rip logs.
  useEffect(() => {
    if (!drivePath) return;
    api.cdOffsetGuess(drivePath).then((g) => {
      setGuess(g);
      setOffsetText(g.offset === null ? "" : String(g.offset));
    }).catch(() => {});
  }, [drivePath]);

  useEffect(() => {
    const subs = [
      api.onCdRipProgress(setProgress),
      api.onCdRipDone((d) => {
        setRipping(false);
        setProgress(null);
        setDone(d);
        if (d.error) notify(d.error, "error");
        else if (!d.cancelled) setReview(d.folder);
      }),
    ];
    return () => subs.forEach((p) => p.then((f) => f()));
  }, [notify]);

  const release = disc?.releases[pick] ?? null;

  useEffect(() => {
    setCover(null);
    // MusicBrainz's disc lookup doesn't always say whether there's art, so just ask.
    if (!release?.mbid) return;
    let live = true;
    api.cdCover(release.mbid).then((c) => live && setCover(c)).catch(() => {});
    return () => {
      live = false;
    };
  }, [release?.mbid]);

  const choose = async (i: number) => {
    setPick(i);
    const r = disc?.releases[i];
    if (!disc || !r) return;
    setAlbum(albumFrom(disc, r));
    try {
      setMatch(await api.cdLibraryMatch(r.artist, r.title));
    } catch {
      setMatch(null);
    }
  };

  const offset = /^[+-]?\d+$/.test(offsetText.trim()) ? parseInt(offsetText.trim(), 10) : null;
  const folder = match?.folder ?? (album && album.artist.trim() && album.album.trim() ? `${album.artist.trim()}/${album.album.trim()}` : "");
  const canRip = !!disc && !!album && album.artist.trim() !== "" && album.album.trim() !== "" && offset !== null && !ripping && !reading;

  const rip = async () => {
    if (!disc || !album || offset === null) return;
    if (settings.cd_offset !== offset) onChange({ ...settings, cd_offset: offset });
    setDone(null);
    try {
      await api.cdRip({
        drive: disc.drive,
        artist: album.artist.trim(),
        album: album.album.trim(),
        year: album.year.trim(),
        genre: "",
        mbid: release?.mbid ?? "",
        disc: release?.disc ?? 1,
        discs: release?.discs ?? 1,
        songs: album.songs,
        offset,
        folder: match?.folder ?? "",
      });
      setRipping(true);
    } catch (e) {
      notify(String(e), "error");
    }
  };

  const setSong = (i: number, title: string) =>
    setAlbum((a) => a && { ...a, songs: a.songs.map((s, k) => (k === i ? { ...s, title } : s)) });

  const progressBar = (
            <Stack spacing={1} sx={{ flexShrink: 0 }}>
              <LinearProgress variant={progress ? "determinate" : "indeterminate"} value={(progress?.fraction ?? 0) * 100} />
              <Stack direction="row" alignItems="center" spacing={2}>
                <Typography variant="body2" sx={{ flex: 1 }}>
                  {progress
                    ? progress.stage === "check"
                      ? `All songs ripped; ${STAGE.check}...`
                      : `Song ${progress.index} of ${progress.count}: ${progress.title} (${STAGE[progress.stage]})`
                    : "Starting..."}
                </Typography>
                <Button onClick={() => api.cdRipCancel()}>Stop</Button>
              </Stack>
            </Stack>
  );

  const audio = disc?.tracks.filter((t) => t.audio) ?? [];
  const dataTracks = disc ? disc.tracks.length - audio.length : 0;

  return (
    <Stack spacing={2} sx={{ height: "100%", minHeight: 0 }}>
      <Stack direction="row" alignItems="center" spacing={2} sx={{ flexShrink: 0 }}>
        <Typography variant="h5" sx={{ flex: 1 }}>Rip CD</Typography>
        {drives && drives.length > 1 && (
          <TextField select size="small" label="Drive" value={drivePath} disabled={ripping}
            onChange={(e) => { readFor.current = ""; setDisc(null); setDrivePath(e.target.value); }} sx={{ minWidth: 140 }}>
            {drives.map((d) => <MenuItem key={d.path} value={d.path}>{d.label}{d.has_audio_cd ? "" : " (empty)"}</MenuItem>)}
          </TextField>
        )}
        <Button startIcon={<RefreshIcon />} disabled={!drivePath || reading || ripping} onClick={() => read(drivePath)}>Read again</Button>
      </Stack>

      {drives === null && <CircularProgress size={28} />}
      {drives?.length === 0 && (
        <Alert severity="info">No CD drive found. Plug in a CD or DVD drive and it will show up here.</Alert>
      )}
      {drives && drives.length > 0 && !disc && !reading && !readError && (
        <Stack alignItems="center" spacing={1} sx={{ py: 6, color: "text.secondary" }}>
          <AlbumIcon sx={{ fontSize: 64 }} />
          <Typography>Put a music CD in the drive.</Typography>
        </Stack>
      )}
      {reading && (
        <Stack direction="row" alignItems="center" spacing={2}>
          <CircularProgress size={24} />
          <Typography>Reading the CD and looking it up...</Typography>
        </Stack>
      )}
      {readError && <Alert severity="error">{readError}</Alert>}

      {ripping && !disc && progressBar}

      {disc && album && !reading && (
        <>
          <Stack direction="row" spacing={3} sx={{ flexShrink: 0 }}>
            <Box sx={{ width: 160, height: 160, flexShrink: 0, borderRadius: 1, bgcolor: "action.hover", display: "grid", placeItems: "center", overflow: "hidden" }}>
              {cover ? <img src={cover} alt="" style={{ width: "100%", height: "100%", objectFit: "cover" }} /> : <AlbumIcon sx={{ fontSize: 64, color: "text.disabled" }} />}
            </Box>
            <Stack spacing={1.5} sx={{ minWidth: 0, flex: 1 }}>
              <Stack direction="row" spacing={1.5}>
                <TextField size="small" label="Album" value={album.album} disabled={ripping} sx={{ flex: 2 }}
                  onChange={(e) => setAlbum({ ...album, album: e.target.value })} />
                <TextField size="small" label="Album artist" value={album.artist} disabled={ripping} sx={{ flex: 2 }}
                  onChange={(e) => setAlbum({ ...album, artist: e.target.value })} />
                <TextField size="small" label="Year" value={album.year} disabled={ripping} sx={{ width: 90 }}
                  onChange={(e) => setAlbum({ ...album, year: e.target.value })} />
              </Stack>
              {disc.releases.length > 1 && (
                <TextField select size="small" label="Edition" value={pick} disabled={ripping} onChange={(e) => choose(Number(e.target.value))}>
                  {disc.releases.map((r, i) => <MenuItem key={`${r.mbid}-${r.disc}`} value={i}>{releaseLabel(r)}</MenuItem>)}
                </TextField>
              )}
              <Typography variant="body2" color="text.secondary">
                {audio.length} songs, {clock(disc.seconds)}{dataTracks > 0 ? " · enhanced CD (its data track isn't music and won't be ripped)" : ""}
                {folder && ` · saves to ${folder}`}
              </Typography>
            </Stack>
          </Stack>

          {disc.lookup_error && <Alert severity="warning" sx={{ flexShrink: 0 }}>{disc.lookup_error}</Alert>}
          {!disc.lookup_error && disc.releases.length === 0 && (
            <Alert severity="info" sx={{ flexShrink: 0 }}>MusicBrainz doesn't know this CD yet. Type the album, artist and song names before ripping.</Alert>
          )}
          {release && !release.exact && (
            <Alert severity="info" sx={{ flexShrink: 0 }}>This exact pressing isn't on MusicBrainz; these are editions with the same songs. Check the names.</Alert>
          )}
          {match && !done && (
            <Alert severity={match.ripped ? "warning" : "info"} sx={{ flexShrink: 0 }}>
              {match.ripped
                ? `This album is already in your library with a rip log (${match.songs} songs in ${match.folder}). It looks like this CD was ripped before.`
                : `Your library has this album (${match.songs} songs in ${match.folder}). After ripping, the CD copy will replace those songs and the rest will be kept.`}
            </Alert>
          )}

          {/* The one scroll area on this page. */}
          <Box sx={{ flex: 1, minHeight: 0, overflow: "auto", border: 1, borderColor: "divider", borderRadius: 1 }}>
            {album.songs.map((s, i) => {
              const t = audio[i];
              const current = ripping && progress?.number === s.number;
              return (
                <Stack key={s.number} direction="row" spacing={2} alignItems="center"
                  sx={{ px: 2, py: 0.5, borderBottom: 1, borderColor: "divider", bgcolor: current ? "action.selected" : undefined }}>
                  <Typography sx={{ width: 28, color: "text.secondary", textAlign: "right", flexShrink: 0 }}>{String(s.number).padStart(2, "0")}</Typography>
                  <InputBase value={s.title} disabled={ripping} onChange={(e) => setSong(i, e.target.value)} sx={{ flex: 1, minWidth: 0 }} inputProps={{ "aria-label": `Song ${s.number} title` }} />
                  {s.artist && s.artist !== album.artist && <Typography noWrap color="text.secondary" sx={{ maxWidth: "30%" }}>{s.artist}</Typography>}
                  <Typography color="text.secondary" sx={{ flexShrink: 0 }}>{t ? clock(t.seconds) : ""}</Typography>
                </Stack>
              );
            })}
          </Box>

          {done && !done.error && !done.cancelled && (
            <Alert severity={done.verdict === "verified" ? "success" : done.verdict === "problems" ? "warning" : "info"} sx={{ flexShrink: 0 }}
              action={<Button color="inherit" size="small" onClick={() => setReview(done.folder)}>Review the album fix</Button>}>
              Ripped to {done.folder}. {done.summary}
            </Alert>
          )}
          {done?.cancelled && <Alert severity="info" sx={{ flexShrink: 0 }}>{done.summary}</Alert>}

          {ripping ? progressBar : (
            <Stack direction="row" alignItems="center" spacing={2} sx={{ flexShrink: 0 }}>
              <Button variant="contained" disabled={!canRip} onClick={rip}>Rip</Button>
              <TextField size="small" label="Read offset" value={offsetText} onChange={(e) => setOffsetText(e.target.value)} sx={{ width: 120 }}
                error={offsetText.trim() !== "" && offset === null} />
              <Typography variant="body2" color="text.secondary" sx={{ flex: 1 }}>
                {guess?.source === "log" && offset === guess.offset
                  ? `From your earlier rips with ${guess.drive_model || "this drive"}.`
                  : guess?.source === "settings" && offset === guess.offset
                    ? `Your saved offset${guess.drive_model ? ` for ${guess.drive_model}` : ""}.`
                    : `Every drive reads a little early or late. Look up ${guess?.drive_model || "your drive"} at accuraterip.com/driveoffsets.htm and enter its offset (for example +6 or -472).`}
              </Typography>
            </Stack>
          )}
        </>
      )}

      {review && (
        <RipDialog folder={review} onClose={() => setReview(null)}
          onDone={(_, plan) => { setReview(null); notify(`Fixed ${plan.album || "the album"}.`, "success"); }} />
      )}
    </Stack>
  );
}
