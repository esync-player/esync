// Podcasts: the news shows (NPR News Now, the BBC's Global News Podcast)
// and any others added by their feed link. The newest episodes download by
// themselves, so they play at once (and offline); where you stopped is kept.
import { useCallback, useEffect, useState } from "react";
import {
  Alert, Box, Button, Card, CardContent, CircularProgress, FormControlLabel, IconButton, LinearProgress, Stack, Switch, TextField, Tooltip, Typography,
} from "@mui/material";
import PlayArrowIcon from "@mui/icons-material/PlayArrowRounded";
import RefreshIcon from "@mui/icons-material/Refresh";
import CheckCircleIcon from "@mui/icons-material/CheckCircle";
import CheckCircleOutlineIcon from "@mui/icons-material/CheckCircleOutline";
import DownloadIcon from "@mui/icons-material/DownloadRounded";
import DownloadDoneIcon from "@mui/icons-material/DownloadDoneRounded";
import DeleteIcon from "@mui/icons-material/DeleteOutline";
import PodcastsIcon from "@mui/icons-material/Podcasts";
import { api, PodcastEpisode, PodcastShow, PodcastsView } from "../api";
import { usePlayer } from "../player/PlayerContext";
import { isPhone } from "../platform";
import type { Notify } from "../App";

// Kept while the app is open, so the page opens at once the second time.
let last: PodcastsView | null = null;

