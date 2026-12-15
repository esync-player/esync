// The eSync mark: a crimson "e" with a carved ">" chevron (brand/svg/esync-hero-transparent.svg).
import { Box, SxProps, Theme } from "@mui/material";

export const MARK_PATH =
  "M452.28,294.40 A200.00,200.00 0 1,0 439.13,336.40 L350.40,336.40 A124.00,124.00 0 0,1 159.96,334.44 L238.40,256.00 L159.96,177.56 A124.00,124.00 0 0,1 373.90,217.60 L279.60,217.60 L318.00,256.00 L279.60,294.40 Z";

export default function BrandMark({ size = 32, sx }: { size?: number; sx?: SxProps<Theme> }) {
  return (
    <Box component="svg" viewBox="56 56 400 400" role="img" aria-label="eSync" sx={{ width: size, height: size, flexShrink: 0, color: "primary.main", ...sx }}>
      <path fill="currentColor" d={MARK_PATH} />
    </Box>
  );
}

/** The eSync wordmark: a crimson "e" and the rest in the text colour. */
export function Wordmark({ size = 28 }: { size?: number }) {
  return (
    <Box component="span" sx={{ fontFamily: '"Space Grotesk", "Chakra Petch", Inter, "Roboto Flex", system-ui, sans-serif', fontWeight: 700, fontSize: size, letterSpacing: -0.5, lineHeight: 1 }}>
      <Box component="span" sx={{ color: "primary.main" }}>e</Box>Sync
    </Box>
  );
}
