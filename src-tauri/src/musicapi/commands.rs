//! Tauri commands exposing the three music backends to the frontend.
//! All clients are built from runtime config; state is stored per client in
//! memory where relevant (e.g. AList token).

use super::config::MusicApiConfig;
use super::{alist, lyric, metadata, netease};
use serde_json::{json, Value};
use std::sync::OnceLock;

/// Lazily-built shared clients. Config is loaded once at first use.
struct Clients {
    netease: netease::NeteaseClient,
    alist: alist::AlistClient,
    metadata: metadata::MetadataClient,
}

fn clients() -> &'static Clients {
    static C: OnceLock<Clients> = OnceLock::new();
    C.get_or_init(|| {
        let cfg = MusicApiConfig::load();
        Clients {
            netease: netease::NeteaseClient::new(cfg.netease),
            alist: alist::AlistClient::new(cfg.alist),
            metadata: metadata::MetadataClient::new(cfg.metadata),
        }
    })
}

/// Generate a 64-char lowercase hex id (two UUID v4 joined, no dashes).
/// Required by /music/meta and /music/version.
pub fn new_media_id() -> String {
    let a = uuid::Uuid::new_v4().simple().to_string();
    let b = uuid::Uuid::new_v4().simple().to_string();
    format!("{a}{b}")
}

#[tauri::command]
pub fn music_new_media_id() -> String {
    new_media_id()
}

/// Status of all three backends (used by the settings/health page).
#[tauri::command]
pub async fn music_status() -> Value {
    let c = clients();
    let (ne, al, md) = tokio::join!(
        c.netease.check(),
        c.alist.check(),
        c.metadata.health(),
    );
    json!({
        "netease": ne.ok(),
        "alist": al.ok(),
        "metadata": md.ok(),
    })
}

// ── Netease ────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn netease_search(keywords: String, kind: i64, limit: i64, offset: i64) -> Result<Value, String> {
    clients().netease.search(&keywords, kind, limit, offset).await
}

#[tauri::command]
pub async fn netease_daily_songs() -> Result<Value, String> {
    clients().netease.daily_songs().await
}

#[tauri::command]
pub async fn netease_song_detail(ids: String) -> Result<Value, String> {
    clients().netease.song_detail(&ids).await
}

#[tauri::command]
pub async fn netease_song_url(id: String, level: String) -> Result<Value, String> {
    let level = if level.is_empty() { "excellent".to_string() } else { level };
    clients().netease.song_url(&id, &level).await
}

#[tauri::command]
pub async fn netease_lyric(id: String) -> Result<Value, String> {
    clients().netease.lyric(&id).await
}

/// Fetch `/lyric/new` and parse all tracks into frontend-ready structured data.
/// `duration_ms` closes the last line's end time; pass 0 to leave it at the
/// last line's own start. Ports the Flutter parsing chain exactly.
#[tauri::command]
pub async fn netease_lyric_parsed(id: String, duration_ms: u64) -> Result<Value, String> {
    let raw = clients().netease.lyric_new(&id).await?;
    Ok(lyric::parse_lyric_response_json(&raw, duration_ms))
}

#[tauri::command]
pub async fn netease_playlist_detail(id: String) -> Result<Value, String> {
    clients().netease.playlist_detail(&id).await
}

#[tauri::command]
pub async fn netease_user_playlists(uid: String) -> Result<Value, String> {
    clients().netease.user_playlists(&uid).await
}

// ── AList / OpenList ───────────────────────────────────────────────────────

#[tauri::command]
pub async fn alist_login() -> Result<Value, String> {
    let token = clients().alist.login().await?;
    Ok(json!({ "token": token }))
}

#[tauri::command]
pub async fn alist_list_directory(path: String) -> Result<Value, String> {
    clients().alist.list_directory(&path).await
}

#[tauri::command]
pub async fn alist_get_file_url(path: String) -> Result<String, String> {
    clients().alist.get_file_url(&path).await
}

#[tauri::command]
pub async fn alist_search(keywords: String, path: String) -> Result<Value, String> {
    clients().alist.search(&keywords, &path).await
}

/// Upload raw bytes to a directory. `bytes` arrives as a JS array of numbers
/// (or base64 handled by the frontend wrapper).
#[tauri::command]
pub async fn alist_upload(dir_path: String, filename: String, bytes: Vec<u8>) -> Result<Value, String> {
    clients().alist.upload_file(&dir_path, &filename, &bytes).await
}

/// Save UTF-8 text as a file (lyrics, metadata, etc.) to AList.
#[tauri::command]
pub async fn alist_save_text(
    base_name: String,
    content: String,
    ext: String,
    parent_path: String,
) -> Result<Value, String> {
    clients().alist.save_text(&base_name, &content, &ext, &parent_path).await
}

// ── Metadata service ───────────────────────────────────────────────────────

#[tauri::command]
pub async fn meta_search(q: String, kind: String, limit: i64) -> Result<Value, String> {
    clients().metadata.search(&q, &kind, limit).await
}

#[tauri::command]
pub async fn meta_get(media_id: String) -> Result<Value, String> {
    clients().metadata.get_meta(&media_id).await
}

#[tauri::command]
pub async fn meta_versions(media_id: String) -> Result<Value, String> {
    clients().metadata.get_versions(&media_id).await
}

#[tauri::command]
pub async fn meta_write(records: Value) -> Result<Value, String> {
    clients().metadata.write_meta(records).await
}

#[tauri::command]
pub async fn version_write(versions: Value) -> Result<Value, String> {
    clients().metadata.write_version(versions).await
}

/// Convenience: write a single Netease song's metadata, generating media_id if
/// absent. Mirrors the Flutter "抓完 netease 后调用" flow.
#[tauri::command]
pub async fn netease_song_to_meta(song: Value, media_id: String) -> Result<Value, String> {
    let mid = if media_id.is_empty() { new_media_id() } else { media_id };
    let mut record = song.clone();
    record["type"] = json!("song");
    record["media_id"] = json!(mid);
    clients().metadata.write_meta(record).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_id_is_64_lower_hex() {
        let id = new_media_id();
        assert_eq!(id.len(), 64);
        assert!(id.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)));
    }
}
