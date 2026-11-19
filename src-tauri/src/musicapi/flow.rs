//! local -> cloud sync flow.
//!
//! Responsibilities (per user spec):
//!   - openlistmeta (:17800/music/*) owns the CLOUD index (meta + version).
//!   - Rust's original SQLite library owns the LOCAL index.
//!   - This flow enriches a Netease song, downloads its assets, uploads them to
//!     AList, then writes BOTH indices with the SAME template / media_id.
//!
//! media_id rule (confirmed 2026-11-19):
//!   media_id = sha256(name) -> 64 lowercase hex
//!   (pure name, so a same-named song / album / artist share one id; accepted)
//!
//! Cloud layout:
//!   $root/$singer/$album/<song>.mp3 | <song>.lrc | <song>.yrc | <album>.jpg
//!   $root is `music_root_path` from config (default `/音乐`).
//!
//! version.path:
//!   - assets uploaded to AList  -> the AList absolute path of the mp3
//!   - meta-only (no upload)     -> the Netease song id as a string
//!
//! Every step reports success/failure per item without aborting the batch.

use super::{alist, metadata, netease};
use super::config::MusicApiConfig;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::Cursor;
use image::{ImageFormat, load_from_memory};

/// Deterministic media id: sha256(pure name), 64 lowercase hex.
pub fn media_id_from_name(name: &str) -> String {
    let mut h = Sha256::new();
    h.update(name.trim().as_bytes());
    format!("{:x}", h.finalize())
}

