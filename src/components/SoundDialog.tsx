import { Alert, Box, Button, Dialog, DialogActions, DialogContent, DialogTitle, FormControlLabel, MenuItem, Slider, Stack, Switch, TextField, Typography } from "@mui/material";
import { usePlayer } from "../player/PlayerContext";
import { EqSettings } from "../api";
import CrossfadeSetting from "./CrossfadeSetting";

const BANDS = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];

const PRESETS: Record<string, number[]> = {
  Flat: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
  "Bass boost": [6, 5, 4, 2, 0, 0, 0, 0, 0, 0],
  "Treble boost": [0, 0, 0, 0, 0, 1, 2, 4, 5, 6],
  Loudness: [5, 4, 2, 0, -1, 0, 0, 2, 4, 5],
  Rock: [4, 3, -2, -3, -1, 2, 4, 5, 5, 5],
  Pop: [-1, 2, 4, 5, 3, 0, -1, -1, -1, -1],
  Classical: [0, 0, 0, 0, 0, 0, -3, -3, -3, -5],
  Vocal: [-2, -2, -1, 1, 3, 3, 2, 1, 0, -1],
};

/** Equalizer, ReplayGain and output mode. */
export default function SoundDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const player = usePlayer();
  const s = player.status?.settings;
  if (!s) return null;
  const eq = s.eq;
  const setEq = (patch: Partial<EqSettings>) => player.updateSettings({ eq: { ...eq, ...patch } });
  const out = player.status?.output;

  return (
    <Dialog open={open} onClose={onClose} maxWidth="md" fullWidth>
      <DialogTitle>Sound</DialogTitle>
      <DialogContent>
        <Stack spacing={3}>
          <Box>
            <FormControlLabel control={<Switch checked={s.exclusive} onChange={(e) => player.updateSettings({ exclusive: e.target.checked })} />}
              label="Exclusive mode (bit-perfect)" />
            <Typography variant="body2" color="text.secondary">
              Plays each file at its own sample rate and bit depth with nothing in between, straight to your DAC. Other apps can't play sound
              while it's on, and the equalizer, ReplayGain and volume slider are bypassed: use your amp's volume.
            </Typography>
            {out?.note && <Alert severity="warning" sx={{ mt: 1 }}>{out.note}</Alert>}
          </Box>

          <Box sx={{ opacity: s.exclusive ? 0.5 : 1 }}>
            <Stack direction="row" alignItems="center" spacing={2}>
              <FormControlLabel control={<Switch checked={eq.enabled} onChange={(e) => setEq({ enabled: e.target.checked })} />} label="Equalizer" />
              <TextField select label="Preset" value="" sx={{ width: 180 }}
                onChange={(e) => setEq({ bands: PRESETS[e.target.value], enabled: true })}>
                {Object.keys(PRESETS).map((p) => <MenuItem key={p} value={p}>{p}</MenuItem>)}
              </TextField>
            </Stack>
            <Stack direction="row" spacing={2} sx={{ height: 200, mt: 2, px: 1 }} alignItems="stretch">
              <Stack alignItems="center" spacing={1}>
                <Slider orientation="vertical" min={-12} max={12} step={0.5} value={eq.preamp} disabled={!eq.enabled}
                  onChange={(_, v) => setEq({ preamp: v as number })} valueLabelDisplay="auto" valueLabelFormat={(v) => `${v > 0 ? "+" : ""}${v} dB`} />
                <Typography variant="caption" color="text.secondary">Pre</Typography>
              </Stack>
              <Box sx={{ width: "1px", bgcolor: "divider" }} />
              {BANDS.map((b, i) => (
                <Stack key={b} alignItems="center" spacing={1} sx={{ flex: 1 }}>
                  <Slider orientation="vertical" min={-12} max={12} step={0.5} value={eq.bands[i]} disabled={!eq.enabled}
                    onChange={(_, v) => setEq({ bands: eq.bands.map((x, j) => (j === i ? (v as number) : x)) })}
                    valueLabelDisplay="auto" valueLabelFormat={(v) => `${v > 0 ? "+" : ""}${v} dB`} />
                  <Typography variant="caption" color="text.secondary">{b}</Typography>
                </Stack>
              ))}
            </Stack>
          </Box>

          <Stack direction="row" spacing={2} sx={{ opacity: s.exclusive ? 0.5 : 1 }}>
            <TextField select label="ReplayGain (even out loudness)" value={s.replay_gain} sx={{ maxWidth: 280 }}
              onChange={(e) => player.updateSettings({ replay_gain: e.target.value as typeof s.replay_gain })}>
              <MenuItem value="off">Off</MenuItem>
              <MenuItem value="album">By album</MenuItem>
              <MenuItem value="track">By song</MenuItem>
            </TextField>
            <TextField type="number" label="Songs without ReplayGain (dB)" value={s.untagged_gain_db} sx={{ maxWidth: 240 }}
              disabled={s.replay_gain === "off"} inputProps={{ step: 0.5, min: -15, max: 15 }}
              onChange={(e) => player.updateSettings({ untagged_gain_db: Number(e.target.value) || 0 })} />
          </Stack>

          <CrossfadeSetting />
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={() => setEq({ bands: PRESETS.Flat, preamp: 0 })}>Reset equalizer</Button>
        <Button variant="contained" onClick={onClose}>Done</Button>
      </DialogActions>
    </Dialog>
  );
}
