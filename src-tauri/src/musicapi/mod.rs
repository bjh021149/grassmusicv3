//! Music backend clients: Netease Cloud Music, AList/OpenList, and the
//! OpenList metadata service (`scraper-api`, /music/* endpoints).
//!
//! Kept self-contained so it can be unit-tested without launching Tauri.

pub mod config;
pub mod netease;
pub mod alist;
pub mod metadata;
pub mod commands;

pub use config::MusicApiConfig;