/// A single asset's upload outcome.
#[derive(Debug, Clone, Serialize)]
pub struct AssetResult {
    pub kind: String,      // song | cover | lrc | yrc
    pub path: String,      // alist absolute path
    pub bytes: u64,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The full result of syncing one song to the cloud.
#[derive(Debug, Clone, Serialize)]
pub struct FlowResult {
    pub netease_id: String,
    pub song_name: String,
    pub singer: String,
    pub album: String,
    pub song_media_id: String,
    pub singer_media_id: String,
    pub album_media_id: String,
    pub assets: Vec<AssetResult>,
    pub meta_write: Option<Value>,
    pub version_write: Option<Value>,
    /// Local-index payload (same template as the cloud meta/version writes).
    pub local_index: Value,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Clients bundle, built from config; independent of Tauri state so the flow
/// can be unit-tested and reused from any command.
pub struct FlowClients {
    pub netease: netease::NeteaseClient,
    pub alist: alist::AlistClient,
    pub metadata: metadata::MetadataClient,
    pub root: String,
}

impl FlowClients {
    pub fn from_config(cfg: MusicApiConfig) -> Self {
        let root = cfg.music_root_path.clone();
        Self {
            netease: netease::NeteaseClient::new(cfg.netease),
            alist: alist::AlistClient::new(cfg.alist),
            metadata: metadata::MetadataClient::new(cfg.metadata),
            root,
        }
    }
}

fn sanitize_component(s: &str) -> String {
    // AList paths cannot contain `/` or `\`; collapse whitespace; strip NUL.
    // Netease artist names often carry a trailing "." (e.g. "周杰伦.") — strip
    // trailing dots/spaces so cloud folder names stay clean.
    let replaced = s.replace(['/', '\\'], "_").replace('\0', "");
    replaced.split_whitespace().collect::<Vec<_>>().join(" ")
        .trim().trim_end_matches(['.', ' ']).to_string()
}

/// Decode any downloaded cover (jpeg/png/...) and re-encode as WebP.
/// WebP is in image's default formats. On decode failure, return None so the
/// caller can fall back to the original bytes rather than aborting the flow.
fn to_webp(bytes: &[u8]) -> Option<Vec<u8>> {
    let img = load_from_memory(bytes).ok()?;
    let mut cursor = Cursor::new(Vec::new());
    img.write_to(&mut cursor, ImageFormat::WebP).ok()?;
    Some(cursor.into_inner())
}

/// Audio format is decided by Netease's `song/url/v1` `type` field, which can
/// be mp3 / flac / m4a / wav / ogg ... — never assume mp3. Fall back to `mp3`
/// only when the API returns no usable type.
fn audio_extension(kind: &str) -> String {
    let ext = kind.trim().trim_start_matches('.').to_ascii_lowercase();
    if ext.is_empty() || ext.len() > 8 || !ext.chars().all(|c| c.is_ascii_alphanumeric()) {
        "mp3".to_string()
    } else {
        ext
    }
}

fn asset(dir: &str, file_name: &str) -> String {
    format!("{}/{}", dir.trim_end_matches('/'), file_name)
}

impl FlowClients {
    /// Sync one Netease song to the cloud (local -> cloud).
    ///
    /// `upload_assets`: when true, download + upload mp3/cover/lrc/yrc.
    /// When false, only write meta records and version.path = netease song id.
    pub async fn sync_song(&self, netease_id: &str, level: &str, upload_assets: bool) -> FlowResult {
        let empty = FlowResult {
            netease_id: netease_id.to_string(),
            song_name: String::new(),
            singer: String::new(),
            album: String::new(),
            song_media_id: String::new(),
            singer_media_id: String::new(),
            album_media_id: String::new(),
            assets: vec![],
            meta_write: None,
            version_write: None,
            local_index: json!({}),
            ok: false,
            error: None,
        };

        // 1. Song detail (name / artists / album / duration / cover).
        let detail = match self.netease.song_detail(netease_id).await {
            Ok(v) => v,
            Err(e) => {
                let mut r = empty;
                r.error = Some(format!("获取歌曲详情失败: {e}"));
                return r;
            }
        };
        let songs = detail.get("songs").and_then(|s| s.as_array()).cloned().unwrap_or_default();
        let song = match songs.first() {
            Some(s) => s.clone(),
            None => {
                let mut r = empty;
                r.error = Some("歌曲详情无 songs".to_string());
                return r;
            }
        };

        let song_name = song.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string();
        let duration = song.get("dt").and_then(|d| d.as_u64()).unwrap_or(0);
        let artists = song.get("ar").and_then(|a| a.as_array()).cloned().unwrap_or_default();
        let singer_name = artists.first()
            .and_then(|a| a.get("name").and_then(|n| n.as_str()))
            .unwrap_or("未知歌手").to_string();
        let album_obj = song.get("al").cloned().unwrap_or_else(|| json!({}));
        let album_name = album_obj.get("name").and_then(|n| n.as_str())
            .unwrap_or("未知专辑").to_string();
        let cover_url = album_obj.get("picUrl").and_then(|p| p.as_str()).unwrap_or("").to_string();

        // 2. Deterministic media ids (sha256 of pure name).
        let sid = media_id_from_name(&song_name);
        let aid = media_id_from_name(&album_name);
        let gid = media_id_from_name(&singer_name);

        let mut result = FlowResult {
            netease_id: netease_id.to_string(),
            song_name: song_name.clone(),
            singer: singer_name.clone(),
            album: album_name.clone(),
            song_media_id: sid.clone(),
            singer_media_id: gid.clone(),
            album_media_id: aid.clone(),
            assets: vec![],
            meta_write: None,
            version_write: None,
            local_index: json!({}),
            ok: true,
            error: None,
        };

        // 3. Cloud directory: $root/$singer/$album
        let dir = format!("{}/{}/{}", self.root.trim_end_matches('/'),
            sanitize_component(&singer_name), sanitize_component(&album_name));
        let lrc_name = format!("{}.lrc", sanitize_component(&song_name));
        let yrc_name = format!("{}.yrc", sanitize_component(&song_name));
        let cover_name = format!("{}.webp", sanitize_component(&album_name));

        let mut version_path = netease_id.to_string(); // default: meta-only path
        let mut uploaded_audio = false;
        let mut audio_ext = "mp3".to_string();

        if upload_assets {
            // 3a. Ensure cloud directory exists.
            if let Err(e) = self.alist.mkdir(&dir).await {
                result.ok = false;
                result.error = Some(format!("创建云端目录失败: {e}"));
                result.local_index = self.local_index_payload(&sid, &aid, &gid, &netease_id,
                    &song, &singer_name, &album_obj, &version_path, duration, &result.assets);
                return result;
            }

            // 3b. Audio: resolve URL, download bytes, upload. The file
            // extension follows the real format reported by Netease.
            match self.netease.song_audio(netease_id, level).await {
                Ok((url, kind, _size)) if !url.is_empty() => {
                    audio_ext = audio_extension(&kind);
                    let audio_name = format!("{}.{}", sanitize_component(&song_name), audio_ext);
                    match self.netease.download_bytes(&url).await {
                        Ok(bytes) => {
                            let path = asset(&dir, &audio_name);
                            match self.alist.upload_file(&dir, &audio_name, &bytes).await {
                                Ok(_) => {
                                    result.assets.push(AssetResult {
                                        kind: "song".into(), path: path.clone(),
                                        bytes: bytes.len() as u64, ok: true, error: None,
                                    });
                                    version_path = path;
                                    uploaded_audio = true;
                                }
                                Err(e) => result.assets.push(AssetResult {
                                    kind: "song".into(), path, bytes: bytes.len() as u64,
                                    ok: false, error: Some(e),
                                }),
                            }
                        }
                        Err(e) => result.assets.push(AssetResult {
                            kind: "song".into(), path: String::new(), bytes: 0,
                            ok: false, error: Some(e),
                        }),
                    }
                }
                Ok(_) => result.assets.push(AssetResult {
                    kind: "song".into(), path: String::new(), bytes: 0, ok: false,
                    error: Some("无可用播放直链（可能需要会员 / 版权限制）".into()),
                }),
                Err(e) => result.assets.push(AssetResult {
                    kind: "song".into(), path: String::new(), bytes: 0, ok: false,
                    error: Some(e),
                }),
            }

            // 3c. Cover image — always convert to WebP (album cover webp per spec).
            if !cover_url.is_empty() {
                match self.netease.download_bytes(&cover_url).await {
                    Ok(raw) => {
                        let (final_name, out_bytes) = match to_webp(&raw) {
                            Some(webp) => (cover_name.clone(), webp),
                            None => {
                                // Fallback: keep original format if decode fails.
                                let ext = image::guess_format(&raw)
                                    .map(|f| f.extensions_str().first().copied().unwrap_or("jpg"))
                                    .unwrap_or("jpg");
                                (format!("{}.{}", sanitize_component(&album_name), ext), raw)
                            }
                        };
                        let path = asset(&dir, &final_name);
                        match self.alist.upload_file(&dir, &final_name, &out_bytes).await {
                            Ok(_) => result.assets.push(AssetResult {
                                kind: "cover".into(), path, bytes: out_bytes.len() as u64,
                                ok: true, error: None,
                            }),
                            Err(e) => result.assets.push(AssetResult {
                                kind: "cover".into(), path, bytes: out_bytes.len() as u64,
                                ok: false, error: Some(e),
                            }),
                        }
                    }
                    Err(e) => result.assets.push(AssetResult {
                        kind: "cover".into(), path: String::new(), bytes: 0,
                        ok: false, error: Some(e),
                    }),
                }
            }

            // 3d. Lyrics: /lyric/new -> raw lrc + yrc, upload both.
            match self.netease.lyric_new(netease_id).await {
                Ok(ly) => {
                    let lrc = ly.get("lrc").and_then(|v| v.get("lyric"))
                        .and_then(|s| s.as_str()).unwrap_or("").to_string();
                    let yrc = ly.get("yrc").and_then(|v| v.get("lyric"))
                        .and_then(|s| s.as_str()).unwrap_or("").to_string();
                    if !lrc.is_empty() {
                        match self.alist.upload_file(&dir, &lrc_name, lrc.as_bytes()).await {
                            Ok(_) => result.assets.push(AssetResult {
                                kind: "lrc".into(), path: asset(&dir, &lrc_name),
                                bytes: lrc.len() as u64, ok: true, error: None,
                            }),
                            Err(e) => result.assets.push(AssetResult {
                                kind: "lrc".into(), path: asset(&dir, &lrc_name),
                                bytes: lrc.len() as u64, ok: false, error: Some(e),
                            }),
                        }
                    }
                    if !yrc.is_empty() {
                        match self.alist.upload_file(&dir, &yrc_name, yrc.as_bytes()).await {
                            Ok(_) => result.assets.push(AssetResult {
                                kind: "yrc".into(), path: asset(&dir, &yrc_name),
                                bytes: yrc.len() as u64, ok: true, error: None,
                            }),
                            Err(e) => result.assets.push(AssetResult {
                                kind: "yrc".into(), path: asset(&dir, &yrc_name),
                                bytes: yrc.len() as u64, ok: false, error: Some(e),
                            }),
                        }
                    }
                }
                Err(e) => result.assets.push(AssetResult {
                    kind: "lyric".into(), path: String::new(), bytes: 0,
                    ok: false, error: Some(e),
                }),
            }
        }

        // 4. Build meta records (song / singer / album) — directly paste Netease
        //    shapes per /help/music_meta, but override top-level `type`.
        let mut song_meta = song.clone();
        song_meta["type"] = json!("song");
        song_meta["media_id"] = json!(sid);
        song_meta["netease_id"] = json!(netease_id.parse::<i64>().unwrap_or(0));
        let mut singer_meta = json!({});
        if let Some(a) = artists.first() { singer_meta = a.clone(); }
        singer_meta["type"] = json!("singer");
        singer_meta["media_id"] = json!(gid);
        if singer_meta.get("netease_id").is_none() {
            singer_meta["netease_id"] = artists.first()
                .and_then(|a| a.get("id").cloned()).unwrap_or(json!(0));
        }
        if singer_meta.get("name").is_none() {
            singer_meta["name"] = json!(singer_name);
        }
        let mut album_meta = album_obj.clone();
        // Netease album.type ("专辑/EP") collides with our discriminator; rename it.
        if let Some(t) = album_meta.get("type").cloned() {
            album_meta["album_type"] = t;
        }
        album_meta["type"] = json!("album");
        album_meta["media_id"] = json!(aid);
        if album_meta.get("netease_id").is_none() {
            album_meta["netease_id"] = album_obj.get("id").cloned().unwrap_or(json!(0));
        }
        if album_meta.get("name").is_none() {
            album_meta["name"] = json!(album_name);
        }
        let meta_records = json!({ "records": [song_meta, singer_meta, album_meta] });

        // 5. Write cloud meta + version.
        match self.metadata.write_meta(meta_records).await {
            Ok(v) => result.meta_write = Some(v),
            Err(e) => {
                result.ok = false;
                let prev = result.error.take().unwrap_or_default();
                result.error = Some(if prev.is_empty() { format!("写 meta 失败: {e}") }
                    else { format!("{prev}; 写 meta 失败: {e}") });
            }
        }
        let version_body = json!({
            "versions": [{
                "media_id": sid,
                "path": version_path,
                "version_label": if uploaded_audio { audio_ext.to_ascii_uppercase() } else { "NETEASE_ID".to_string() }
            }]
        });
        match self.metadata.write_version(version_body).await {
            Ok(v) => result.version_write = Some(v),
            Err(e) => {
                result.ok = false;
                let prev = result.error.take().unwrap_or_default();
                result.error = Some(if prev.is_empty() { format!("写 version 失败: {e}") }
                    else { format!("{prev}; 写 version 失败: {e}") });
            }
        }

        // 6. Local index payload — same template, ready to be persisted by the
        //    local-index layer. Kept as a Value so this module stays decoupled
        //    from the SQLite pool (see local_index.rs / flow_local_write).
        result.local_index = self.local_index_payload(&sid, &aid, &gid, netease_id,
            &song, &singer_name, &album_obj, &version_path, duration, &result.assets);
        result
    }

