// Mood sets need the DJ to have listened to your songs: progress, and a switch.
import { useEffect, useState } from "react";
import { Box, Button, FormControlLabel, LinearProgress, MenuItem, Stack, Switch, TextField, Typography } from "@mui/material";
import FavoriteIcon from "@mui/icons-material/Favorite";
import { AnalysisStatus, api, DjSettings } from "../api";

const SIGNS: [string, string, string][] = [
  ["aries", "Aries", "Mar 21 - Apr 19"],
  ["taurus", "Taurus", "Apr 20 - May 20"],
  ["gemini", "Gemini", "May 21 - Jun 20"],
  ["cancer", "Cancer", "Jun 21 - Jul 22"],
  ["leo", "Leo", "Jul 23 - Aug 22"],
  ["virgo", "Virgo", "Aug 23 - Sep 22"],
  ["libra", "Libra", "Sep 23 - Oct 22"],
  ["scorpio", "Scorpio", "Oct 23 - Nov 21"],
  ["sagittarius", "Sagittarius", "Nov 22 - Dec 21"],
  ["capricorn", "Capricorn", "Dec 22 - Jan 19"],
  ["aquarius", "Aquarius", "Jan 20 - Feb 18"],
  ["pisces", "Pisces", "Feb 19 - Mar 20"],
];

export default function DjMoodCard({ settings, onSettings }: { settings: DjSettings; onSettings: (s: DjSettings) => void }) {
  const [st, setSt] = useState<AnalysisStatus | null>(null);
  useEffect(() => {
    const load = () => api.djAnalysisStatus().then(setSt).catch(() => {});
    load();
    const un = api.onDjAnalysis(load);
    const t = setInterval(load, 15000);
    return () => { un.then((f) => f()); clearInterval(t); };
  }, []);
  const on = settings.analyze_enabled ?? true;
  const pct = st && st.total ? Math.round((st.done / st.total) * 100) : 0;
  return (
    <Box sx={{ bgcolor: "background.paper", borderRadius: 4, p: 3 }}>
      <Stack direction="row" spacing={1} alignItems="center">
        <FavoriteIcon color="primary" />
        <Typography variant="h6" sx={{ fontWeight: 700 }}>Moods</Typography>
      </Stack>
      <Typography variant="body2" color="text.secondary" sx={{ mt: 1 }}>
        The DJ listens to each song once, on your PC, to learn how it feels: tender, funky, brooding, wistful and more. It
        uses that to put songs together that belong together, and tells you what they share. Pick your star sign for a daily set that
        shows a different side of it each time, plus artists born under it (more of them in your sign's season).
      </Typography>
      <TextField select size="small" label="Your star sign" value={settings.star_sign ?? ""} sx={{ mt: 1.5, width: 260 }}
        onChange={(e) => onSettings({ ...settings, star_sign: e.target.value })}>
        <MenuItem value="">No sign sets</MenuItem>
        {SIGNS.map(([id, name, dates]) => <MenuItem key={id} value={id}>{name} ({dates})</MenuItem>)}
      </TextField>
      <FormControlLabel sx={{ mt: 0.5 }} label="Listen to my songs for mood sets"
        control={<Switch checked={on} onChange={(e) => { onSettings({ ...settings, analyze_enabled: e.target.checked }); if (e.target.checked) setTimeout(() => api.djAnalysisStart(), 500); }} />} />
      {on && st && st.total > 0 && (
        <Box sx={{ mt: 1 }}>
          <Typography variant="body2">
            {st.done >= st.total ? `Listened to all ${st.total.toLocaleString()} songs.` : `Listened to ${st.done.toLocaleString()} of ${st.total.toLocaleString()} songs${st.running ? "" : " (paused)"}.${st.done < 50 ? " Mood sets start once a few dozen are done." : ""}`}
          </Typography>
          {st.done < st.total && <LinearProgress variant="determinate" value={pct} sx={{ mt: 0.5, borderRadius: 1 }} />}
          {st.to_hear > 0 && (
            <>
              <Typography variant="body2" sx={{ mt: 1 }}>
                {st.heard >= st.to_hear ? "Knows how all of them feel." : `Knows how ${st.heard.toLocaleString()} of ${st.to_hear.toLocaleString()} feel${st.running ? "" : " (paused)"}. This takes a few hours and carries on whenever eSync is open.`}
              </Typography>
              {st.heard < st.to_hear && <LinearProgress variant="determinate" value={(st.heard / st.to_hear) * 100} sx={{ mt: 0.5, borderRadius: 1 }} />}
            </>
          )}
          {st.can_get_ear && (
            <Box sx={{ mt: 1.5 }}>
              <Typography variant="body2">With a listening model (a 60 MB download), the DJ can hear how your songs feel. It runs on this computer.</Typography>
              <Button variant="contained" sx={{ mt: 1 }} onClick={() => api.djHear().then(() => api.djAnalysisStatus()).then(setSt).catch(() => {})}>Get the listening model</Button>
            </Box>
          )}
          {st.problem && <Typography variant="body2" color="error" sx={{ mt: 1 }}>The DJ couldn't listen for how songs feel: {st.problem}</Typography>}
        </Box>
      )}
    </Box>
  );
}
