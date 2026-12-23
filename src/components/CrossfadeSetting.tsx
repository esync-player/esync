// How songs run into each other: used in the Sound window and on the DJ page.
import { Box, MenuItem, Slider, Stack, TextField, Typography } from "@mui/material";
import { usePlayer } from "../player/PlayerContext";

export default function CrossfadeSetting() {
  const player = usePlayer();
  const s = player.status?.settings;
  if (!s) return null;
  const off = s.crossfade === "off" || s.exclusive;
  return (
    <Box>
      <Stack direction="row" spacing={3} alignItems="center" flexWrap="wrap" useFlexGap>
        <TextField select size="small" label="Crossfade" value={s.crossfade} disabled={s.exclusive} sx={{ width: 180 }}
          onChange={(e) => player.updateSettings({ crossfade: e.target.value as typeof s.crossfade })}>
          <MenuItem value="off">Off</MenuItem>
          <MenuItem value="dj">In DJ shows</MenuItem>
          <MenuItem value="all">Everywhere</MenuItem>
        </TextField>
        <Stack direction="row" spacing={2} alignItems="center" sx={{ opacity: off ? 0.5 : 1 }}>
          <Slider key={s.crossfade_secs} aria-label="Crossfade length" size="small" min={2} max={12} step={1} defaultValue={s.crossfade_secs} disabled={off}
            onChangeCommitted={(_, v) => player.updateSettings({ crossfade_secs: v as number })}
            valueLabelDisplay="auto" valueLabelFormat={(v) => `${v} s`} sx={{ width: 140 }} />
          <Typography variant="body2" color="text.secondary">{s.crossfade_secs} seconds</Typography>
        </Stack>
      </Stack>
      <Typography variant="body2" color="text.secondary" sx={{ mt: 1 }}>
        {s.exclusive
          ? "Exclusive mode plays every file untouched, so songs can't be mixed. Turn it off (Sound) to crossfade."
          : "Songs melt into each other, and the DJ talks over the ends. Albums played in order stay gapless."}
      </Typography>
    </Box>
  );
}
