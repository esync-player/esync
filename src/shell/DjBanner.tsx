// The DJ is on: a crimson strip across the top, with End DJ. The same on
// the phone, the tablet and the computer.
import { Box, Button, Stack, Typography } from "@mui/material";
import { api } from "../api";
import type { Notify } from "../App";
import { MONO } from "../phone/look";

export default function DjBanner({ notify }: { notify: Notify }) {
  return (
    <Stack direction="row" alignItems="center" spacing={1.25} sx={{ flexShrink: 0, bgcolor: "var(--acc, #D90429)", color: "var(--onacc, #fff)", pl: 2, pr: 1, py: 0.75 }}>
      <Box sx={{ fontFamily: MONO, fontWeight: 500, fontSize: 11, letterSpacing: "1px", border: "1px solid", px: 0.6, py: 0.2, flexShrink: 0 }}>DJ ON</Box>
      <Typography sx={{ flex: 1, fontSize: 12.5, lineHeight: 1.35 }}>Shuffle and repeat are off. They come back when the DJ ends.</Typography>
      <Button size="small" onClick={() => api.djEnd().catch((e) => notify(String(e), "error"))}
        sx={{ bgcolor: "#0A0A0C", color: "#fff", borderRadius: 0, px: 1.25, minHeight: 36, fontWeight: 600, "&:hover": { bgcolor: "#0A0A0C" } }}>End DJ</Button>
    </Stack>
  );
}
