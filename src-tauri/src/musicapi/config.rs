//! Runtime configuration for the three music backends.
//!
//! Credentials are never compiled into the binary. They are read from
//! `musicapi.config.json` (git-ignored) or from environment variables.
//! Environment variables take precedence over the JSON file.

use serde::Deserialize;
use std::path::PathBuf;

#[derive(Debug, Clone, Deserialize, Default)]
pub struct NeteaseCfg {
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub cookie: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct AlistCfg {
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct MetadataCfg {
    #[serde(default)]
    pub base_url: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct RawConfig {
    #[serde(default)]
    netease: NeteaseCfg,
    #[serde(default)]
    alist: AlistCfg,
    #[serde(default)]
    metadata: MetadataCfg,
    /// AList absolute root for the music library, e.g. `/115open/音乐`.
    #[serde(default)]
    music_root_path: String,
}

#[derive(Debug, Clone)]
pub struct MusicApiConfig {
    pub netease: NeteaseCfg,
    pub alist: AlistCfg,
    pub metadata: MetadataCfg,
    /// AList absolute root used by the local->cloud flow.
    pub music_root_path: String,
}

impl MusicApiConfig {
    pub fn load() -> Self {
        let raw = load_json().unwrap_or_default();
        let mut c = MusicApiConfig {
            netease: raw.netease,
            alist: raw.alist,
            metadata: raw.metadata,
            music_root_path: raw.music_root_path,
        };

        // Defaults (non-secret addresses only)
        if c.netease.base_url.is_empty() {
            c.netease.base_url = "http://192.168.1.128:3000".into();
        }
        if c.alist.base_url.is_empty() {
            c.alist.base_url = "http://192.168.1.128:5244".into();
        }
        if c.metadata.base_url.is_empty() {
            c.metadata.base_url = "http://127.0.0.1:17800".into();
        }
        if c.music_root_path.trim().is_empty() {
            // AList paths MUST start with a mounted storage name. `/音乐` alone
            // fails with "storage not found"; `/nas/音乐` is a verified writable
            // root on this machine. Override via config / GM_MUSIC_ROOT.
            c.music_root_path = "/nas/音乐".into();
        }
        // Normalize: leading slash, no trailing slash (unless root itself).
        let root = c.music_root_path.trim().to_string();
        let root = format!("/{}", root.trim_start_matches('/'));
        c.music_root_path = root.trim_end_matches('/').to_string();
        if c.music_root_path.is_empty() {
            c.music_root_path = "/".into();
        }

        // Environment overrides (secrets can be supplied without touching disk)
        if let Ok(v) = std::env::var("GM_NETEASE_BASE") {
            c.netease.base_url = v;
        }
        if let Ok(v) = std::env::var("GM_NETEASE_COOKIE") {
            c.netease.cookie = v;
        }
        if let Ok(v) = std::env::var("GM_ALIST_BASE") {
            c.alist.base_url = v;
        }
        if let Ok(v) = std::env::var("GM_ALIST_USER") {
            c.alist.username = v;
        }
        if let Ok(v) = std::env::var("GM_ALIST_PASS") {
            c.alist.password = v;
        }
        if let Ok(v) = std::env::var("GM_METADATA_BASE") {
            c.metadata.base_url = v;
        }
        if let Ok(v) = std::env::var("GM_MUSIC_ROOT") {
            let v = format!("/{}", v.trim().trim_start_matches('/'));
            c.music_root_path = v.trim_end_matches('/').to_string();
        }
        c
    }

}

fn load_json() -> Option<RawConfig> {
    for path in candidate_paths() {
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(cfg) = serde_json::from_str::<RawConfig>(&text) {
                return Some(cfg);
            }
        }
    }
    None
}

fn candidate_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(p) = std::env::var("GM_CONFIG_PATH") {
        paths.push(PathBuf::from(p));
    }
    // compile-time manifest dir — works under `cargo run` / `tauri dev`
    paths.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("musicapi.config.json"));
    if let Ok(cwd) = std::env::current_dir() {
        paths.push(cwd.join("musicapi.config.json"));
    }
    // installed app config dir
    if let Some(dir) = dirs::config_dir() {
        paths.push(dir.join("grassmusic").join("musicapi.config.json"));
    }
    paths
}

/// Extract the `__csrf` value from a NCM cookie string.
pub fn csrf_from_cookie(cookie: &str) -> Option<String> {
    for part in cookie.split(';') {
        let part = part.trim();
        if let Some(v) = part.strip_prefix("__csrf=") {
            return Some(v.to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_csrf_from_cookie() {
        let c = "MUSIC_U=abc; __csrf=144ebc;其他国家=x";
        assert_eq!(csrf_from_cookie(c), Some("144ebc".to_string()));
    }

    #[test]
    fn no_csrf_returns_none() {
        assert_eq!(csrf_from_cookie("MUSIC_U=abc"), None);
    }
}