function when(at: number): string {
  if (!at) return "";
  const d = new Date(at * 1000);
  const today = new Date();
  const yesterday = new Date();
  yesterday.setDate(today.getDate() - 1);
  const time = d.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
  if (d.toDateString() === today.toDateString()) return `Today ${time}`;
  if (d.toDateString() === yesterday.toDateString()) return `Yesterday ${time}`;
  return d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

function minutes(ms: number): string {
  const m = Math.max(1, Math.round(ms / 60000));
  return `${m} min`;
}

function EpisodeRow({ ep, playing, starting, onPlay, onMark, onDownload }: {
  ep: PodcastEpisode; playing: boolean; starting: boolean; onPlay: () => void; onMark: () => void; onDownload: () => void;
}) {
  const dur = ep.dur_ms || ep.secs * 1000;
  const started = !ep.played && ep.pos_ms > 15000 && dur > 0;
  const meta = [when(ep.at), ep.played ? "Played" : started ? `${minutes(dur - ep.pos_ms)} left` : dur ? minutes(dur) : ""].filter(Boolean).join(" · ");
  return (
    <Box sx={{ py: 0.75, px: 1, borderRadius: 2, bgcolor: playing ? "action.selected" : undefined, "&:hover": { bgcolor: playing ? "action.selected" : "action.hover" } }}>
      <Stack direction="row" alignItems="center" spacing={1}>
        <IconButton size="small" aria-label="Play episode" onClick={onPlay} disabled={starting} color={playing ? "primary" : "default"}>
          {starting ? <CircularProgress size={20} /> : <PlayArrowIcon />}
        </IconButton>
        <Box sx={{ flex: 1, minWidth: 0 }} onClick={onPlay} role="button" style={{ cursor: "pointer" }}>
          <Typography variant="body2" sx={{ fontWeight: ep.played ? 400 : 600, color: ep.played ? "text.secondary" : "text.primary" }} noWrap={isPhone}>
            {ep.title}
          </Typography>
          <Typography variant="caption" color="text.secondary" component="div" noWrap>{meta}</Typography>
          {!isPhone && ep.summary && <Typography variant="caption" color="text.secondary" component="div" sx={{ display: "-webkit-box", WebkitLineClamp: 2, WebkitBoxOrient: "vertical", overflow: "hidden" }}>{ep.summary}</Typography>}
          {started && <LinearProgress variant="determinate" value={Math.min(100, (ep.pos_ms / dur) * 100)} sx={{ mt: 0.5, height: 3, borderRadius: 2, maxWidth: 240 }} />}
        </Box>
        {ep.downloading ? (
          <Tooltip title="Downloading"><Box sx={{ p: 1, display: "grid" }}><CircularProgress size={18} /></Box></Tooltip>
        ) : ep.downloaded ? (
          <Tooltip title="Downloaded: plays offline"><Box sx={{ p: 1, display: "grid", color: "text.secondary" }}><DownloadDoneIcon fontSize="small" /></Box></Tooltip>
        ) : (
          <Tooltip title="Download"><IconButton size="small" aria-label="Download episode" onClick={onDownload}><DownloadIcon fontSize="small" /></IconButton></Tooltip>
        )}
        <Tooltip title={ep.played ? "Mark as not played" : "Mark as played"}>
          <IconButton size="small" aria-label={ep.played ? "Mark as not played" : "Mark as played"} onClick={onMark}>
            {ep.played ? <CheckCircleIcon fontSize="small" color="primary" /> : <CheckCircleOutlineIcon fontSize="small" />}
          </IconButton>
        </Tooltip>
      </Stack>
    </Box>
  );
}

function ShowCard({ show, playingKey, starting, onPlay, onMark, onDownload, onRemove }: {
  show: PodcastShow; playingKey: string | null; starting: string | null;
  onPlay: (guid: string) => void; onMark: (ep: PodcastEpisode) => void; onDownload: (guid: string) => void; onRemove: () => void;
}) {
  const [more, setMore] = useState(false);
  const shown = more ? show.episodes : show.episodes.slice(0, 5);
  const newest = show.episodes[0];
  return (
    <Card variant="outlined">
      <CardContent sx={{ p: isPhone ? 1.5 : 2, "&:last-child": { pb: isPhone ? 1.5 : 2 } }}>
        <Stack direction="row" spacing={2} alignItems="center" sx={{ mb: 1 }}>
          <Box sx={{ width: isPhone ? 64 : 88, height: isPhone ? 64 : 88, borderRadius: 2, overflow: "hidden", flexShrink: 0, bgcolor: "action.hover", display: "grid", placeItems: "center" }}>
            {show.cover ? <img src={show.cover} alt="" style={{ width: "100%", height: "100%", objectFit: "cover" }} /> : <PodcastsIcon color="disabled" fontSize="large" />}
          </Box>
          <Box sx={{ flex: 1, minWidth: 0 }}>
            <Typography variant="h6" noWrap sx={{ fontWeight: 700 }}>{show.title}</Typography>
            <Typography variant="caption" color="text.secondary" component="div" noWrap>
              {newest ? `Newest: ${when(newest.at)}` : show.error ? "" : "Getting episodes…"}
            </Typography>
            {newest && (
              <Button size="small" variant="contained" startIcon={<PlayArrowIcon />} sx={{ mt: 0.75 }} disabled={starting === `${show.id}/${newest.guid}`} onClick={() => onPlay(newest.guid)}>
                Play newest
              </Button>
            )}
          </Box>
          <Tooltip title="Stop following this show">
            <IconButton aria-label="Stop following this show" onClick={onRemove}><DeleteIcon /></IconButton>
          </Tooltip>
        </Stack>
        {show.error && <Alert severity="warning" sx={{ mb: 1 }}>{show.error}</Alert>}
        <Stack spacing={0.25}>
          {shown.map((ep) => (
            <EpisodeRow key={ep.guid} ep={ep} playing={playingKey === `${show.id}/${ep.guid}`} starting={starting === `${show.id}/${ep.guid}`}
              onPlay={() => onPlay(ep.guid)} onMark={() => onMark(ep)} onDownload={() => onDownload(ep.guid)} />
          ))}
        </Stack>
        {show.episodes.length > 5 && (
          <Button size="small" onClick={() => setMore(!more)} sx={{ mt: 0.5 }}>{more ? "Show fewer" : `Show ${show.episodes.length - 5} more`}</Button>
        )}
      </CardContent>
    </Card>
  );
}

export default function PodcastsPage({ notify }: { notify: Notify }) {
  const { status } = usePlayer();
  const [view, setView] = useState<PodcastsView | null>(last);
  const [refreshing, setRefreshing] = useState(false);
  const [starting, setStarting] = useState<string | null>(null);
  const [feed, setFeed] = useState("");
  const [adding, setAdding] = useState(false);

  const load = useCallback(async (refresh = false) => {
    if (refresh) setRefreshing(true);
    try {
      const v = await api.podcasts(refresh);
      last = v;
      setView(v);
    } catch (e) {
      notify(String(e), "error");
    } finally {
      if (refresh) setRefreshing(false);
    }
  }, [notify]);

  useEffect(() => {
    load(false);
    const un = api.onPodcasts(() => load(false));
    return () => {
      un.then((f) => f());
    };
  }, [load]);

  // Which episode is playing ("<show>/<guid>").
  const pod = status?.podcast ?? null;
  const playingKey = pod ? `${pod.show_id}/${pod.guid}` : null;

  const play = async (show: string, guid: string) => {
    setStarting(`${show}/${guid}`);
    try {
      await api.podcastPlay(show, guid);
    } catch (e) {
      notify(String(e), "error");
    } finally {
      setStarting(null);
      load(false);
    }
  };

  const playNews = async () => {
    setStarting("news");
    try {
      const n = await api.podcastPlayLatest();
      notify(n > 1 ? `Playing the newest of your ${n} shows.` : "Playing the newest episode.", "success");
    } catch (e) {
      notify(String(e), "info");
    } finally {
      setStarting(null);
      load(false);
    }
  };

  const mark = async (show: string, ep: PodcastEpisode) => {
    await api.podcastMark(show, ep.guid, !ep.played).catch((e) => notify(String(e), "error"));
    load(false);
  };

  const download = async (show: string, guid: string) => {
    api.podcastDownload(show, guid).catch((e) => notify(String(e), "error")).finally(() => load(false));
    setTimeout(() => load(false), 300);
  };

  const remove = async (s: PodcastShow) => {
    await api.podcastRemove(s.id).catch((e) => notify(String(e), "error"));
    notify(`Stopped following ${s.title}.`, "info", s.builtin ? { label: "Undo", run: () => api.podcastRestoreDefaults().then(() => load(false)) } : undefined);
    load(false);
  };

  const add = async () => {
    setAdding(true);
    try {
      const title = await api.podcastAdd(feed);
      setFeed("");
      notify(`Now following ${title}.`, "success");
      load(false);
    } catch (e) {
      notify(String(e), "error");
    } finally {
      setAdding(false);
    }
  };

  const missingDefaults = view ? view.shows.filter((s) => s.builtin).length < 2 : false;

  return (
    <Stack spacing={2} sx={{ maxWidth: 900, mx: "auto" }}>
      <Stack direction="row" alignItems="center" spacing={1}>
        <Typography variant={isPhone ? "h5" : "h4"} sx={{ fontWeight: 700, flex: 1 }}>Podcasts</Typography>
        <Tooltip title="Check for new episodes">
          <span>
            <IconButton aria-label="Check for new episodes" onClick={() => load(true)} disabled={refreshing}>
              {refreshing ? <CircularProgress size={22} /> : <RefreshIcon />}
            </IconButton>
          </span>
        </Tooltip>
        <Button variant="contained" size={isPhone ? "medium" : "large"} startIcon={starting === "news" ? <CircularProgress size={18} color="inherit" /> : <PlayArrowIcon />}
          disabled={starting === "news" || !view?.shows.length} onClick={playNews}>
          Play the news
        </Button>
      </Stack>
      {!view && <LinearProgress />}
      {view && view.shows.length === 0 && (
        <Typography color="text.secondary">You don't follow any podcasts. Add one below by its feed link.</Typography>
      )}
      {view?.shows.map((s) => (
        <ShowCard key={s.id} show={s} playingKey={playingKey} starting={starting}
          onPlay={(guid) => play(s.id, guid)} onMark={(ep) => mark(s.id, ep)} onDownload={(guid) => download(s.id, guid)} onRemove={() => remove(s)} />
      ))}
      {view && (
        <Card variant="outlined">
          <CardContent>
            <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 1 }}>Add a podcast</Typography>
            <Stack direction={isPhone ? "column" : "row"} spacing={1}>
              <TextField size="small" fullWidth placeholder="The show's RSS feed link (https://…)" value={feed} onChange={(e) => setFeed(e.target.value)}
                onKeyDown={(e) => { if (e.key === "Enter" && feed.trim()) add(); }} />
              <Button variant="outlined" onClick={add} disabled={adding || !feed.trim()} startIcon={adding ? <CircularProgress size={16} /> : undefined}>Add</Button>
            </Stack>
            <FormControlLabel sx={{ mt: 1 }} control={<Switch checked={view.auto_download} onChange={(e) => {
              api.podcastSetAuto(e.target.checked).then(() => load(false));
            }} />} label="Download new episodes by themselves (the newest few of each show are kept)" />
            {missingDefaults && (
              <Box><Button size="small" onClick={() => api.podcastRestoreDefaults().then(() => load(false))}>Follow NPR News Now and the BBC Global News Podcast again</Button></Box>
            )}
          </CardContent>
        </Card>
      )}
    </Stack>
  );
}
