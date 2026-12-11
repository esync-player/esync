//! Build a sync plan (the dry-run preview) without touching any files.
//!
//! The comparison uses size and modified time, with FAT's 2-second and
//! time-zone slack. Files whose content is unclear are not hashed here; the
//! executor verifies every copy it makes.

use crate::fatname::{fat_key, loose_key, path_len_ok, FAT32_MAX_FILE};
use crate::manifest::Mapping;
use crate::pathmap::PathMap;
use crate::scan::{mtime_matches, FileEntry};
use crate::transcode::Profile;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    /// New file on the device.
    Copy {
        src: String,
        dst: String,
        size: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        encode: Option<Profile>,
    },
    /// Source changed (or the device copy was modified); overwrite it.
    /// The new copy is written under a temp name and renamed into place, so
    /// the old one stays until the new one is complete.
    Replace {
        src: String,
        dst: String,
        size: u64,
        reason: ReplaceReason,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        encode: Option<Profile>,
        /// Size of the device file this frees once the new copy is in place.
        #[serde(default)]
        old_size: u64,
        /// A format change with a new extension (`.flac` -> `.mp3`): the old
        /// device file, removed only after the new one is safely written.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        replaces: Option<String>,
    },
    /// Source was moved or renamed in the library; move the device copy too.
    Move {
        src: String,
        from: String,
        to: String,
        /// How the device copy was made ("copy" or a transcode profile).
        #[serde(default = "copy_variant")]
        variant: String,
    },
    /// A device file already matches this source (e.g. copied by hand
    /// before using the app); record it without copying.
    Adopt { src: String, dst: String },
    /// Source was deleted from the library; delete the device copy.
    Delete { src: String, dst: String, size: u64 },
}

