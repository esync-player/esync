//! Which iPod is this, and what can eSync do with it?
//!
//! Every iPod that shows up as a drive has an `iPod_Control` folder. The
//! model comes from (in order): Rockbox's own `rockbox-info.txt`, the order
//! number in `iPod_Control/Device/SysInfo` ("ModelNumStr"), or the last
//! three letters of the serial number (in SysInfo or SysInfoExtended), which
//! Apple ties to a model. The model tables are facts about Apple's
//! products, as gathered by the libgpod project.
//!
//! What eSync does with each family:
//! - Rockbox running: the full sync (any Rockbox iPod, not only the Classic).
//! - Can run Rockbox, but doesn't yet: say so; until then it can't be synced.
//! - iPod shuffle: its own small database (`iTunesSD`), see [`crate::shuffle`].
//! - iPod nano 3rd generation and later, iPod touch: Apple's database there
//!   carries a signature tied to each iPod that only iTunes makes, so eSync
//!   explains that instead of writing something the iPod would ignore.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Family {
    Gen1,
    Gen2,
    Gen3,
    Gen4,
    Photo,
    Mini1,
    Mini2,
    Video,
    Video55,
    Classic6,
    Classic65,
    Classic7,
    Nano1,
    Nano2,
    Nano3,
    Nano4,
    Nano5,
    Nano6,
    Nano7,
    Shuffle1,
    Shuffle2,
    Shuffle3,
    Shuffle4,
    Touch,
    Iphone,
}

use Family::*;

impl Family {
    pub fn name(self) -> &'static str {
        match self {
            Gen1 => "iPod (1st generation)",
            Gen2 => "iPod (2nd generation)",
            Gen3 => "iPod (3rd generation)",
            Gen4 => "iPod (4th generation)",
            Photo => "iPod photo / color",
            Mini1 => "iPod mini (1st generation)",
            Mini2 => "iPod mini (2nd generation)",
            Video => "iPod video (5th generation)",
            Video55 => "iPod video (5.5th generation)",
            Classic6 => "iPod classic (6th generation)",
            Classic65 => "iPod classic (6.5th generation)",
            Classic7 => "iPod classic (7th generation)",
            Nano1 => "iPod nano (1st generation)",
            Nano2 => "iPod nano (2nd generation)",
            Nano3 => "iPod nano (3rd generation)",
            Nano4 => "iPod nano (4th generation)",
            Nano5 => "iPod nano (5th generation)",
            Nano6 => "iPod nano (6th generation)",
            Nano7 => "iPod nano (7th generation)",
            Shuffle1 => "iPod shuffle (1st generation)",
            Shuffle2 => "iPod shuffle (2nd generation)",
            Shuffle3 => "iPod shuffle (3rd generation)",
            Shuffle4 => "iPod shuffle (4th generation)",
            Touch => "iPod touch",
            Iphone => "iPhone",
        }
    }

    /// The Rockbox build for this model, if Rockbox runs well on it.
    pub fn rockbox_target(self) -> Option<&'static str> {
        Some(match self {
            Gen1 | Gen2 => "ipod1g2g",
            Gen3 => "ipod3g",
            Gen4 => "ipod4g",
            Photo => "ipodcolor",
            Mini1 => "ipodmini1g",
            Mini2 => "ipodmini2g",
            Video | Video55 => "ipodvideo",
            Classic6 | Classic65 | Classic7 => "ipod6g",
            Nano1 => "ipodnano1g",
            Nano2 => "ipodnano2g",
            _ => return None,
        })
    }

    pub fn is_shuffle(self) -> bool {
        matches!(self, Shuffle1 | Shuffle2 | Shuffle3 | Shuffle4)
    }

    /// From a Rockbox target name (rockbox-info.txt).
    pub fn from_rockbox_target(t: &str) -> Option<Family> {
        Some(match t {
            "ipod1g2g" => Gen2,
            "ipod3g" => Gen3,
            "ipod4g" => Gen4,
            "ipodcolor" => Photo,
            "ipodmini1g" => Mini1,
            "ipodmini2g" => Mini2,
            "ipodvideo" => Video,
            "ipod6g" => Classic6,
            "ipodnano1g" => Nano1,
            "ipodnano2g" => Nano2,
            _ => return None,
        })
    }
}

