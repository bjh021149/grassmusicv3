use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use tauri::State;
use crate::repository::library::library_files_repository::LibraryFilesRepository;

use crate::core::audio_lyrics::{lrclib_client, sidecar};
use crate::entity::audio_lyrics::lyrics::{Lyrics, LyricsSource, LyricsUpsert};
use crate::musicapi::lyric::{parse_lrc, LyricLine};
use crate::repository::audio_lyrics::lyrics_repository::LyricsRepository;
use crate::repository::library::library_track_repository::LibraryTrackRepository;
use crate::state::AppState;

/// Récupère le `library_files.id` d'un chemin sans décoder l'entité LibraryFile
/// complète (qui a un champ `modified_at` parfois stocké en INTEGER mais déclaré
/// en `Option<String>` dans l'entity → conflit de décodage).
async fn find_file_id_by_path(
    pool: &sqlx::SqlitePool,
    path: &str,
) -> Result<Option<String>, sqlx::Error> {
    LibraryFilesRepository::find_id_by_path(pool, path).await
}

/// 歌词的对外形状：`Lyrics` 原样平铺 + 解析好的行。
///
/// 为什么不把 `lines` 塞进 `Lyrics`：那是 sqlx 的 `FromRow` 目标，`lyrics` 表
/// 没有这一列，加字段就得让整条读库路径跟着变。这里只是**出口**多一个字段，
/// 前端拿到的 JSON 是扁平的（`#[serde(flatten)]`），形状仍然是「歌词 + 行」。
#[derive(Debug, Clone, serde::Serialize)]
pub struct LyricsPayload {
    #[serde(flatten)]
    base: Lyrics,
    lines: Vec<LyricLine>,
}

/// 组装出口数据：没给行就用 `synced` 现解一次，保证前端永远拿到行。
fn payload(base: Lyrics, lines: Vec<LyricLine>) -> LyricsPayload {
    let lines = if lines.is_empty() {
        base.synced.as_deref().map(|s| parse_lrc(s, 0)).unwrap_or_default()
    } else {
        lines
    };
    LyricsPayload { base, lines }
}

/// 网易在线曲目的歌词不写库：`lyrics.track_id` 带 library_tracks 外键，
/// 而 `netease://<id>/<titre>` 是逻辑路径，不是库里的 track id。进程内缓存即可。
static NETEASE_LYRICS: OnceLock<Mutex<HashMap<String, LyricsPayload>>> = OnceLock::new();

fn netease_cache() -> &'static Mutex<HashMap<String, LyricsPayload>> {
    NETEASE_LYRICS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Lyrics are account-independent, but the old account's cached payloads
/// must not outlive a credential change (e.g. a different Netease endpoint).
pub fn clear_netease_lyrics() {
    netease_cache().lock().unwrap_or_else(|e| e.into_inner()).clear();
}

fn netease_song_id(path: &str) -> Option<&str> {
    let rest = path.strip_prefix(crate::core::remote::NETEASE_SCHEME)?;
    let id = rest.split('/').next()?;
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())).then_some(id)
}

async fn netease_lyrics(path: &str) -> Result<Option<LyricsPayload>, String> {
    let Some(id) = netease_song_id(path) else { return Ok(None) };
    if let Some(cached) = netease_cache().lock().unwrap_or_else(|e| e.into_inner()).get(path).cloned() {
        return Ok(Some(cached));
    }

    let response = crate::musicapi::commands::netease_client().lyric_new(id).await?;
    let parsed = crate::musicapi::lyric::parse_lyric_response(&response, 0);
    let synced = if parsed.lrc.has_content {
        Some(parsed.lrc.raw)
    } else if parsed.tlyric.has_content {
        Some(parsed.tlyric.raw)
    } else {
        None
    };
    // 行用 yrc 的：行时间比 lrc 更准，且每个字带 `(start,duration)`，
    // 播放器据此做半字填充。没有 yrc 才退回 lrc 行。
    // 两份行都已由 `parse_lyric_response` 贴好 `tlyric` 译文，前端直接渲染副行。
    let lines = if parsed.yrc.has_content {
        parsed.yrc.lines
    } else {
        parsed.lrc.lines
    };
    let lyrics = Lyrics {
        track_id: path.to_string(),
        plain: None,
        synced,
        source: LyricsSource::Netease,
        fetched_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64,
        lrclib_id: None,
    };
    let out = payload(lyrics, lines);
    netease_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(path.to_string(), out.clone());
    Ok(Some(out))
}

/// Récupère les paroles d'un morceau via son chemin de fichier audio.
///
/// On accepte le `path` plutôt qu'un track_id parce que le player garde
/// le `path` en référence stable, alors que `trackId` côté front correspond
/// au queueId (pas à `library_tracks.id`).
///
/// Cascade :
/// 1. Lookup library_files via path → file_id
/// 2. Lookup library_tracks via file_id → métadonnées + library_track_id
/// 3. Cache DB (renvoyé tel quel même si partiel ou "none")
/// 4. Sidecar `.lrc` à côté du fichier
/// 5. Morceau d'un serveur : ses paroles
/// 6. LRCLIB en ligne
/// 7. Sinon → marque `source=none` pour ne pas re-spammer
#[tauri::command]
pub async fn get_lyrics(
    state: State<'_, AppState>,
    path: String,
) -> Result<Option<LyricsPayload>, String> {
    get_lyrics_impl(state.inner(), &path).await
}

