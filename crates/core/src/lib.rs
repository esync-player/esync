//! Core sync engine for Rockbox devices.
//!
//! Everything here is UI-agnostic so it can be tested without Tauri and reused
//! from a CLI. The Tauri shell in `src-tauri` is a thin command layer on top.

pub mod art;
pub mod car;
pub mod cd;
pub mod ctdb;
pub mod device;
pub mod dj;
pub mod dj_ask;
pub mod dj_feel;
pub mod dj_say;
pub mod dj_scenes;
pub mod dj_sides;
pub mod dj_style;
pub mod dj_local;
pub mod dj_taste;
pub mod dj_news;
pub mod dj_voice;
pub mod eject;
pub mod error;
pub mod filler;
pub mod flacout;
pub mod fatname;
pub mod firmware;
pub mod ipod;
pub mod library;
pub mod like;
pub mod lyrics;
pub mod manifest;
pub mod merge;
pub mod nde;
pub mod organize;
pub mod pathmap;
pub mod pc_playlists;
pub mod phone_ipod;
pub mod plan;
pub mod podcast;
pub mod rip;
pub mod riplog;
pub mod playlist;
pub mod playlist_sync;
pub mod roku;
pub mod scan;
pub mod secure;
pub mod shuffle;
pub mod smart;
pub mod standard;
pub mod star_sign;
pub mod stats;
pub mod sync;
pub mod tagcache;
pub mod tags;
pub mod themes;
pub mod transcode;
pub mod winamp;
pub mod winamp_import;

pub use error::{Error, Result};
