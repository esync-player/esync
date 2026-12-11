//! One-button "Like" for Rockbox: a small Lua script that adds the song
//! that's playing to the Liked playlist. It is installed in
//! `.rockbox/rocks/Like.lua`, which is where Rockbox's hotkey picker opens,
//! and is assigned once on the iPod (Settings > General Settings > System >
//! Hotkey > Open Plugin, or the WPS hotkey menu, then pick Like.lua).

use crate::device::rockbox_dir;
use crate::Result;
use std::path::{Path, PathBuf};

pub const SCRIPT_NAME: &str = "Like.lua";

const TEMPLATE: &str = r#"-- Like: add the playing song to the Liked playlist.
-- Installed by eSync. Assign it to the Now Playing hotkey.
local PLAYLIST = "@PLAYLIST@"

local function current_path()
  local ok, path = pcall(function()
    require("rbsettings")
    require("settings")
    return rb.settings.read("audio_current_track", rb.metadata.mp3_entry.path)
  end)
  if ok and path and path ~= "" then return path end
  ok, path = pcall(function()
    local t = rb.audio_current_track()
    return type(t) == "table" and t.path or nil
  end)
  if ok and path and path ~= "" then return path end
  return nil
end

-- Compare paths without the volume prefix (/<HDD0>) and ignoring case.
local function norm(p)
  p = p:gsub("^\239\187\191", ""):gsub("\r$", ""):gsub("^/<[^>]*>", "")
  return p:lower()
end

local path = current_path()
if not path then
  rb.splash(rb.HZ * 2, "Nothing is playing")
  return
end

local want = norm(path)
local text = ""
local f = io.open(PLAYLIST, "r")
if f then
  text = f:read("*a") or ""
  f:close()
  for line in text:gmatch("[^\n]+") do
    if not line:match("^%s*#") and norm(line) == want then
      rb.splash(rb.HZ * 2, "Already in Liked")
      return
    end
  end
end

f = io.open(PLAYLIST, "a")
if not f then
  rb.splash(rb.HZ * 2, "Couldn't open " .. PLAYLIST)
  return
end
if text == "" then
  f:write("\239\187\191")
elseif text:sub(-1) ~= "\n" then
  f:write("\n")
end
f:write(path .. "\n")
f:close()
rb.splash(rb.HZ * 2, "Added to Liked")
"#;

/// The iPod's Liked playlist: an existing `Playlists/Liked*.m3u8` (e.g. the
/// "Liked .m3u8" Rockbox made), or `Playlists/Liked Songs.m3u8`.
pub fn liked_playlist(device_root: &Path) -> PathBuf {
    let dir = device_root.join("Playlists");
    if let Ok(rd) = std::fs::read_dir(&dir) {
        let mut found: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
                n.starts_with("liked") && (n.ends_with(".m3u8") || n.ends_with(".m3u"))
            })
            .collect();
        found.sort();
        if let Some(p) = found.into_iter().next() {
            return p;
        }
    }
    dir.join("Liked Songs.m3u8")
}

pub fn render(playlist_rockbox_path: &str) -> String {
    let escaped = playlist_rockbox_path.replace('\\', "\\\\").replace('"', "\\\"");
    TEMPLATE.replace("@PLAYLIST@", &escaped)
}

/// Install or update the script. Returns its path on the device.
pub fn install(device_root: &Path) -> Result<PathBuf> {
    let pl = liked_playlist(device_root);
    let rel = pl.strip_prefix(device_root).unwrap_or(&pl).to_string_lossy().replace('\\', "/");
    let script = render(&format!("/{}", rel.trim_start_matches('/')));
    let dest = rockbox_dir(device_root).join("rocks").join(SCRIPT_NAME);
    std::fs::create_dir_all(dest.parent().expect("has parent"))?;
    if std::fs::read_to_string(&dest).ok().as_deref() != Some(script.as_str()) {
        std::fs::write(&dest, script)?;
    }
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installs_with_existing_playlist() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("Playlists")).unwrap();
        std::fs::write(d.path().join("Playlists/Liked .m3u8"), "").unwrap();
        let p = install(d.path()).unwrap();
        let s = std::fs::read_to_string(p).unwrap();
        assert!(s.contains("local PLAYLIST = \"/Playlists/Liked .m3u8\""));
    }

    #[test]
    fn defaults_when_no_playlist() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(liked_playlist(d.path()), d.path().join("Playlists").join("Liked Songs.m3u8"));
    }
}
