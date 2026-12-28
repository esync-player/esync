// The bar between two sections of the main window: drag it (or use the
// arrow keys) to give one of them more room, double-click for the usual size.
import { useRef } from "react";
import { Box, ButtonBase } from "@mui/material";

export const SPLIT = 12;

export default function Splitter({ across, value, sign, min, max, onChange, onReset, label, order, size = SPLIT }: {
  /** Splits left from right (else top from bottom). */
  across: boolean;
  value: number;
  /** 1 when moving right (or down) makes the section bigger, -1 when smaller. */
  sign: 1 | -1;
  min: number;
  max: number;
  onChange: (v: number) => void;
  onReset: () => void;
  label: string;
  order: number;
  /** How wide the bar is. */
  size?: number;
}) {
  const from = useRef<{ at: number; value: number } | null>(null);
  const set = (v: number) => onChange(Math.round(Math.max(min, Math.min(max, v))));
  const at = (e: React.PointerEvent) => (across ? e.clientX : e.clientY);
  return (
    <ButtonBase component="div" role="separator" disableRipple aria-label={label} aria-orientation={across ? "vertical" : "horizontal"} aria-valuenow={value} aria-valuemin={min} aria-valuemax={max}
      title="Drag to resize. Double-click for the usual size."
      onPointerDown={(e: React.PointerEvent) => {
        if (e.button !== 0) return;
        from.current = { at: at(e), value };
        e.currentTarget.setPointerCapture(e.pointerId);
      }}
      onPointerMove={(e: React.PointerEvent) => { if (from.current) set(from.current.value + (at(e) - from.current.at) * sign); }}
      onPointerUp={() => { from.current = null; }}
      onPointerCancel={() => { from.current = null; }}
      onDoubleClick={onReset}
      onKeyDown={(e: React.KeyboardEvent) => {
        const d = across ? { ArrowLeft: -16, ArrowRight: 16 }[e.key] : { ArrowUp: -16, ArrowDown: 16 }[e.key];
        if (!d) return;
        e.preventDefault();
        set(value + d * sign);
      }}
      sx={{ order, flexShrink: 0, touchAction: "none", cursor: across ? "col-resize" : "row-resize", ...(across ? { width: size, alignSelf: "stretch" } : { height: size, width: "100%" }),
        "&:hover > div, &:active > div, &.Mui-focusVisible > div": { bgcolor: "var(--acc)" } }}>
      <Box sx={{ borderRadius: 9, bgcolor: "var(--line2)", transition: "background-color .15s", ...(across ? { width: 3, height: 44 } : { width: 44, height: 3 }) }} />
    </ButtonBase>
  );
}
