import { IconButton, InputAdornment, TextField } from "@mui/material";
import FolderOpenIcon from "@mui/icons-material/FolderOpen";
import { open } from "@tauri-apps/plugin-dialog";
import { isPhone } from "../platform";

export default function FolderField(props: { label: string; value: string; helperText?: string; onChange: (v: string) => void }) {
  const browse = async () => {
    const picked = await open({ directory: true, defaultPath: props.value || undefined });
    if (typeof picked === "string") props.onChange(picked);
  };
  return (
    <TextField
      label={props.label}
      value={props.value}
      helperText={props.helperText}
      onChange={(e) => props.onChange(e.target.value)}
      // A phone has no folder picker that gives a real path: type it.
      slotProps={isPhone ? undefined : {
        input: {
          endAdornment: (
            <InputAdornment position="end">
              <IconButton aria-label={`Browse for ${props.label}`} onClick={browse} edge="end">
                <FolderOpenIcon />
              </IconButton>
            </InputAdornment>
          ),
        },
      }}
    />
  );
}