/// How eSync syncs this iPod.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncKind {
    /// Rockbox is on it: the full sync.
    Rockbox,
    /// Rockbox runs on this model but isn't installed yet.
    NeedsRockbox,
    /// An iPod shuffle: eSync fills it and writes its iTunesSD.
    Shuffle,
    /// Nothing eSync can write that this iPod would read.
    Unsupported,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Identity {
    /// The model family, when it could be told.
    pub family: Option<Family>,
    /// "iPod classic (6th generation)", or a best guess.
    pub name: String,
    /// Capacity in GB from the model table (0 when unknown).
    pub capacity_gb: f32,
    /// Apple's order number, e.g. "MB147".
    pub model_number: Option<String>,
    pub sync: SyncKind,
    /// One or two plain sentences on what eSync does with it, and why.
    pub note: String,
}

include!("ipod_models.rs");

fn model_by_number(num: &str) -> Option<(Family, f32)> {
    // "xB147" / "MB147LL" -> "B147"
    let n = num.trim();
    let n = n.strip_prefix(|c: char| c.is_ascii_alphabetic()).filter(|r| r.len() >= 4).unwrap_or(n);
    let key = n.get(..4)?;
    MODELS.iter().find(|(m, _, _)| *m == key).map(|&(_, f, c)| (f, c))
}

fn model_by_serial(serial: &str) -> Option<(String, Family, f32)> {
    let s = serial.trim();
    let tail = s.get(s.len().checked_sub(3)?..)?;
    let num = SERIALS.iter().find(|(t, _)| *t == tail)?.1;
    model_by_number(num).map(|(f, c)| (num.to_string(), f, c))
}

/// "Key: value" lines of SysInfo.
fn sysinfo_field(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        (k.trim() == key).then(|| v.trim().to_string()).filter(|v| !v.is_empty())
    })
}

/// `<key>K</key><string>V</string>` from SysInfoExtended (an XML plist).
fn plist_string(text: &str, key: &str) -> Option<String> {
    let at = text.find(&format!("<key>{key}</key>"))?;
    let rest = &text[at..];
    let s = rest.find("<string>")? + "<string>".len();
    let e = rest[s..].find("</string>")?;
    Some(rest[s..s + e].trim().to_string()).filter(|v| !v.is_empty())
}

/// Is this drive an iPod (Rockbox or Apple's firmware)?
pub fn is_ipod(root: &Path) -> bool {
    root.join("iPod_Control").is_dir() || root.join(".rockbox").is_dir()
}

