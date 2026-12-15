import { isPhone } from "../platform";
import { Box } from "@mui/material";
import StarIcon from "@mui/icons-material/Star";
import StarBorderIcon from "@mui/icons-material/StarBorder";
import { useState } from "react";

/** Five clickable stars. Clicking the current rating clears it. */
export default function Stars({ value, onChange, size = isPhone ? 22 : 16 }: { value: number; onChange: (v: number) => void; size?: number }) {
  const [hover, setHover] = useState<number | null>(null);
  const shown = hover ?? value;
  return (
    <Box sx={{ display: "inline-flex", alignItems: "center", lineHeight: 0 }} onMouseLeave={() => setHover(null)}>
      {[1, 2, 3, 4, 5].map((n) => {
        const on = n <= shown;
        const Icon = on ? StarIcon : StarBorderIcon;
        return (
          <Box
            key={n}
            component="span"
            role="button"
            aria-label={`${n} star${n > 1 ? "s" : ""}`}
            onMouseEnter={isPhone ? undefined : () => setHover(n)}
            onClick={(e) => {
              e.stopPropagation();
              onChange(n === value ? 0 : n);
            }}
            onDoubleClick={(e) => e.stopPropagation()}
            sx={{ cursor: "pointer", color: on ? "primary.main" : "text.disabled", opacity: on || hover !== null ? 1 : 0.5 }}
          >
            <Icon sx={{ fontSize: size }} />
          </Box>
        );
      })}
    </Box>
  );
}
