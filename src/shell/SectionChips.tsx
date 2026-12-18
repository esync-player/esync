// The row of square chips across the top of Library (the phone's look):
// the one that's open is filled in, the rest are outlined.
import { ButtonBase, Stack } from "@mui/material";
import { ink, scrim } from "../phone/look";

export default function SectionChips<T extends string>({ items, active, onPick, px = 2 }: {
  items: { id: T; label: string }[];
  active: T;
  onPick: (id: T) => void;
  px?: number;
}) {
  return (
    <Stack direction="row" gap={0.75} sx={{ flexShrink: 0, px, pt: 1.5, pb: 1, overflowX: "auto" }}>
      {items.map((s) => {
        const on = active === s.id;
        return (
          <ButtonBase key={s.id} onClick={() => onPick(s.id)} aria-pressed={on}
            sx={{ height: 36, px: 1.5, flexShrink: 0, fontSize: 13, fontWeight: 500, border: "1px solid",
              borderColor: on ? "text.primary" : ink(0.25), bgcolor: on ? "text.primary" : scrim(0.5), color: on ? "background.default" : "text.primary",
              transition: "background-color 120ms, border-color 120ms", "&:hover": { borderColor: on ? "text.primary" : ink(0.5) } }}>{s.label}</ButtonBase>
        );
      })}
    </Stack>
  );
}
