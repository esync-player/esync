// Skins: pick one, or make one and share it as a small file. Changes show
// in every eSync window right away.
import { useState } from "react";
import { Box, Button, ButtonBase, MenuItem, Slider, Stack, TextField, ToggleButton, ToggleButtonGroup, Typography } from "@mui/material";
import { alpha } from "@mui/material/styles";
import CloseIcon from "@mui/icons-material/CloseRounded";
import FileOpenIcon from "@mui/icons-material/FileOpenOutlined";
import ShareIcon from "@mui/icons-material/IosShareRounded";
import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { Notify, useSkin, useThemePref } from "../Shell";
import { DISPLAY, sectionTitle, SMALL_R } from "../phone/look";
import { FONTS, fromFile, look, mix, newId, saveSkins, Skin, SKIN_EXT, SkinFont, STARTERS, toFile, useSkins } from "../skins/skin";
import { pictureOf } from "../skins/living";
import { Surface, SURFACES } from "../skins/surfaces";
import { isOriginal, ORIGINALS } from "../vis/originals";
import { shortName, stillOf } from "../vis/stills";
import { useLayout } from "./layout";
import { SHAPES } from "./mini";

/** The id of a skin being made, before it's saved. */
const DRAFT = "draft";
const FILTERS = [{ name: "eSync skin", extensions: [SKIN_EXT] }];

