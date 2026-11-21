//! Runtime configuration for the three music backends.
//!
//! Credentials are never compiled into the binary. They are read from
//! `musicapi.config.json` (git-ignored) or from environment variables.
//! Environment variables take precedence over the JSON file.

use serde::Deserialize;
use serde_json::{json, Value};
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

/// Where a settings-screen write goes: the file that is actually being used,
/// or the per-user config dir when no file exists yet.
///
/// Writing to `CARGO_MANIFEST_DIR` from an installed binary would silently
/// fail (that path is a build-machine leftovers), so the fallback is always
/// `dirs::config_dir()/grassmusic/musicapi.config.json`.
pub fn save_path() -> PathBuf {
    if let Ok(p) = std::env::var("GM_CONFIG_PATH") {
        return PathBuf::from(p);
    }
    // Pick the first candidate that actually exists — that is the file
    // `load_json()` reads. Skipping the first one would write to a different
    // file than the one in use (dev builds read src-tauri/musicapi.config.json).
    for path in candidate_paths() {
        if path.exists() {
            return path;
        }
    }
    dirs::config_dir()
        .map(|d| d.join("grassmusic").join("musicapi.config.json"))
        .unwrap_or_else(|| PathBuf::from("musicapi.config.json"))
}

/// Keys currently forced by environment variables. The UI shows them as
/// read-only: writing the JSON file cannot override an env var.
pub fn env_overrides() -> Vec<&'static str> {
    [
        "GM_NETEASE_BASE",
        "GM_NETEASE_COOKIE",
        "GM_ALIST_BASE",
        "GM_ALIST_USER",
        "GM_ALIST_PASS",
        "GM_METADATA_BASE",
        "GM_MUSIC_ROOT",
    ]
    .into_iter()
    .filter(|k| std::env::var(k).map(|v| !v.is_empty()).unwrap_or(false))
    .collect()
}

/// Full configuration view for the settings screen. Secrets are masked:
/// the frontend never receives a cookie or password it did not just type.
pub fn public_view(config: &MusicApiConfig) -> Value {
    let masked = |s: &str| {
        if s.is_empty() {
            "".to_string()
        } else {
            format!("•••••• ({})", s.chars().count())
        }
    };
    json!({
        "netease": {
            "base_url": config.netease.base_url,
            "cookie_set": !config.netease.cookie.is_empty(),
            "cookie_masked": masked(&config.netease.cookie),
        },
        "alist": {
            "base_url": config.alist.base_url,
            "username": config.alist.username,
            "password_set": !config.alist.password.is_empty(),
            "password_masked": masked(&config.alist.password),
        },
        "metadata": { "base_url": config.metadata.base_url },
        "music_root_path": config.music_root_path,
        "config_path": save_path().to_string_lossy(),
        "env_overrides": env_overrides(),
    })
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

/// Raw JSON at the canonical save path (defaults to `{}` when absent).
pub fn load_raw_value() -> Value {
    std::fs::read_to_string(save_path())
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .filter(|v| v.is_object())
        .unwrap_or_else(|| json!({}))
}

/// Normalize an AList root the same way `load()` does, so the UI cannot
/// persist a path that will be rewritten on the next launch.
pub fn normalize_root(root: &str) -> String {
    let root = root.trim();
    let root = format!("/{}", root.trim_start_matches('/'));
    let root = root.trim_end_matches('/').to_string();
    if root.is_empty() { "/".into() } else { root }
}

/// Persist the raw JSON. A write failure must reach the caller: a settings
/// screen that reports success while nothing was saved is worse than no UI.
pub fn write_raw_value(value: &Value) -> Result<(), String> {
    let path = save_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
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

    #[test]
    fn save_path_prefers_the_file_that_is_actually_loaded() {
        // In dev the manifest-dir config is candidate #1; writing to a later
        // candidate would report success while load() keeps reading the old one.
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("musicapi.config.json");
        assert!(manifest.exists(), "dev config file must exist for this assertion");
        let paths = candidate_paths();
        assert_eq!(paths.first().unwrap(), &manifest);
    }

    #[test]
    fn normalize_root_is_idempotent() {
        assert_eq!(normalize_root("nas/音乐/"), "/nas/音乐");
        assert_eq!(normalize_root("/nas/音乐"), "/nas/音乐");
        assert_eq!(normalize_root("///"), "/");
    }
}
