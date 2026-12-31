//! What a listener tells the DJ about their own taste: lanes, each with a few
//! artists that show what it sounds like, and kinds of music to go easy on.
//! It's kept in the library database, so the computer and phone share it, and
//! it never leaves them.

use crate::library::LibraryDb;
use crate::Result;
use serde::{Deserialize, Serialize};

/// Where it's kept in the database.
pub(crate) const KEY: &str = "dj_taste";

/// One lane: the DJ makes sets of songs that sound like these artists.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lane {
    pub name: String,
    pub artists: Vec<String>,
    /// What the DJ says about it, in a sentence.
    pub say: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Taste {
    /// When it was last changed; the later one counts.
    pub at: i64,
    pub lanes: Vec<Lane>,
    /// Ids from [`AVOID`].
    pub avoid: Vec<String>,
}

/// What can be avoided: (id, as shown). How each sounds is in feels.tsv.
/// Only what the listening model can tell: "detached" and "over-polished"
/// were tried, and it took plenty of good club songs for them.
pub const AVOID: [(&str, &str); 6] = [
    ("coffeehouse", "Polite coffeehouse indie"),
    ("motivational", "Corporate motivational pop"),
    ("whiny", "Whiny, helpless ballads"),
    ("screaming", "Screamed vocals"),
    ("ballads", "Power ballads"),
    ("club", "Pounding club tracks"),
];

impl Taste {
    /// Trimmed, without empty lanes.
    pub fn tidy(mut self) -> Taste {
        for l in &mut self.lanes {
            l.name = l.name.trim().chars().take(60).collect();
            l.say = l.say.trim().chars().take(200).collect();
            l.artists = l.artists.iter().map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect();
        }
        self.lanes.retain(|l| !l.name.is_empty() && !l.artists.is_empty());
        self.avoid.retain(|a| AVOID.iter().any(|(id, _)| id == a));
        self
    }
}

impl LibraryDb {
    pub fn taste(&self) -> Result<Taste> {
        Ok(self.meta(KEY)?.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default())
    }

    pub fn set_taste(&self, t: &Taste) -> Result<()> {
        self.set_meta(KEY, &serde_json::to_string(t)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> LibraryDb {
        LibraryDb::open(&tempfile::tempdir().unwrap().keep().join("l.db")).unwrap()
    }

    #[test]
    fn the_later_change_counts_on_both_sides() {
        let (mut a, mut b) = (db(), db());
        let lane = |n: &str| Lane { name: n.into(), artists: vec!["X".into()], say: String::new() };
        let before = a.fingerprint().unwrap();
        a.set_taste(&Taste { at: 5, lanes: vec![lane("Old")], avoid: vec![] }).unwrap();
        assert_ne!(a.fingerprint().unwrap(), before, "worth sharing");
        b.set_taste(&Taste { at: 9, lanes: vec![lane("New")], avoid: vec!["club".into()] }).unwrap();
        a.merge_from(&b).unwrap();
        b.merge_from(&a).unwrap();
        assert_eq!(a.taste().unwrap().lanes[0].name, "New");
        assert_eq!(a.taste().unwrap(), b.taste().unwrap());
        for (id, _) in AVOID {
            assert!(crate::dj_feel::vector(&format!("avoid/{id}")).is_some(), "{id}");
        }
        let t = Taste { at: 1, lanes: vec![lane("  "), lane(" Groove ")], avoid: vec!["nonsense".into(), "whiny".into()] }.tidy();
        assert_eq!((t.lanes.len(), t.lanes[0].name.as_str(), t.avoid.len()), (1, "Groove", 1));
    }
}