fn copy_variant() -> String {
    "copy".into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplaceReason {
    SourceChanged,
    DeviceChanged,
    /// The transcoding profile for this file changed.
    FormatChanged,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Warning {
    /// Larger than FAT32's 4 GB file limit; skipped.
    TooLarge { src: String, size: u64 },
    /// Device path longer than Rockbox's MAX_PATH; skipped.
    PathTooLong { src: String, dst: String },
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub actions: Vec<Action>,
    pub warnings: Vec<Warning>,
    /// Files under the device music folder the app doesn't manage. They are
    /// left alone and listed so the person can decide.
    pub unmanaged: Vec<String>,
    pub bytes_to_write: u64,
    pub bytes_to_free: u64,
    /// Files already in sync.
    pub unchanged: usize,
    /// The most extra space the sync needs at any moment, running the
    /// actions in order (each new copy exists next to the file it replaces
    /// until it's complete). Includes FAT cluster slack.
    #[serde(default)]
    pub peak_bytes: u64,
    /// Set when the plan deletes an unusual number of device files (see
    /// [`needs_delete_confirmation`]). The sync only runs once the person
    /// confirms this exact number.
    #[serde(default)]
    pub confirm_deletes: Option<usize>,
}

/// Where and when a plan was made. `run_sync` compares this with the
/// device it's about to change, so a preview of one iPod is never run on
/// another, or after the iPod has been synced since.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanStamp {
    /// The `.rockbox/rbsync-id` of the previewed iPod.
    pub device_id: String,
    /// [`crate::manifest::Manifest::fingerprint`] when the plan was made.
    pub manifest: String,
    /// Seconds since the Unix epoch.
    pub created_at: i64,
}

/// A preview older than this has to be redone before syncing.
pub const PLAN_MAX_AGE_SECS: i64 = 30 * 60;

impl PlanStamp {
    /// Check a stored plan's stamp against the device as it is now.
    pub fn check(&self, now: &PlanStamp) -> std::result::Result<(), String> {
        if self.device_id != now.device_id {
            return Err("Things changed since the preview: a different iPod is connected. Preview again before syncing.".into());
        }
        if self.manifest != now.manifest {
            return Err("Things changed since the preview: this iPod has been synced since. Preview again before syncing.".into());
        }
        let age = now.created_at - self.created_at;
        if !(0..=PLAN_MAX_AGE_SECS).contains(&age) {
            return Err("Things changed since the preview: it's more than 30 minutes old. Preview again before syncing.".into());
        }
        Ok(())
    }
}

/// Deleting more than this many device files needs an explicit confirmation.
pub const DELETE_CONFIRM_FILES: usize = 200;
/// ...or more than this share of the synced tracks (1 in 20 = 5%).
pub const DELETE_CONFIRM_FRACTION: usize = 20;

/// A deletion circuit breaker: a scan that silently missed part of the
/// library, or a library drive that wasn't fully there, shows up as a burst
/// of deletes. Ask before deleting more than 200 files or 5% of the tracks.
pub fn needs_delete_confirmation(deletes: usize, mapped: usize) -> bool {
    deletes > DELETE_CONFIRM_FILES || deletes * DELETE_CONFIRM_FRACTION > mapped
}

/// Space a file takes beyond its size, at most: one cluster (FAT32 uses up
/// to 64 KB clusters on large drives).
const CLUSTER_SLACK: u64 = 64 * 1024;

impl Plan {
    /// Net change in used space on the device.
    pub fn net_bytes(&self) -> i64 {
        self.bytes_to_write as i64 - self.bytes_to_free as i64
    }

    pub fn summary(&self) -> PlanSummary {
        let mut s = PlanSummary::default();
        for a in &self.actions {
            match a {
                Action::Copy { .. } => s.copy += 1,
                Action::Replace { .. } => s.replace += 1,
                Action::Move { .. } => s.moves += 1,
                Action::Adopt { .. } => s.adopt += 1,
                Action::Delete { .. } => s.delete += 1,
            }
        }
        s.unchanged = self.unchanged;
        s.warnings = self.warnings.len();
        s.unmanaged = self.unmanaged.len();
        s
    }
}

/// Execution order: record adoptions, free space (deletes), rename (moves),
/// then write. Writing last means a nearly full iPod frees space before it
/// needs it, instead of filling up and never reaching the deletes.
fn phase(a: &Action) -> u8 {
    match a {
        Action::Adopt { .. } => 0,
        Action::Delete { .. } => 1,
        Action::Move { .. } => 2,
        Action::Replace { .. } => 3,
        Action::Copy { .. } => 4,
    }
}

/// Keep the plan's adopts, deletes and moves, but only as many copies and
/// replacements as fit in `max_bytes` (at least one), so a big sync can run
/// in smaller batches; the rest shows up in the next preview. Returns how
/// many copies/replacements were held back.
pub fn limit_writes(plan: &mut Plan, max_bytes: u64) -> usize {
    let mut used = 0u64;
    let mut held = 0;
    let mut written = 0;
    plan.actions.retain(|a| {
        let size = match a {
            Action::Copy { size, .. } | Action::Replace { size, .. } => *size,
            _ => return true,
        };
        if written > 0 && used + size > max_bytes {
            held += 1;
            return false;
        }
        used += size;
        written += 1;
        true
    });
    if held > 0 {
        plan.bytes_to_write = used;
        plan.bytes_to_free = plan.actions.iter().map(|a| match a {
            Action::Delete { size, .. } => *size,
            Action::Replace { old_size, .. } => *old_size,
            _ => 0,
        }).sum();
        plan.peak_bytes = peak_bytes(&plan.actions);
    }
    held
}

/// The most extra space needed at any point when running `actions` in order.
pub fn peak_bytes(actions: &[Action]) -> u64 {
    let mut cur: i64 = 0;
    let mut peak: i64 = 0;
    for a in actions {
        match a {
            Action::Delete { size, .. } => cur -= *size as i64,
            Action::Replace { size, old_size, .. } => {
                // The new copy is complete before the old one goes.
                peak = peak.max(cur + (*size + CLUSTER_SLACK) as i64);
                cur += *size as i64 - *old_size as i64;
            }
            Action::Copy { size, .. } => {
                cur += (*size + CLUSTER_SLACK) as i64;
                peak = peak.max(cur);
            }
            Action::Move { .. } | Action::Adopt { .. } => {}
        }
    }
    peak.max(0) as u64
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanSummary {
    pub copy: usize,
    pub replace: usize,
    pub moves: usize,
    pub adopt: usize,
    pub delete: usize,
    pub unchanged: usize,
    pub warnings: usize,
    pub unmanaged: usize,
}

#[derive(Debug, Clone, Default)]
pub struct PlanOptions {
    /// Delete device copies of files removed from the library.
    pub delete_removed: bool,
    /// Library files to sync (after include/exclude rules). `None` = all.
    pub selection: Option<HashSet<String>>,
    /// Library files to transcode, decided by the caller (see
    /// [`crate::transcode::needs_transcode`]). Absent = copy unchanged.
    pub encodes: HashMap<String, Encode>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encode {
    pub profile: Profile,
    /// Estimated output size, for the space preview.
    pub est_size: u64,
}

/// Name stored in the manifest for how a file was produced.
pub fn variant_name(encode: Option<&Encode>) -> String {
    profile_variant(encode.map(|e| e.profile))
}

pub fn profile_variant(profile: Option<Profile>) -> String {
    match profile {
        None => "copy".into(),
        Some(p) => serde_json::to_value(p).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default(),
    }
}

/// `album folder (loose) / track number . extension`, if the file name starts
/// with a track number.
fn track_key(rel: &str) -> Option<String> {
    let loose = loose_key(rel);
    let (dir, name) = loose.rsplit_once('/')?;
    let digits = name.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 || digits > 3 {
        return None;
    }
    let num: u32 = name[..digits].parse().ok()?;
    let ext = name.rsplit_once('.').map(|(_, e)| e).filter(|e| !e.contains(' '))?;
    if name[digits..].trim_start_matches([' ', '_', '.']).len() <= ext.len() + 1 {
        return None; // just `1.flac`
    }
    Some(format!("{dir}/{num}.{ext}"))
}

fn swap_ext(dev_rel: &str, ext: Option<&str>) -> String {
    match (crate::pathmap::split_ext(dev_rel), ext) {
        ((stem, Some(_)), Some(e)) => format!("{stem}.{e}"),
        _ => dev_rel.to_string(),
    }
}

/// `device` paths are device-relative (`Music/...`).
pub fn build(library: &[FileEntry], device: &[FileEntry], mappings: &[Mapping], opts: &PlanOptions) -> Plan {
    let mut plan = Plan::default();
    let mut pm = PathMap::from_mappings(mappings);
    let dev_by_key: HashMap<String, &FileEntry> = device.iter().map(|f| (fat_key(&f.rel), f)).collect();
    // Files copied by another tool may use different character substitutions.
    let mut dev_by_loose: HashMap<String, Vec<&FileEntry>> = HashMap::new();
    for d in device {
        dev_by_loose.entry(loose_key(&d.rel)).or_default().push(d);
    }
    // Last resort: same album folder, track number, extension and exact size
    // (`1 - Artist - Title.flac` vs `01 Title.flac`).
    let mut dev_by_track: HashMap<(String, u64), Vec<&FileEntry>> = HashMap::new();
    for d in device {
        if let Some(k) = track_key(&d.rel) {
            dev_by_track.entry((k, d.size)).or_default().push(d);
        }
    }
    let mapped_keys: HashSet<String> = mappings.iter().map(|m| fat_key(&m.dev_rel)).collect();
    let map_by_src: HashMap<&str, &Mapping> = mappings.iter().map(|m| (m.src_rel.as_str(), m)).collect();

    let wanted: Vec<&FileEntry> = library
        .iter()
        .filter(|f| opts.selection.as_ref().is_none_or(|s| s.contains(&f.rel)))
        .collect();
    let wanted_set: HashSet<&str> = wanted.iter().map(|f| f.rel.as_str()).collect();

    // Mappings whose source is gone or deselected: candidates for moves, else
    // deletes. Indexed by (size, variant) so matching a moved file is a
    // lookup, not a scan of every orphan.
    let mut orphans: HashMap<(u64, String), Vec<&Mapping>> = HashMap::new();
    for m in mappings.iter().filter(|m| !wanted_set.contains(m.src_rel.as_str())) {
        orphans.entry((m.src_size, m.variant.clone())).or_default().push(m);
    }
    let mut claimed_dev: HashSet<String> = HashSet::new();

    for f in &wanted {
        if f.size > FAT32_MAX_FILE {
            plan.warnings.push(Warning::TooLarge { src: f.rel.clone(), size: f.size });
            continue;
        }
        let enc = opts.encodes.get(&f.rel);
        let out_size = enc.map_or(f.size, |e| e.est_size);
        let out_ext = enc.and_then(|e| e.profile.output_ext());
        if let Some(m) = map_by_src.get(f.rel.as_str()) {
            claimed_dev.insert(fat_key(&m.dev_rel));
            let format_changed = m.variant != variant_name(enc);
            let src_changed = f.size != m.src_size || !mtime_matches(f.mtime, m.src_mtime);
            let dev_file = dev_by_key.get(&fat_key(&m.dev_rel));
            // A new profile can change the extension (e.g. .flac -> .mp3):
            // write the new file under its new name, and only then remove the
            // old one, so a failed or cancelled encode never loses the track.
            let want_dst = if format_changed { swap_ext(&m.dev_rel, out_ext.or(crate::pathmap::split_ext(&f.rel).1)) } else { m.dev_rel.clone() };
            if want_dst != m.dev_rel {
                pm.release(&f.rel);
                pm.reserve(&m.dev_rel);
                let dst = alloc_free(&mut pm, &f.rel, out_ext, &dev_by_key, None);
                claimed_dev.insert(fat_key(&dst));
                match dev_file {
                    Some(d) => {
                        plan.bytes_to_write += out_size;
                        plan.bytes_to_free += d.size;
                        plan.actions.push(Action::Replace {
                            src: f.rel.clone(),
                            dst,
                            size: out_size,
                            reason: ReplaceReason::FormatChanged,
                            encode: enc.map(|e| e.profile),
                            old_size: d.size,
                            replaces: Some(m.dev_rel.clone()),
                        });
                    }
                    None => push_copy(&mut plan, f, &dst, enc),
                }
                continue;
            }
            match dev_file {
                // Its iPod copy is gone. If the same song is still on the iPod
                // under another name (e.g. a duplicate was deleted and the
                // original kept), take that over instead of copying again.
                None => {
                    let other = enc
                        .is_none()
                        .then(|| track_key(&m.dev_rel))
                        .flatten()
                        .and_then(|k| dev_by_track.get(&(k, f.size)))
                        .map(|c| {
                            c.iter()
                                .filter(|d| !claimed_dev.contains(&fat_key(&d.rel)) && !mapped_keys.contains(&fat_key(&d.rel)))
                                .collect::<Vec<_>>()
                        })
                        .filter(|c| c.len() == 1)
                        .map(|c| c[0].rel.clone());
                    match other {
                        Some(d) => {
                            pm.release(&f.rel);
                            pm.insert(&f.rel, &d);
                            claimed_dev.insert(fat_key(&d));
                            plan.actions.push(Action::Adopt { src: f.rel.clone(), dst: d });
                        }
                        None => push_copy(&mut plan, f, &m.dev_rel, enc),
                    }
                }
                Some(d) => {
                    let dev_changed = d.size != m.dev_size || !mtime_matches(d.mtime, m.dev_mtime);
                    if src_changed || dev_changed || format_changed {
                        let reason = if format_changed {
                            ReplaceReason::FormatChanged
                        } else if src_changed {
                            ReplaceReason::SourceChanged
                        } else {
                            ReplaceReason::DeviceChanged
                        };
                        plan.bytes_to_write += out_size;
                        plan.bytes_to_free += d.size;
                        plan.actions.push(Action::Replace {
                            src: f.rel.clone(),
                            dst: m.dev_rel.clone(),
                            size: out_size,
                            reason,
                            encode: enc.map(|e| e.profile),
                            old_size: d.size,
                            replaces: None,
                        });
                    } else {
                        plan.unchanged += 1;
                    }
                }
            }
            continue;
        }

        // Moved/renamed in the library: same size and mtime as an orphan.
        let found = orphans.get_mut(&(f.size, variant_name(enc))).and_then(|bucket| {
            let i = bucket.iter().position(|m| mtime_matches(m.src_mtime, f.mtime))?;
            Some(bucket.remove(i))
        });
        if let Some(m) = found {
            pm.release(&m.src_rel);
            // Never move onto a file the app doesn't manage. The orphan's own
            // file is fine (a case-only rename keeps the same FAT name).
            let to = alloc_free(&mut pm, &f.rel, out_ext, &dev_by_key, Some(&m.dev_rel));
            claimed_dev.insert(fat_key(&to));
            claimed_dev.insert(fat_key(&m.dev_rel));
            if dev_by_key.contains_key(&fat_key(&m.dev_rel)) {
                // Case-only renames are moves too; the executor renames via a temp name.
                plan.actions.push(Action::Move { src: f.rel.clone(), from: m.dev_rel.clone(), to, variant: m.variant.clone() });
            } else {
                push_copy(&mut plan, f, &to, enc);
            }
            continue;
        }

        let dst = pm.allocate(&f.rel, out_ext);
        if !path_len_ok(&dst) {
            plan.warnings.push(Warning::PathTooLong { src: f.rel.clone(), dst });
            continue;
        }
        let loose_match = dev_by_loose
            .get(&loose_key(&dst))
            .filter(|_| enc.is_none())
            .and_then(|c| c.iter().find(|d| d.size == f.size && !claimed_dev.contains(&fat_key(&d.rel)) && !mapped_keys.contains(&fat_key(&d.rel))));
        let free = |d: &&&FileEntry| !claimed_dev.contains(&fat_key(&d.rel)) && !mapped_keys.contains(&fat_key(&d.rel));
        let loose_match = loose_match.or_else(|| {
            if enc.is_some() {
                return None;
            }
            let cands: Vec<&&FileEntry> = dev_by_track.get(&(track_key(&dst)?, f.size))?.iter().filter(free).collect();
            // Only when it's unambiguous.
            if cands.len() == 1 { Some(cands[0]) } else { None }
        });
        if !dev_by_key.contains_key(&fat_key(&dst)) {
            if let Some(d) = loose_match {
                pm.release(&f.rel);
                pm.insert(&f.rel, &d.rel);
                claimed_dev.insert(fat_key(&d.rel));
                plan.actions.push(Action::Adopt { src: f.rel.clone(), dst: d.rel.clone() });
                continue;
            }
        }
        match dev_by_key.get(&fat_key(&dst)) {
            // Probably the same song copied by hand; the executor checks the
            // contents before adopting it, and copies alongside if they differ.
            Some(d) if d.size == f.size && enc.is_none() && !claimed_dev.contains(&fat_key(&dst)) => {
                claimed_dev.insert(fat_key(&dst));
                plan.actions.push(Action::Adopt { src: f.rel.clone(), dst })
            }
            // A different file the app doesn't manage: leave it alone and
            // use the next free name (`name (2).flac`).
            Some(_) => {
                pm.release(&f.rel);
                pm.reserve(&dst);
                let dst = alloc_free(&mut pm, &f.rel, out_ext, &dev_by_key, None);
                if !path_len_ok(&dst) {
                    plan.warnings.push(Warning::PathTooLong { src: f.rel.clone(), dst });
                    continue;
                }
                claimed_dev.insert(fat_key(&dst));
                push_copy(&mut plan, f, &dst, enc);
            }
            None => {
                claimed_dev.insert(fat_key(&dst));
                push_copy(&mut plan, f, &dst, enc);
            }
        }
    }

    let mut orphans: Vec<&Mapping> = orphans.into_values().flatten().collect();
    orphans.sort_by(|a, b| a.src_rel.cmp(&b.src_rel)); // deterministic order
    for m in orphans {
        if let Some(d) = dev_by_key.get(&fat_key(&m.dev_rel)) {
            claimed_dev.insert(fat_key(&m.dev_rel));
            if opts.delete_removed {
                plan.bytes_to_free += d.size;
                plan.actions.push(Action::Delete { src: m.src_rel.clone(), dst: m.dev_rel.clone(), size: d.size });
            }
        }
    }

    plan.unmanaged = device.iter().filter(|d| !claimed_dev.contains(&fat_key(&d.rel))).map(|d| d.rel.clone()).collect();
    plan.actions.sort_by_key(phase); // stable: keeps library order within a phase
    plan.peak_bytes = peak_bytes(&plan.actions);
    let deletes = plan.actions.iter().filter(|a| matches!(a, Action::Delete { .. })).count();
    if needs_delete_confirmation(deletes, mappings.len()) {
        plan.confirm_deletes = Some(deletes);
    }
    plan
}

/// Allocate a device path for `src_rel` that no file on the device already
/// uses, other than `own` (the file being moved). Names taken by unmanaged
/// files are skipped, never overwritten.
fn alloc_free(pm: &mut PathMap, src_rel: &str, ext: Option<&str>, dev_by_key: &HashMap<String, &FileEntry>, own: Option<&str>) -> String {
    let own = own.map(fat_key);
    loop {
        let dst = pm.allocate(src_rel, ext);
        let key = fat_key(&dst);
        if !dev_by_key.contains_key(&key) || own.as_deref() == Some(key.as_str()) {
            return dst;
        }
        pm.release(src_rel);
        pm.reserve(&dst);
    }
}

fn push_copy(plan: &mut Plan, f: &FileEntry, dst: &str, enc: Option<&Encode>) {
    let size = enc.map_or(f.size, |e| e.est_size);
    plan.bytes_to_write += size;
    plan.actions.push(Action::Copy { src: f.rel.clone(), dst: dst.to_string(), size, encode: enc.map(|e| e.profile) });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fe(rel: &str, size: u64, mtime: i64) -> FileEntry {
        FileEntry { rel: rel.into(), size, mtime }
    }
    fn map(src: &str, dev: &str, size: u64, mtime: i64) -> Mapping {
        Mapping { src_rel: src.into(), dev_rel: dev.into(), src_size: size, src_mtime: mtime, dev_size: size, dev_mtime: mtime, hash: None, variant: "copy".into() }
    }
    fn opts() -> PlanOptions {
        PlanOptions { delete_removed: true, ..Default::default() }
    }

    #[test]
    fn first_sync_copies_and_adopts() {
        let lib = [fe("A/1.flac", 10, 100), fe("A/2.flac", 20, 100)];
        let dev = [fe("Music/A/2.flac", 20, 999), fe("Music/Other.mp3", 5, 1)];
        let p = build(&lib, &dev, &[], &opts());
        assert_eq!(
            p.actions,
            vec![
                Action::Adopt { src: "A/2.flac".into(), dst: "Music/A/2.flac".into() },
                Action::Copy { src: "A/1.flac".into(), dst: "Music/A/1.flac".into(), size: 10, encode: None },
            ]
        );
        assert_eq!(p.unmanaged, vec!["Music/Other.mp3".to_string()]);
        assert_eq!(p.bytes_to_write, 10);
    }

    #[test]
    fn unchanged_within_fat_tolerance() {
        let lib = [fe("A/1.flac", 10, 101)];
        let dev = [fe("Music/A/1.flac", 10, 100)];
        let p = build(&lib, &dev, &[map("A/1.flac", "Music/A/1.flac", 10, 100)], &opts());
        assert!(p.actions.is_empty());
        assert_eq!(p.unchanged, 1);
    }

    #[test]
    fn detects_changes_moves_and_deletes() {
        let lib = [fe("A/1.flac", 11, 200), fe("B/renamed.flac", 30, 300)];
        let dev = [fe("Music/A/1.flac", 10, 100), fe("Music/B/old.flac", 30, 300), fe("Music/C/gone.flac", 5, 5)];
        let ms = [
            map("A/1.flac", "Music/A/1.flac", 10, 100),
            map("B/old.flac", "Music/B/old.flac", 30, 300),
            map("C/gone.flac", "Music/C/gone.flac", 5, 5),
        ];
        let p = build(&lib, &dev, &ms, &opts());
        assert_eq!(p.summary().replace, 1);
        // Case-only rename keeps the same name rather than adding " (2)".
        let p2 = build(&[fe("b/old.flac", 30, 300)], &dev[1..2], &ms[1..2], &opts());
        assert_eq!(
            p2.actions,
            vec![Action::Move { src: "b/old.flac".into(), from: "Music/B/old.flac".into(), to: "Music/b/old.flac".into(), variant: "copy".into() }]
        );
        assert!(p.actions.contains(&Action::Move {
            src: "B/renamed.flac".into(),
            from: "Music/B/old.flac".into(),
            to: "Music/B/renamed.flac".into(), variant: "copy".into()
        }));
        assert!(p.actions.contains(&Action::Delete { src: "C/gone.flac".into(), dst: "Music/C/gone.flac".into(), size: 5 }));
        assert!(p.unmanaged.is_empty());
    }

    #[test]
    fn adopts_files_copied_by_another_tool() {
        let lib = [fe("KMFDM/Nihil: Ripped/7 - Disobedience.flac", 40, 1)];
        let dev = [fe("Music/KMFDM/Nihil_ Ripped/7 - Disobedience.flac", 40, 9)];
        let p = build(&lib, &dev, &[], &opts());
        assert_eq!(
            p.actions,
            vec![Action::Adopt { src: lib[0].rel.clone(), dst: dev[0].rel.clone() }]
        );
        assert!(p.unmanaged.is_empty());
    }

    #[test]
    fn adopts_by_album_track_number_and_size() {
        let lib = [
            fe("Grimes/Art Angels/01 laughing and not being normal.flac", 40, 1),
            fe("Grimes/Art Angels/02 California.flac", 50, 1),
            fe("Grimes/Art Angels/03 Scream.flac", 60, 1),
        ];
        let dev = [
            fe("Music/Grimes/Art Angels/1 - Grimes - laughing and not being normal.flac", 40, 9),
            fe("Music/Grimes/Art Angels/2 - Grimes with X - California.flac", 50, 9),
            // Different size: a different file, not adopted.
            fe("Music/Grimes/Art Angels/3 - Grimes - Scream.flac", 61, 9),
        ];
        let p = build(&lib, &dev, &[], &opts());
        assert!(p.actions.contains(&Action::Adopt { src: lib[0].rel.clone(), dst: dev[0].rel.clone() }));
        assert!(p.actions.contains(&Action::Adopt { src: lib[1].rel.clone(), dst: dev[1].rel.clone() }));
        assert!(!p.actions.iter().any(|a| matches!(a, Action::Adopt { src, .. } if src == &lib[2].rel)));
    }

    #[test]
    fn readopts_original_when_its_duplicate_is_deleted() {
        let lib = [fe("Band/Album/02 Song.flac", 40, 5)];
        // The "(2)" copy was recorded, then deleted; the original remains.
        let ms = [map("Band/Album/02 Song.flac", "Music/Band/Album/2 - Song (2).flac", 40, 5)];
        let dev = [fe("Music/Band/Album/2 - Song.flac", 40, 1)];
        let p = build(&lib, &dev, &ms, &opts());
        assert_eq!(p.actions, vec![Action::Adopt { src: lib[0].rel.clone(), dst: dev[0].rel.clone() }]);
    }

    #[test]
    fn retagged_and_renamed_song_is_updated_in_place() {
        // The album fixer wrote a track number (new size and time), renamed
        // the file, and the sync record followed it.
        let lib = [fe("Band/Album/03 - Song.flac", 41, 9)];
        let ms = [map("Band/Album/03 - Song.flac", "Music/Band/Album/1 - Song.flac", 40, 5)];
        let dev = [fe("Music/Band/Album/1 - Song.flac", 40, 5)];
        let p = build(&lib, &dev, &ms, &PlanOptions { delete_removed: true, ..Default::default() });
        assert_eq!(p.actions.len(), 1);
        assert!(matches!(&p.actions[0], Action::Replace { dst, reason: ReplaceReason::SourceChanged, .. } if dst == "Music/Band/Album/1 - Song.flac"));
    }

    #[test]
    fn limit_writes_keeps_deletes_and_batches_copies() {
        let lib = [fe("A/1.flac", 40, 1), fe("A/2.flac", 40, 1), fe("A/3.flac", 40, 1)];
        let mut p = build(&lib, &[], &[], &opts());
        assert_eq!(limit_writes(&mut p, 90), 1);
        assert_eq!(p.actions.len(), 2);
        assert_eq!(p.bytes_to_write, 80);
        // Always at least one, even if it's bigger than the batch.
        let mut p = build(&lib, &[], &[], &opts());
        assert_eq!(limit_writes(&mut p, 1), 2);
        assert_eq!(p.actions.len(), 1);
    }

    #[test]
    fn transcode_profile_changes() {
        let lib = [fe("A/1.flac", 100, 1)];
        let dev = [fe("Music/A/1.flac", 100, 1)];
        let ms = [map("A/1.flac", "Music/A/1.flac", 100, 1)];
        // Turning on CD-quality FLAC re-encodes in place (same extension).
        let mut o = opts();
        o.encodes.insert("A/1.flac".into(), Encode { profile: Profile::FlacCd, est_size: 40 });
        let p = build(&lib, &dev, &ms, &o);
        assert_eq!(
            p.actions,
            vec![Action::Replace {
                src: "A/1.flac".into(),
                dst: "Music/A/1.flac".into(),
                size: 40,
                reason: ReplaceReason::FormatChanged,
                encode: Some(Profile::FlacCd),
                old_size: 100,
                replaces: None
            }]
        );
        // Switching to MP3 writes the new file first and removes the old
        // one only afterwards, as a single action.
        o.encodes.insert("A/1.flac".into(), Encode { profile: Profile::Mp3, est_size: 8 });
        let p = build(&lib, &dev, &ms, &o);
        assert_eq!(
            p.actions,
            vec![Action::Replace {
                src: "A/1.flac".into(),
                dst: "Music/A/1.mp3".into(),
                size: 8,
                reason: ReplaceReason::FormatChanged,
                encode: Some(Profile::Mp3),
                old_size: 100,
                replaces: Some("Music/A/1.flac".into()),
            }]
        );
        assert_eq!(p.net_bytes(), 8 - 100);
        // An unrelated "1.mp3" already on the iPod is not overwritten.
        let dev2 = [fe("Music/A/1.flac", 100, 1), fe("Music/A/1.mp3", 3, 1)];
        let p = build(&lib, &dev2, &ms, &o);
        assert!(matches!(&p.actions[..], [Action::Replace { dst, .. }] if dst == "Music/A/1 (2).mp3"), "{:?}", p.actions);
        assert_eq!(p.unmanaged, vec!["Music/A/1.mp3".to_string()]);
    }

    #[test]
    fn never_overwrites_unmanaged_files() {
        // Same name, different size: a different file. Copy alongside it.
        let lib = [fe("A/1.flac", 10, 1)];
        let dev = [fe("Music/A/1.flac", 99, 1), fe("Music/A/1 (2).flac", 7, 1)];
        let p = build(&lib, &dev, &[], &opts());
        assert_eq!(p.actions, vec![Action::Copy { src: "A/1.flac".into(), dst: "Music/A/1 (3).flac".into(), size: 10, encode: None }]);
        assert_eq!(p.unmanaged.len(), 2);
        // Moves don't land on unmanaged files either.
        let lib = [fe("B/new.flac", 30, 300)];
        let dev = [fe("Music/B/old.flac", 30, 300), fe("Music/B/new.flac", 5, 5)];
        let p = build(&lib, &dev, &[map("B/old.flac", "Music/B/old.flac", 30, 300)], &opts());
        assert_eq!(p.actions, vec![Action::Move { src: "B/new.flac".into(), from: "Music/B/old.flac".into(), to: "Music/B/new (2).flac".into(), variant: "copy".into() }]);
        assert_eq!(p.unmanaged, vec!["Music/B/new.flac".to_string()]);
    }

    #[test]
    fn frees_space_before_writing() {
        // Library order would be: update a, copy b, remove c.
        let lib = [fe("a.flac", 50, 2), fe("b.flac", 30, 1)];
        let dev = [fe("Music/a.flac", 40, 1), fe("Music/c.flac", 100, 1)];
        let ms = [map("a.flac", "Music/a.flac", 40, 1), map("c.flac", "Music/c.flac", 100, 1)];
        let p = build(&lib, &dev, &ms, &PlanOptions { delete_removed: true, ..Default::default() });
        let kinds: Vec<u8> = p.actions.iter().map(phase).collect();
        assert_eq!(kinds, [1, 3, 4], "{:?}", p.actions);
        // Delete 100 first, then a's new copy sits next to its old one.
        assert_eq!(p.net_bytes(), 50 + 30 - 40 - 100);
        assert_eq!(p.peak_bytes, 50 + CLUSTER_SLACK - 100);
        // Without the delete, the peak is the replace's new copy sitting next
        // to the old one (b fits in the space the replace then frees).
        let p = build(&lib, &dev[..1], &ms[..1], &opts());
        assert_eq!(p.peak_bytes, 50 + CLUSTER_SLACK);
        assert!(p.peak_bytes as i64 > p.net_bytes());
    }

    #[test]
    fn mass_delete_needs_confirmation() {
        // 1000 synced tracks; a library folder of 60 goes missing (6%).
        let ms: Vec<Mapping> = (0..1000).map(|i| map(&format!("A{}/{i}.flac", i / 60), &format!("Music/A{}/{i}.flac", i / 60), 1, 1)).collect();
        let dev: Vec<FileEntry> = ms.iter().map(|m| fe(&m.dev_rel, 1, 1)).collect();
        let lib: Vec<FileEntry> = ms.iter().skip(60).map(|m| fe(&m.src_rel, 1, 1)).collect();
        let p = build(&lib, &dev, &ms, &opts());
        assert_eq!(p.summary().delete, 60);
        assert_eq!(p.confirm_deletes, Some(60));
        // A handful of deletes goes ahead without asking.
        let lib: Vec<FileEntry> = ms.iter().skip(10).map(|m| fe(&m.src_rel, 1, 1)).collect();
        let p = build(&lib, &dev, &ms, &opts());
        assert_eq!((p.summary().delete, p.confirm_deletes), (10, None));
        // More than 200 always asks, however big the library.
        assert!(needs_delete_confirmation(201, 1_000_000));
        assert!(!needs_delete_confirmation(200, 1_000_000));
    }

    #[test]
    fn stale_plans_are_refused() {
        let stamp = PlanStamp { device_id: "a".into(), manifest: "m1".into(), created_at: 1000 };
        assert!(stamp.check(&PlanStamp { created_at: 1000 + 60, ..stamp.clone() }).is_ok());
        assert!(stamp.check(&PlanStamp { device_id: "b".into(), ..stamp.clone() }).unwrap_err().contains("different iPod"));
        assert!(stamp.check(&PlanStamp { manifest: "m2".into(), ..stamp.clone() }).unwrap_err().contains("synced since"));
        assert!(stamp.check(&PlanStamp { created_at: 1000 + PLAN_MAX_AGE_SECS + 1, ..stamp.clone() }).unwrap_err().contains("30 minutes"));
    }

    #[test]
    fn warns_on_huge_files() {
        let lib = [fe("big.flac", FAT32_MAX_FILE + 1, 0)];
        let p = build(&lib, &[], &[], &opts());
        assert!(p.actions.is_empty());
        assert_eq!(p.warnings.len(), 1);
    }
}
