//! Three-way playlist merge.
//!
//! Each playlist is compared with the snapshot taken at the last successful
//! sync (the "base"). Changes made on either side since then are applied to
//! the other side. Tracks are identified by an opaque key (the library-relative
//! path of the source file).
//!
//! Rules:
//! * Added on either side → present in the result.
//! * Removed on the PC → removed from the device. Removed on the device →
//!   restored from the PC by default (the PC is the source of truth); this is
//!   configurable through [`MergePolicy`].
//! * Removed on one side but added again on the other (its count grew there,
//!   e.g. liked again on the iPod) → kept. Re-adding beats removing.
//! * Order follows the PC playlist; new device tracks are appended in the
//!   order they were added on the device.
//! * The result has no duplicates.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct MergePolicy {
    /// Removing a track on the device removes it from the PC playlist.
    pub device_removals_apply_to_pc: bool,
    /// Removing a track on the PC removes it from the device playlist.
    pub pc_removals_apply_to_device: bool,
    /// One way only: the device's playlist becomes a copy of the PC's and
    /// nothing on the device changes the PC (for an iPod that belongs to
    /// someone else).
    #[serde(default)]
    pub pc_only: bool,
}

impl Default for MergePolicy {
    fn default() -> Self {
        // The PC is the source of truth: removals made on the PC reach the
        // iPod, but removing a track on the iPod never deletes it on the PC
        // (it comes back on the next sync).
        Self { device_removals_apply_to_pc: false, pc_removals_apply_to_device: true, pc_only: false }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct MergeResult {
    pub merged: Vec<String>,
    pub added_to_pc: Vec<String>,
    pub removed_from_pc: Vec<String>,
    pub added_to_device: Vec<String>,
    pub removed_from_device: Vec<String>,
}

impl MergeResult {
    pub fn pc_changed(&self) -> bool {
        !self.added_to_pc.is_empty() || !self.removed_from_pc.is_empty()
    }
    pub fn device_changed(&self) -> bool {
        !self.added_to_device.is_empty() || !self.removed_from_device.is_empty()
    }
}

fn counts(list: &[String]) -> HashMap<&str, usize> {
    let mut m = HashMap::new();
    for k in list {
        *m.entry(k.as_str()).or_insert(0) += 1;
    }
    m
}

/// Merge `pc` and `device` against `base`. With no base (first sync) the
/// result is the union of both sides and nothing is removed.
pub fn merge(base: Option<&[String]>, pc: &[String], device: &[String], policy: MergePolicy) -> MergeResult {
    if policy.pc_only {
        let mut seen = HashSet::new();
        let merged: Vec<String> = pc.iter().filter(|k| seen.insert(k.as_str())).cloned().collect();
        let set_m: HashSet<&str> = merged.iter().map(String::as_str).collect();
        let set_d: HashSet<&str> = device.iter().map(String::as_str).collect();
        let mut gone = HashSet::new();
        return MergeResult {
            added_to_pc: Vec::new(),
            removed_from_pc: Vec::new(),
            added_to_device: merged.iter().filter(|k| !set_d.contains(k.as_str())).cloned().collect(),
            removed_from_device: device.iter().filter(|k| !set_m.contains(k.as_str()) && gone.insert(k.as_str())).cloned().collect(),
            merged,
        };
    }
    let empty: Vec<String> = Vec::new();
    let first_sync = base.is_none();
    let base = base.unwrap_or(&empty);
    let (cb, cp, cd) = (counts(base), counts(pc), counts(device));
    let get = |m: &HashMap<&str, usize>, k: &str| m.get(k).copied().unwrap_or(0);

    let keep = |k: &str| -> bool {
        let (b, p, d) = (get(&cb, k), get(&cp, k), get(&cd, k));
        let in_pc = p > 0;
        let in_dev = d > 0;
        if first_sync {
            return in_pc || in_dev;
        }
        let pc_added = p > b;
        let dev_added = d > b;
        if pc_added || dev_added {
            return true;
        }
        let pc_removed = b > 0 && !in_pc;
        let dev_removed = b > 0 && !in_dev;
        if pc_removed && (policy.pc_removals_apply_to_device || !in_dev) {
            return false;
        }
        if dev_removed && (policy.device_removals_apply_to_pc || !in_pc) {
            return false;
        }
        in_pc || in_dev
    };

    let mut merged = Vec::new();
    let mut seen = HashSet::new();
    for k in pc.iter().chain(device.iter()) {
        if seen.insert(k.as_str()) && keep(k) {
            merged.push(k.clone());
        }
    }

    let set_m: HashSet<&str> = merged.iter().map(String::as_str).collect();
    let set_p: HashSet<&str> = pc.iter().map(String::as_str).collect();
    let set_d: HashSet<&str> = device.iter().map(String::as_str).collect();
    let mut seen_removed = HashSet::new();

    MergeResult {
        added_to_pc: merged.iter().filter(|k| !set_p.contains(k.as_str())).cloned().collect(),
        added_to_device: merged.iter().filter(|k| !set_d.contains(k.as_str())).cloned().collect(),
        removed_from_pc: pc
            .iter()
            .filter(|k| !set_m.contains(k.as_str()) && seen_removed.insert(("p", k.as_str())))
            .cloned()
            .collect(),
        removed_from_device: device
            .iter()
            .filter(|k| !set_m.contains(k.as_str()) && seen_removed.insert(("d", k.as_str())))
            .cloned()
            .collect(),
        merged,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &[&str]) -> Vec<String> {
        s.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn pc_only_ignores_the_device() {
        let policy = MergePolicy { pc_only: true, ..MergePolicy::default() };
        let r = merge(Some(&v(&["a", "b"])), &v(&["a", "c"]), &v(&["a", "b", "x"]), policy);
        assert_eq!(r.merged, v(&["a", "c"]));
        assert!(!r.pc_changed());
        assert_eq!(r.added_to_device, v(&["c"]));
        assert_eq!(r.removed_from_device, v(&["b", "x"]));
    }

    #[test]
    fn first_sync_is_union() {
        let r = merge(None, &v(&["a", "b"]), &v(&["c", "a"]), MergePolicy::default());
        assert_eq!(r.merged, v(&["a", "b", "c"]));
        assert_eq!(r.added_to_pc, v(&["c"]));
        assert_eq!(r.added_to_device, v(&["b"]));
    }

    #[test]
    fn liked_on_ipod_flows_to_pc() {
        let base = v(&["a", "b"]);
        let r = merge(Some(&base), &v(&["a", "b"]), &v(&["a", "b", "x", "y"]), MergePolicy::default());
        assert_eq!(r.merged, v(&["a", "b", "x", "y"]));
        assert_eq!(r.added_to_pc, v(&["x", "y"]));
        assert!(!r.device_changed());
    }

    #[test]
    fn removals_propagate_both_ways_when_enabled() {
        let base = v(&["a", "b", "c"]);
        let policy = MergePolicy { device_removals_apply_to_pc: true, pc_removals_apply_to_device: true, pc_only: false };
        let r = merge(Some(&base), &v(&["a", "c"]), &v(&["a", "b"]), policy);
        assert_eq!(r.merged, v(&["a"]));
        assert_eq!(r.removed_from_pc, v(&["c"]));
        assert_eq!(r.removed_from_device, v(&["b"]));
    }

    #[test]
    fn pc_is_truth_by_default() {
        // Removed on the iPod only: restored there. Removed on the PC: removed on the iPod.
        let base = v(&["a", "b", "c"]);
        let r = merge(Some(&base), &v(&["a", "b"]), &v(&["a", "c"]), MergePolicy::default());
        assert_eq!(r.merged, v(&["a", "b"]));
        assert_eq!(r.removed_from_device, v(&["c"]));
        assert!(!r.pc_changed());
    }

    #[test]
    fn device_removal_restored_from_pc() {
        let base = v(&["a", "b"]);
        let r = merge(Some(&base), &v(&["a", "b"]), &v(&["a"]), MergePolicy::default());
        assert_eq!(r.merged, v(&["a", "b"]));
        assert_eq!(r.added_to_device, v(&["b"]));
    }

    #[test]
    fn relike_beats_pc_removal() {
        // Removed on the PC, but liked again on the iPod (count went 1 -> 2).
        let base = v(&["a", "b"]);
        let r = merge(Some(&base), &v(&["a"]), &v(&["a", "b", "b"]), MergePolicy::default());
        assert_eq!(r.merged, v(&["a", "b"]));
        assert_eq!(r.added_to_pc, v(&["b"]));
        assert_eq!(r.removed_from_device, Vec::<String>::new());
    }

    #[test]
    fn pc_order_wins_and_dedupes() {
        let base = v(&["a", "b", "c"]);
        let r = merge(Some(&base), &v(&["c", "a", "b"]), &v(&["a", "b", "c", "c", "d"]), MergePolicy::default());
        assert_eq!(r.merged, v(&["c", "a", "b", "d"]));
    }
}