export default function SkinTool({ notify }: { notify: Notify }) {
  const { mine } = useSkins();
  const skin = useSkin();
  const [, setThemePref] = useThemePref();
  const [, setLayout] = useLayout();
  const [name, setName] = useState(mine.some((s) => s.id === skin.id) ? skin.name : "My skin");

  const use = (s: Skin) => {
    // Its own mini player shape, until another one is picked.
    setLayout({ mini: null });
    if (s.id === "std" || s.id === "light") {
      // The standard look goes with Settings' light or dark.
      setThemePref(s.id === "std" ? "dark" : "light");
      saveSkins({ active: null });
    } else saveSkins({ active: s });
    if (mine.some((m) => m.id === s.id)) setName(s.name);
  };
  const edit = (patch: Partial<Skin>) => {
    if (patch.mini) setLayout({ mini: null });
    saveSkins({ active: { ...skin, ...patch, id: DRAFT, name: name.trim() || "My skin" } });
  };
  /** Into the list; one with the same name is replaced. */
  const keep = (s: Skin) => {
    const same = mine.find((m) => m.name.toLowerCase() === s.name.toLowerCase());
    const kept = { ...s, id: same?.id ?? newId() };
    saveSkins({ mine: same ? mine.map((m) => (m.id === same.id ? kept : m)) : [...mine, kept], active: kept });
    setLayout({ mini: null });
    setName(kept.name);
    return !!same;
  };
  const saveIt = () => {
    const s = { ...skin, name: name.trim() || "My skin" };
    const replaced = keep(s);
    notify(replaced ? `Saved the changes to "${s.name}".` : `"${s.name}" is now in your skins.`, "success");
  };
  const remove = (s: Skin) => {
    saveSkins({ mine: mine.filter((m) => m.id !== s.id), ...(skin.id === s.id ? { active: null } : {}) });
    notify(`Removed "${s.name}".`, "info", { label: "Undo", run: () => saveSkins({ mine: [...mine], ...(skin.id === s.id ? { active: s } : {}) }) });
  };
  const share = async () => {
    try {
      const shared = { ...skin, name: skin.id === DRAFT ? name.trim() || "My skin" : skin.name };
      const file = shared.name.replace(/[<>:"/\\|?*\u0000-\u001f]/g, " ").replace(/[. ]+$/, "").trim() || "skin";
      const path = await save({ title: "Share this skin", defaultPath: `${file}.${SKIN_EXT}`, filters: FILTERS });
      if (!path) return;
      await invoke("skin_write", { path, text: toFile(shared) });
      notify("Saved the skin as a file. Send it to anyone with eSync: they open it from their Skins window.", "success");
    } catch (e) {
      notify(String(e), "error");
    }
  };
  const load = async () => {
    try {
      const path = await open({ title: "Open a skin", filters: FILTERS });
      if (typeof path !== "string") return;
      const s = fromFile(await invoke<string>("skin_read", { path }));
      keep(s);
      notify(`"${s.name}" is now in your skins.`, "success");
    } catch (e) {
      notify(e instanceof Error ? e.message : String(e), "error");
    }
  };

  const choice = <T extends string>(label: string, value: T, options: [T, string, string?][], set: (v: T) => void) => (
    <Box sx={{ display: "grid", gridTemplateColumns: "84px minmax(0, 1fr)", alignItems: "center", gap: 1 }}>
      <Typography variant="body2">{label}</Typography>
      <ToggleButtonGroup exclusive fullWidth size="small" value={value} aria-label={label} onChange={(_, v) => v && set(v)}>
        {options.map(([v, text, font]) => <ToggleButton key={v} value={v} sx={{ px: 0.25, flex: "1 1 auto", width: "auto", minWidth: 0, fontFamily: font, fontSize: font ? 12 : undefined, whiteSpace: "nowrap" }}>{text}</ToggleButton>)}
      </ToggleButtonGroup>
    </Box>
  );
  const colour = (label: string, value: string, set: (v: string) => void) => (
    <Box component="label" sx={{ display: "flex", alignItems: "center", gap: 1.25, fontSize: 14, cursor: "pointer" }}>
      <Box component="input" type="color" value={value} onChange={(e: React.ChangeEvent<HTMLInputElement>) => set(e.target.value)}
        sx={{ width: 44, height: 44, p: "3px", bgcolor: "transparent", border: "1px solid var(--line2)", borderRadius: SMALL_R, cursor: "pointer" }} />
      {label}
    </Box>
  );
  const range = (label: string, value: number, max: number, set: (v: number) => void) => (
    <Box>
      <Typography variant="body2">{label}</Typography>
      <Slider size="small" min={0} max={max} value={value} aria-label={label} onChange={(_, v) => set(v as number)} />
    </Box>
  );
  const [layout] = useLayout();

  return (
    <Box sx={{ height: "100%", display: "grid", gridTemplateColumns: "minmax(0, 1fr) 318px" }}>
      <Box sx={{ p: 2, minHeight: 0, overflow: "auto", display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(190px, 1fr))", gap: 2, alignContent: "start" }}>
        {[...STARTERS, ...mine].map((s) => <SkinCard key={s.id} skin={s} on={skin.id === s.id} onUse={() => use(s)} onRemove={mine.includes(s) ? () => remove(s) : undefined} />)}
        <ButtonBase onClick={load} sx={{ aspectRatio: "16 / 10", alignSelf: "start", border: "1px dashed var(--line2)", borderRadius: SMALL_R, flexDirection: "column", gap: 1, fontSize: 14, fontWeight: 600, "&:hover": { bgcolor: "var(--hov)" } }}>
          <FileOpenIcon />Open a skin file
        </ButtonBase>
      </Box>
      <Stack spacing={1.75} sx={{ p: 2, minHeight: 0, overflow: "auto", borderLeft: "1px solid var(--line)" }}>
        <Typography component="h2" sx={sectionTitle}>Make your own</Typography>
        <Box sx={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 1 }}>
          {colour("Accent", skin.acc, (acc) => edit({ acc }))}
          {colour("Background", skin.bg, (bg) => edit({ bg }))}
        </Box>
        {range("How much visualizer shows through", 100 - skin.a, 70, (v) => edit({ a: 100 - v }))}
        {range("Rounded corners", skin.r, 26, (r) => edit({ r }))}
        {choice("Player", skin.player, [["top", "Top"], ["bottom", "Bottom"]], (player) => edit({ player }))}
        {choice("Queue", skin.queue, [["left", "Left"], ["right", "Right"]], (queue) => edit({ queue }))}
        <TextField select label="Made of" value={skin.tex} onChange={(e) => edit({ tex: e.target.value as Surface })}>
          {(Object.keys(SURFACES) as Surface[]).map((t) => <MenuItem key={t} value={t}>{SURFACES[t].label}</MenuItem>)}
        </TextField>
        <TextField select label="Visualizer behind it" value={skin.vis && isOriginal(skin.vis) ? skin.vis : ""} onChange={(e) => edit({ vis: e.target.value || undefined })}
          SelectProps={{ displayEmpty: true }} InputLabelProps={{ shrink: true }}>
          <MenuItem value="">Any, changing as usual</MenuItem>
          {Object.keys(ORIGINALS).map((n) => <MenuItem key={n} value={n}>{shortName(n)}</MenuItem>)}
        </TextField>
        {choice("Font", skin.font, (Object.keys(FONTS) as SkinFont[]).map((f) => [f, FONTS[f].label, FONTS[f].css]), (font) => edit({ font }))}
        {/* Only the shape changed: that's the listener's choice, not a new skin. */}
        {choice("Mini player", layout.mini ?? skin.mini, [["e", SHAPES.e.label], ["disc", SHAPES.disc.label], ["pill", SHAPES.pill.label]], (mini) => (skin.id === DRAFT ? edit({ mini }) : setLayout({ mini })))}
        <TextField label="Skin name" value={name} onChange={(e) => setName(e.target.value)} inputProps={{ maxLength: 40 }} />
        <Box sx={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 1 }}>
          <Button variant="contained" onClick={saveIt}>Save skin</Button>
          <Button variant="outlined" startIcon={<ShareIcon />} onClick={share}>Share</Button>
        </Box>
      </Stack>
    </Box>
  );
}

/** A small drawing of the main window in this skin. */
function SkinCard({ skin: s, on, onUse, onRemove }: { skin: Skin; on: boolean; onUse: () => void; onRemove?: () => void }) {
  const l = look(s);
  const panel = mix(l.solid, l.text, 0.07);
  const r = Math.min(12, s.r), r2 = Math.min(7, Math.round(s.r / 2));
  const m = SURFACES[s.tex];
  // Like the real thing: the visualizer at the back, the panels over it.
  const behind = s.vis && stillOf(s.vis);
  // Living panels: a picture of them drawn for this card.
  const alive = m.live ? pictureOf(s) : null;
  const piece = {
    bgcolor: behind ? alpha(l.solid, Math.max(0.5, s.a / 100)) : panel, backgroundImage: m.tex, borderRadius: `${r2}px`,
    ...(m.edge ? { border: `${Math.min(2, m.edge[0])}px solid`, borderColor: m.edge[1] } : {}),
    ...(m.sewn ? { outline: `1px dashed ${s.acc}`, outlineOffset: "-3px" } : {}),
  };
  return (
    <Box sx={{ position: "relative", minWidth: 0, "&:hover .rm": { opacity: 1 } }}>
      <ButtonBase onClick={onUse} aria-pressed={on} sx={{ display: "block", width: "100%", textAlign: "left" }}>
        <Box sx={{ display: "flex", flexDirection: "column", gap: "4px", aspectRatio: "16 / 10", p: "6px", bgcolor: s.bg, backgroundImage: alive ? `url("${alive}")${behind ? `, url("${behind}")` : ""}` : behind ? `linear-gradient(${alpha(s.bg, 0.3)}, ${alpha(s.bg, 0.3)}), url("${behind}")` : undefined, backgroundSize: "cover", borderRadius: `${r}px`, outline: `3px solid ${on ? "var(--acc)" : "var(--line)"}`, outlineOffset: 1 }}>
          <Box sx={{ display: "flex", alignItems: "center", gap: "5px", height: "14%" }}>
            <Box sx={{ height: "100%", aspectRatio: "1", borderRadius: "50%", bgcolor: s.acc }} />
            <Box sx={{ fontFamily: FONTS[s.font].css, fontWeight: 700, fontSize: 11, color: l.text, ...(behind || alive ? { px: 0.5, bgcolor: alpha(s.bg, 0.75), borderRadius: "3px" } : {}) }}>eSync</Box>
          </Box>
          {!alive && <Box sx={{ order: 2, flex: 1, display: "flex", gap: "4px" }}>
            <Box sx={{ order: 2, flex: 1, ...piece }} />
            <Box sx={{ order: s.queue === "left" ? 1 : 3, width: "30%", ...piece }} />
          </Box>}
          {!alive && <Box sx={{ order: s.player === "top" ? 1 : 3, height: "20%", px: 1, display: "flex", alignItems: "center", gap: 1, ...piece }}>
            <Box sx={{ width: 12, height: 12, bgcolor: l.text, borderRadius: `${r2}px` }} />
            <Box sx={{ flex: 1, height: 3, background: `linear-gradient(to right, ${s.acc} 45%, ${l.line2} 45%)` }} />
          </Box>}
        </Box>
        <Typography noWrap sx={{ mt: 1.1, fontWeight: 600, fontSize: 14, fontFamily: DISPLAY }}>{s.name}</Typography>
      </ButtonBase>
      {onRemove && (
        <ButtonBase className="rm" aria-label={`Remove ${s.name}`} onClick={onRemove}
          sx={{ position: "absolute", right: 6, top: 6, width: 28, height: 28, borderRadius: "50%", bgcolor: "rgba(10,10,12,.8)", color: "#fff", opacity: 0, transition: "opacity .15s", "&.Mui-focusVisible": { opacity: 1 } }}>
          <CloseIcon sx={{ fontSize: 17 }} />
        </ButtonBase>
      )}
    </Box>
  );
}