/// 歌词出口的唯一收口：**保证 `lines` 已填好**。
///
/// 前端只负责渲染，不该再自己把 `synced` 解析一遍 —— 网易曲目拿到的是
/// yrc 的逐字行，本地 LRC 也在这里统一解析，两条路走同一个形状。
async fn get_lyrics_impl(state: &AppState, path: &str) -> Result<Option<LyricsPayload>, String> {
    load_lyrics(state, path).await
}

async fn load_lyrics(state: &AppState, path: &str) -> Result<Option<LyricsPayload>, String> {
    // 0. Morceau en ligne : pas de fichier en base, on demande ses paroles au service.
    if let Some(found) = netease_lyrics(&path).await? {
        return Ok(Some(found));
    }

    // 1. Lookup file_id via path (requête scalaire)
    let file_id = find_file_id_by_path(&state.pool, &path)
        .await
        .map_err(|e| format!("DB error : {}", e))?
        .ok_or_else(|| format!("File not found in database / 数据库中未找到文件: {path}"))?;

    // 2. Lookup track via file_id
    let track = LibraryTrackRepository::find_track_view_by_file_id(&state.pool, &file_id)
        .await
        .map_err(|e| format!("DB error : {}", e))?
        .ok_or_else(|| format!("Track not found for this file / 未找到此文件的曲目记录: {path}"))?;

    let track_id = track.id.clone();

    // 3. Cache DB
    if let Ok(Some(cached)) = LyricsRepository::find_by_track_id(&state.pool, &track_id).await {
        return Ok(Some(payload(cached, Vec::new())));
    }

    // 4. Sidecar .lrc
    if let Some(lrc) = sidecar::read_sidecar_lrc(&track.path) {
        let synced = if sidecar::has_synced_timestamps(&lrc) {
            Some(lrc.clone())
        } else {
            None
        };
        let plain = if synced.is_none() { Some(lrc) } else { None };

        let saved = LyricsRepository::upsert(
            &state.pool,
            LyricsUpsert {
                track_id: track_id.clone(),
                plain,
                synced,
                source: LyricsSource::Sidecar,
                lrclib_id: None,
            },
        )
        .await
        .map_err(|e| format!("DB upsert error : {}", e))?;

        return Ok(Some(payload(saved, Vec::new())));
    }

    let artist = track.artist.unwrap_or_default();
    let title = track.title.clone();

    // 5. Morceau d'un serveur : ses paroles (intégrées aux fichiers ou .lrc posés à côté, là-bas).
    if let Some(found) = crate::service::external_server::track_service::server_lyrics(&state.pool, &path, &artist, &title).await {
        let saved = LyricsRepository::upsert(
            &state.pool,
            LyricsUpsert { track_id: track_id.clone(), plain: found.plain, synced: found.synced, source: LyricsSource::Server, lrclib_id: None },
        )
        .await
        .map_err(|e| format!("DB upsert error : {}", e))?;
        return Ok(Some(payload(saved, Vec::new())));
    }

    // 6. LRCLIB
    let album = track.album;
    let duration = track.duration.unwrap_or(0.0).round() as u32;

    if artist.is_empty() || title.is_empty() {
        let _ = LyricsRepository::mark_not_found(&state.pool, &track_id).await;
        return Ok(None);
    }

    match lrclib_client::fetch_lyrics(&artist, &title, album.as_deref(), duration).await {
        Ok(Some(resp)) => {
            let saved = LyricsRepository::upsert(
                &state.pool,
                LyricsUpsert {
                    track_id: track_id.clone(),
                    plain: resp.plain_lyrics,
                    synced: resp.synced_lyrics,
                    source: LyricsSource::Lrclib,
                    lrclib_id: resp.id,
                },
            )
            .await
            .map_err(|e| format!("DB upsert error : {}", e))?;

            Ok(Some(payload(saved, Vec::new())))
        }
        Ok(None) => {
            let _ = LyricsRepository::mark_not_found(&state.pool, &track_id).await;
            Ok(None)
        }
        Err(e) => {
            log::warn!("LRCLIB fetch failed for {}: {}", path, e);
            Err(e)
        }
    }
}

/// Force un re-fetch en supprimant le cache puis en relançant `get_lyrics`.
#[tauri::command]
pub async fn refresh_lyrics(
    state: State<'_, AppState>,
    path: String,
) -> Result<Option<LyricsPayload>, String> {
    if netease_song_id(&path).is_some() {
        netease_cache().lock().unwrap_or_else(|e| e.into_inner()).remove(&path);
        return get_lyrics_impl(state.inner(), &path).await;
    }

    // On a besoin du track_id pour delete : même lookup que get_lyrics
    let file_id = find_file_id_by_path(&state.pool, &path)
        .await
        .map_err(|e| format!("DB error : {}", e))?
        .ok_or_else(|| format!("File not found in database / 数据库中未找到文件: {path}"))?;

    let track = LibraryTrackRepository::find_track_view_by_file_id(&state.pool, &file_id)
        .await
        .map_err(|e| format!("DB error : {}", e))?
        .ok_or_else(|| format!("Track not found for this file / 未找到此文件的曲目记录: {path}"))?;

    LyricsRepository::delete_by_track_id(&state.pool, &track.id)
        .await
        .map_err(|e| format!("DB delete error : {}", e))?;

    get_lyrics(state, path).await
}
