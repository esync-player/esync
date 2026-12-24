// Settings › Windows: how eSync's windows behave on the computer.
import { Box, Button, Card, CardContent, FormControlLabel, Slider, Stack, Switch, ToggleButton, ToggleButtonGroup, Typography } from "@mui/material";
import { useVisPrefs } from "../vis/prefs";
import { os } from "../platform";
import { useLayout } from "./layout";
import { openWin } from "./windows";

export default function WindowSettings() {
  const [layout, setLayout] = useLayout();
  const [prefs, setPrefs] = useVisPrefs();
  const toggle = (label: string, checked: boolean, onChange: (v: boolean) => void) => (
    <FormControlLabel control={<Switch checked={checked} onChange={(e) => onChange(e.target.checked)} />} label={label} />
  );
  return (
    <Card sx={{ bgcolor: "background.paper" }}>
      <CardContent>
        <Typography variant="h6" sx={{ mb: 2 }}>Windows</Typography>
        <Stack spacing={1.5} alignItems="flex-start">
          <Button variant="outlined" onClick={() => openWin("skin")}>Choose or make a skin</Button>
          {toggle("Play the visualizer behind the main window", prefs.background, (v) => setPrefs({ background: v }))}
          {prefs.background && (
            <>
              <Box sx={{ width: "100%", maxWidth: 360 }}>
                <Typography variant="body2">Its brightness</Typography>
                <Slider min={10} max={100} value={layout.bright} onChange={(_, v) => setLayout({ bright: v as number })} aria-label="Visualizer brightness behind the main window" />
              </Box>
              <Stack direction="row" alignItems="center" spacing={1.5}>
                <Typography variant="body2">Frames a second back there</Typography>
                <ToggleButtonGroup exclusive size="small" value={prefs.backgroundFps} aria-label="Background frames a second" onChange={(_, v) => v && setPrefs({ backgroundFps: v })}>
                  {[15, 20, 30].map((f) => <ToggleButton key={f} value={f} sx={{ px: 2.5 }}>{f}</ToggleButton>)}
                </ToggleButtonGroup>
              </Stack>
            </>
          )}
          {/* On Linux the desktop places windows itself (see wayland() in windows.rs). */}
          {os !== "linux" && toggle("Windows snap to each other and to the screen's edges", layout.snap, (v) => setLayout({ snap: v }))}
          {os !== "linux" && toggle("Windows stuck to the main window move with it", layout.dock, (v) => setLayout({ dock: v }))}
          {toggle("The main window's X shrinks eSync to the mini player instead of closing it", layout.xToMini, (v) => setLayout({ xToMini: v }))}
        </Stack>
      </CardContent>
    </Card>
  );
}
