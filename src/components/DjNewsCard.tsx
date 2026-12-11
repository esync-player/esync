// New albums by your favorite artists and music news about your artists:
// what the DJ builds its news sets from.
import { useEffect, useState } from "react";
import { Box, Chip, FormControlLabel, Stack, Switch, Typography } from "@mui/material";
import NewReleasesIcon from "@mui/icons-material/NewReleases";
import { api, DjNews, DjSettings } from "../api";

function ago(at: number): string {
  const h = Math.max(0, Math.round((Date.now() / 1000 - at) / 3600));
  if (h < 1) return "just now";
  if (h < 24) return `${h} hour${h === 1 ? "" : "s"} ago`;
  const d = Math.round(h / 24);
  return `${d} day${d === 1 ? "" : "s"} ago`;
}

export default function DjNewsCard({ settings, onSettings }: { settings: DjSettings; onSettings: (s: DjSettings) => void }) {
  const [news, setNews] = useState<DjNews | null>(null);
  useEffect(() => {
    const load = () => api.djNews().then(setNews).catch(() => {});
    load();
    const un = api.onDjNews(load);
    return () => { un.then((f) => f()); };
  }, [settings.news_enabled]);

  const upcoming = news?.releases.filter((r) => !r.out) ?? [];
  const justOut = news?.releases.filter((r) => r.out) ?? [];
  return (
    <Box sx={{ bgcolor: "background.paper", borderRadius: 4, p: 3 }}>
      <Stack direction="row" spacing={1} alignItems="center">
        <NewReleasesIcon color="primary" />
        <Typography variant="h6" sx={{ fontWeight: 700 }}>New from your artists</Typography>
      </Stack>
      <FormControlLabel sx={{ mt: 0.5 }}
        control={<Switch checked={settings.news_enabled ?? true} onChange={(e) => onSettings({ ...settings, news_enabled: e.target.checked })} />}
        label="Look up new albums and music news (sends your favorite artists' names to MusicBrainz)" />
      {settings.news_enabled !== false && news && (
        <Stack spacing={1.5} sx={{ mt: 1 }}>
          {news.refreshing && <Typography variant="body2" color="text.secondary">Checking for news…</Typography>}
          {upcoming.length + justOut.length + news.headlines.length === 0 && !news.refreshing && (
            <Typography variant="body2" color="text.secondary">Nothing new yet. The DJ checks once a day and opens a show with any news it finds.</Typography>
          )}
          {upcoming.length > 0 && (
            <Box>
              <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>Coming soon</Typography>
              {upcoming.slice(0, 12).map((r) => (
                <Typography key={r.artist_key + r.title} variant="body2">{r.artist}: <b>{r.title}</b> {r.kind === "EP" ? "(EP) " : ""}· {r.when}</Typography>
              ))}
            </Box>
          )}
          {justOut.length > 0 && (
            <Box>
              <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>Just out</Typography>
              {justOut.map((r) => (
                <Typography key={r.artist_key + r.title} variant="body2">{r.artist}: <b>{r.title}</b> · {r.when}</Typography>
              ))}
            </Box>
          )}
          {news.headlines.length > 0 && (
            <Box>
              <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>In the news</Typography>
              {news.headlines.slice(0, 10).map((h) => (
                <Stack key={h.link} direction="row" spacing={1} alignItems="center" sx={{ py: 0.25 }}>
                  <Typography variant="body2" title={h.link}>{h.title}</Typography>
                  <Chip size="small" label={`${h.source} · ${ago(h.at)}`} />
                </Stack>
              ))}
            </Box>
          )}
        </Stack>
      )}
    </Box>
  );
}