    fn local_index_payload(
        &self, sid: &str, aid: &str, gid: &str, netease_id: &str,
        song: &Value, singer: &str, album: &Value, version_path: &str,
        duration: u64, assets: &[AssetResult],
    ) -> Value {
        json!({
            "records": [
                { "type": "song",   "media_id": sid, "netease_id": netease_id.parse::<i64>().unwrap_or(0),
                  "name": song.get("name").and_then(|n| n.as_str()).unwrap_or(""), "duration": duration },
                { "type": "singer", "media_id": gid, "name": singer },
                { "type": "album",  "media_id": aid,
                  "name": album.get("name").and_then(|n| n.as_str()).unwrap_or(""),
                  "netease_id": album.get("id").and_then(|i| i.as_i64()).unwrap_or(0) }
            ],
            "versions": [ { "media_id": sid, "path": version_path } ],
            "assets": assets
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_id_is_sha256_of_pure_name() {
        let id = media_id_from_name("稻香");
        assert_eq!(id.len(), 64);
        assert!(id.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)));
        // Deterministic: same name -> same id.
        assert_eq!(id, media_id_from_name("稻香"));
        // sha256("稻香") UTF-8 — verified with Python hashlib.
        assert_eq!(id, "27a4aca7d6087a450cab80b4063e18b4e94ada983e9b0f9fbeec4647b87c8ad0");
    }

    #[test]
    fn different_names_give_different_ids() {
        assert_ne!(media_id_from_name("稻香"), media_id_from_name("青花瓷"));
        assert_ne!(media_id_from_name("周杰伦"), media_id_from_name("稻香"));
    }

    #[test]
    fn trim_applied_before_hash() {
        assert_eq!(media_id_from_name("  稻香  "), media_id_from_name("稻香"));
    }

    #[test]
    fn sanitize_strips_trailing_dot_from_artist() {
        assert_eq!(sanitize_component("周杰伦."), "周杰伦");
        assert_eq!(sanitize_component("稻香(治愈版)"), "稻香(治愈版)");
        assert_eq!(sanitize_component("a/b\\c"), "a_b_c");
    }

    #[test]
    fn audio_extension_follows_netease_type() {
        assert_eq!(audio_extension("flac"), "flac");
        assert_eq!(audio_extension("m4a"), "m4a");
        assert_eq!(audio_extension(".wav"), "wav");
        assert_eq!(audio_extension("MP3"), "mp3");
        assert_eq!(audio_extension(""), "mp3"); // fallback
    }

    #[test]
    fn converts_jpeg_bytes_to_webp() {
        // Build a tiny 2x2 RGB image, encode as JPEG, then convert to WebP.
        use image::{DynamicImage, RgbImage, ImageFormat};
        let img = DynamicImage::ImageRgb8(RgbImage::new(2, 2));
        let mut jpg = Cursor::new(Vec::new());
        img.write_to(&mut jpg, ImageFormat::Jpeg).unwrap();
        let webp = to_webp(&jpg.into_inner()).expect("webp conversion");
        assert_eq!(&webp[0..4], b"RIFF");
        assert_eq!(&webp[8..12], b"WEBP");
    }

    /// Live end-to-end: real Netease song -> AList upload -> meta/version write.
    /// Run with: cargo test --lib flow::tests::live_sync -- --ignored --nocapture
    /// Requires all three services + a free song id (default: 稻香治愈版).
    /// NOTE: writes real meta/version records and uploads real files; the
    /// caller is responsible for deleting the test files from AList afterward.
    #[tokio::test]
    #[ignore]
    async fn live_sync() {
        let cfg = MusicApiConfig::load();
        let flow = FlowClients::from_config(cfg);
        let id = std::env::var("GM_TEST_SONG_ID").unwrap_or_else(|_| "3381542797".into());
        let r = flow.sync_song(&id, "standard", true).await;
        println!("flow result = {}", serde_json::to_string_pretty(&r).unwrap());
        assert!(!r.song_name.is_empty(), "song detail must resolve");
        assert_eq!(r.song_media_id.len(), 64);
        assert!(r.assets.iter().any(|a| a.kind == "song" && a.ok), "audio must upload");
        assert!(r.assets.iter().any(|a| a.kind == "cover" && a.ok
            && a.path.ends_with(".webp")), "cover must be webp");
        assert!(r.meta_write.is_some() && r.version_write.is_some(), "cloud index written");
    }
}
