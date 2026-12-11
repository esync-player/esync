//! FAT32-safe file naming.
//!
//! FAT32 (and Windows) forbid `< > : " / \ | ? *` and control characters,
//! reject trailing dots/spaces, reserve DOS device names, cap a name at 255
//! UTF-16 code units and compare names case-insensitively. Rockbox further
//! caps full paths at `MAX_PATH` (260 bytes).

use unicode_normalization::UnicodeNormalization;

/// Rockbox's MAX_PATH, in bytes, including the leading slash.
pub const ROCKBOX_MAX_PATH: usize = 260;
/// FAT32 long file name limit, in UTF-16 code units.
pub const FAT_MAX_NAME: usize = 255;
/// Largest file FAT32 can store.
pub const FAT32_MAX_FILE: u64 = 4 * 1024 * 1024 * 1024 - 1;

const RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

fn is_illegal(c: char) -> bool {
    matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || (c as u32) < 0x20 || c == '\u{7f}'
}

/// Make one path component safe for FAT32. Never returns an empty string.
pub fn sanitize_component(name: &str) -> String {
    let normalized: String = name.nfc().collect();
    let mut out: String = normalized
        .chars()
        // Every illegal character becomes `_`, matching what's already on
        // the iPod from earlier tools (e.g. "Nihil_ Ripped").
        .map(|c| if is_illegal(c) { '_' } else { c })
        .collect();

    // Trailing dots and spaces are silently stripped by Windows, which breaks
    // round-tripping; leading spaces are legal but confusing, so trim both.
    let trimmed = out.trim_end_matches(['.', ' ']).trim_start_matches(' ');
    out = trimmed.to_string();
    if out.is_empty() {
        out.push('_');
    }

    let stem = out.split('.').next().unwrap_or("").to_ascii_uppercase();
    if RESERVED.contains(&stem.as_str()) {
        out.insert(0, '_');
    }

    truncate_utf16(&out, FAT_MAX_NAME)
}

/// Truncate to `max` UTF-16 units, keeping the extension intact.
fn truncate_utf16(name: &str, max: usize) -> String {
    if name.encode_utf16().count() <= max {
        return name.to_string();
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 && name.len() - i <= 10 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    let budget = max - ext.encode_utf16().count();
    let mut used = 0;
    let mut kept = String::new();
    for c in stem.chars() {
        let w = c.len_utf16();
        if used + w > budget {
            break;
        }
        used += w;
        kept.push(c);
    }
    let kept = kept.trim_end_matches(['.', ' ']).to_string();
    format!("{kept}{ext}")
}

/// Sanitize every component of a `/`-separated relative path.
pub fn sanitize_rel_path(rel: &str) -> String {
    rel.split(['/', '\\'])
        .filter(|c| !c.is_empty())
        .map(sanitize_component)
        .collect::<Vec<_>>()
        .join("/")
}

/// Key used to detect collisions on a case-insensitive filesystem.
pub fn fat_key(rel: &str) -> String {
    rel.nfc().collect::<String>().to_lowercase()
}

/// A looser key that treats every character FAT can't store, plus `_`, `-`
/// and `'`, as the same. Used to recognise files another tool already copied
/// with different substitutions (e.g. `AC_DC` vs `AC-DC`).
///
/// The file name's leading track number is also normalised, so
/// `01 Title.flac`, `1 - Title.flac` and `1. Title.flac` match.
pub fn loose_key(rel: &str) -> String {
    let parts: Vec<String> = fat_key(rel)
        .split('/')
        .map(|c| {
            c.trim_end_matches(['.', ' '])
                .chars()
                .map(|ch| if is_illegal(ch) || matches!(ch, '_' | '-' | '\'') { '_' } else { ch })
                .collect::<String>()
        })
        .collect();
    let n = parts.len();
    parts
        .into_iter()
        .enumerate()
        .map(|(i, c)| if i + 1 == n { strip_track_number(&c) } else { c })
        .collect::<Vec<_>>()
        .join("/")
}

/// `01 title` / `1 _ title` / `1. title` → `1 title` (input already loosened).
fn strip_track_number(name: &str) -> String {
    let digits = name.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 || digits > 3 {
        return name.to_string();
    }
    let after = &name[digits..];
    let rest = after.trim_start_matches([' ', '_', '.']);
    if rest.len() == after.len() || rest.is_empty() || (after.starts_with('.') && !after[1..].contains('.')) {
        // No separator after the number, or nothing but an extension left.
        return name.to_string();
    }
    let num: u32 = name[..digits].parse().unwrap_or(0);
    format!("{num} {rest}")
}

/// Whether a device-relative path fits Rockbox's MAX_PATH (with leading `/`).
pub fn path_len_ok(dev_rel: &str) -> bool {
    dev_rel.len() + 1 < ROCKBOX_MAX_PATH
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_illegal_chars() {
        assert_eq!(sanitize_component("AC/DC: Live?"), "AC_DC_ Live_");
        assert_eq!(sanitize_component("Say \"Hi\" *now*"), "Say _Hi_ _now_");
    }

    #[test]
    fn trims_trailing_dots_and_spaces() {
        assert_eq!(sanitize_component("Hello... "), "Hello");
        assert_eq!(sanitize_component("..."), "_");
    }

    #[test]
    fn reserved_names() {
        assert_eq!(sanitize_component("CON"), "_CON");
        assert_eq!(sanitize_component("aux.flac"), "_aux.flac");
        assert_eq!(sanitize_component("Console"), "Console");
    }

    #[test]
    fn normalizes_unicode() {
        // "é" as e + combining acute becomes the precomposed form.
        assert_eq!(sanitize_component("Beyonce\u{301}"), "Beyoncé");
    }

    #[test]
    fn truncates_keeping_extension() {
        let long = format!("{}.flac", "a".repeat(300));
        let out = sanitize_component(&long);
        assert_eq!(out.encode_utf16().count(), 255);
        assert!(out.ends_with(".flac"));
    }

    #[test]
    fn loose_keys_ignore_track_number_style() {
        let k = loose_key("Music/1000 Homo DJs/Supernaut/01 Supernaut.flac");
        assert_eq!(k, loose_key("Music/1000 Homo DJs/Supernaut/1 - Supernaut.flac"));
        assert_eq!(k, loose_key("Music/1000 Homo DJs/Supernaut/1. Supernaut.flac"));
        assert_ne!(k, loose_key("Music/1000 Homo DJs/Supernaut/02 Supernaut.flac"));
        assert_eq!(loose_key("Music/a/99 Luftballons.mp3"), loose_key("Music/a/99 Luftballons.mp3"));
        assert_eq!(loose_key("Music/a/2.mp3"), "music/a/2.mp3");
    }

    #[test]
    fn loose_keys_match_other_tools() {
        assert_eq!(loose_key("Music/AC-DC/Live_ \"X\".flac"), loose_key("Music/ac_dc/Live_ 'X'.flac"));
        assert_eq!(loose_key(&format!("Music/{}", sanitize_rel_path("KMFDM/Nihil: Ripped/a.flac"))), loose_key("Music/KMFDM/Nihil_ Ripped/a.flac"));
    }

    #[test]
    fn rel_path() {
        assert_eq!(sanitize_rel_path("A:B\\C?/d.flac"), "A_B/C_/d.flac");
    }
}