/// Work out which iPod this is and how eSync syncs it.
pub fn identify(root: &Path) -> Identity {
    let rockbox_target = std::fs::read_to_string(root.join(".rockbox").join("rockbox-info.txt"))
        .ok()
        .and_then(|t| sysinfo_field(&t, "Target"));
    let rockbox = root.join(".rockbox").is_dir();
    let dev = root.join("iPod_Control").join("Device");
    let sysinfo = std::fs::read_to_string(dev.join("SysInfo")).unwrap_or_default();
    let extended = std::fs::read_to_string(dev.join("SysInfoExtended")).unwrap_or_default();

    let mut model_number = sysinfo_field(&sysinfo, "ModelNumStr");
    let mut found = model_number.as_deref().and_then(model_by_number);
    if found.is_none() {
        let serial = sysinfo_field(&sysinfo, "pszSerialNumber").or_else(|| plist_string(&extended, "SerialNumber"));
        if let Some((num, f, c)) = serial.as_deref().and_then(model_by_serial) {
            model_number = Some(format!("M{num}"));
            found = Some((f, c));
        }
    }
    let mut family = found.map(|(f, _)| f);
    let capacity_gb = found.map_or(0.0, |(_, c)| c);
    // Rockbox knows what it was built for; trust it over a guess.
    if let Some(f) = rockbox_target.as_deref().and_then(Family::from_rockbox_target) {
        if family.is_none_or(|g| g.rockbox_target() != f.rockbox_target()) {
            family = Some(f);
        }
    }
    // An unknown model with Apple's shuffle database is a shuffle.
    let shuffle_db = root.join("iPod_Control").join("iTunes").join("iTunesSD").is_file();
    if family.is_none() && shuffle_db && !rockbox {
        family = Some(Shuffle2);
    }
    let model_number = model_number.map(|m| {
        let m = m.trim_start_matches(|c: char| c == 'x' || c == 'X').to_string();
        if m.starts_with('M') { m } else { format!("M{m}") }
    });

    let (sync, note) = match family {
        _ if rockbox && rockbox_target.is_some() => (SyncKind::Rockbox, "Rockbox is on this iPod, so eSync syncs your whole library, playlists, ratings and play counts.".to_string()),
        Some(f) if f.rockbox_target().is_some() => (
            SyncKind::NeedsRockbox,
            format!(
                "This iPod can run Rockbox, which is what eSync syncs to (any format, your ratings and play counts, no iTunes). It's still on Apple's software. {}",
                if f.rockbox_target() == Some("ipod6g") {
                    "eSync can put your custom Rockbox on it: that's a one-time step done together with the iPod plugged in."
                } else {
                    "Install Rockbox on it with the Rockbox Utility from rockbox.org, then plug it in again."
                }
            ),
        ),
        Some(f) if f.is_shuffle() => (
            SyncKind::Shuffle,
            "An iPod shuffle runs Apple's own software, so eSync fills it with songs it can play (MP3, AAC and WAV, converting the rest to MP3) and writes the shuffle's song list.".to_string(),
        ),
        Some(Nano3 | Nano4) => (
            SyncKind::Unsupported,
            "eSync can't sync this iPod nano yet. Rockbox doesn't run on it, and Apple's software only reads a song database signed for that one iPod, which only iTunes or Apple Music can make.".to_string(),
        ),
        Some(Nano5 | Nano6 | Nano7) => (
            SyncKind::Unsupported,
            "eSync can't sync this iPod nano. Rockbox doesn't run on it, and Apple's software only reads a song database signed for that one iPod, which only iTunes or Apple Music can make.".to_string(),
        ),
        Some(Touch | Iphone) => (
            SyncKind::Unsupported,
            "An iPod touch or iPhone doesn't show up as a drive, so eSync can't put music on it.".to_string(),
        ),
        None if rockbox => (SyncKind::Rockbox, "Rockbox is on this iPod, so eSync syncs your whole library, playlists, ratings and play counts.".to_string()),
        None => (
            SyncKind::Unsupported,
            "eSync couldn't tell which iPod this is (its iPod_Control\\Device\\SysInfo file is missing). If it's an iPod that can run Rockbox, install Rockbox and plug it in again.".to_string(),
        ),
        Some(_) => (SyncKind::Unsupported, "eSync can't sync this iPod.".to_string()),
    };
    let name = family.map(|f| f.name().to_string()).unwrap_or_else(|| if rockbox { "Rockbox iPod".into() } else { "iPod".into() });
    Identity { family, name, capacity_gb, model_number, sync, note }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ipod(files: &[(&str, &str)]) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("iPod_Control/Device")).unwrap();
        std::fs::create_dir_all(d.path().join("iPod_Control/iTunes")).unwrap();
        for (p, t) in files {
            let p = d.path().join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        }
        d
    }

    #[test]
    fn classic_by_model_number_needs_rockbox() {
        let d = ipod(&[("iPod_Control/Device/SysInfo", "boardHwName: iPod\nModelNumStr: xB147\n")]);
        let id = identify(d.path());
        assert_eq!(id.family, Some(Classic6));
        assert_eq!(id.capacity_gb, 80.0);
        assert_eq!(id.model_number.as_deref(), Some("MB147"));
        assert_eq!(id.sync, SyncKind::NeedsRockbox);
        assert!(id.note.contains("custom Rockbox"));
    }

    #[test]
    fn classic_by_serial_in_sysinfo_extended() {
        let d = ipod(&[("iPod_Control/Device/SysInfoExtended", "<plist><dict><key>SerialNumber</key><string>8K7123ABC9ZU</string></dict></plist>")]);
        let id = identify(d.path());
        assert_eq!(id.family, Some(Classic7));
        assert_eq!(id.capacity_gb, 160.0);
    }

    #[test]
    fn rockbox_ipod_syncs_fully() {
        let d = ipod(&[(".rockbox/rockbox-info.txt", "Target: ipodvideo\nVersion: 4.0\n"), ("iPod_Control/Device/SysInfo", "ModelNumStr: xA448\n")]);
        let id = identify(d.path());
        assert_eq!(id.family, Some(Video55));
        assert_eq!(id.sync, SyncKind::Rockbox);
    }

    #[test]
    fn shuffles_and_nanos() {
        let s = identify(ipod(&[("iPod_Control/Device/SysInfo", "ModelNumStr: xC584\n")]).path());
        assert_eq!((s.family, s.sync), (Some(Shuffle4), SyncKind::Shuffle));
        let s = identify(ipod(&[("iPod_Control/iTunes/iTunesSD", "x")]).path());
        assert_eq!(s.sync, SyncKind::Shuffle);
        let n = identify(ipod(&[("iPod_Control/Device/SysInfo", "ModelNumStr: xA978\n")]).path());
        assert_eq!((n.family, n.sync), (Some(Nano3), SyncKind::Unsupported));
        let n = identify(ipod(&[("iPod_Control/Device/SysInfo", "ModelNumStr: xA426\n")]).path());
        assert_eq!((n.family, n.sync), (Some(Nano2), SyncKind::NeedsRockbox));
        let u = identify(ipod(&[]).path());
        assert_eq!(u.sync, SyncKind::Unsupported);
    }
}
