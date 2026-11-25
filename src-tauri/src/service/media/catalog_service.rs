//! 把「正在发生的播放行为」接到 `metadata / version / userdata` 三张表上。
//!
//! 这一层存在的理由：播放链路只认识「路径」，而新模型只认 `media_id`。
//! 中间的翻译（路径 → media_id）必须只做一次，否则每个调用点都会各写一套，
//! 迟早出现「播放计入 A、进度写进 B」这种数据分叉。

use serde_json::Value;
use sqlx::SqlitePool;

use crate::core::media_id::{self, MediaKind};
use crate::entity::media::metadata::MediaMetadataUpsert;
use crate::entity::media::userdata::MediaUserData;
use crate::entity::media::version::MediaVersionUpsert;
use crate::repository::media::metadata_repository::MetadataRepository;
use crate::repository::media::userdata_repository::UserdataRepository;
use crate::repository::media::version_repository::VersionRepository;

/// 一首歌已知的全部信息，来源可以是网易 JSON、本地标签或调用方。
#[derive(Debug, Clone, Default)]
pub struct SongFacts {
    pub name: String,
    pub album_name: String,
    pub singer_name: String,
    pub year: Option<i64>,
    pub duration_ms: Option<i64>,
    pub cover_url: Option<String>,
    pub extra: Option<String>,
    /// 这个「位置」的播放路径；为空表示只登记元数据，不登记版本。
    pub uri: Option<String>,
    pub kind: Option<String>,
    pub format: Option<String>,
    pub bitrate: Option<i64>,
    pub sample_rate: Option<i64>,
    pub size: Option<i64>,
    pub source: Option<String>,
    pub version_label: Option<String>,
}

/// 由路径推断版本类型。
pub fn kind_from_uri(uri: &str) -> &'static str {
    if uri.starts_with("netease://") {
        "netease"
    } else if uri.starts_with("openlist://") {
        "openlist"
    } else if uri.starts_with("http://") || uri.starts_with("https://") {
        "other"
    } else {
        "local"
    }
}

/// 网易 song 对象 → 事实。字段缺失时留空，由上层决定是否可用。
pub fn facts_from_netease_song(song: &Value, uri: Option<String>) -> SongFacts {
    let name = song.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let album_obj = song.get("al").or_else(|| song.get("album")).cloned().unwrap_or_else(|| Value::Null);
    let album_name = album_obj.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let singer_name = song
        .get("ar")
        .or_else(|| song.get("artists"))
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.get("name").and_then(|n| n.as_str()))
                .collect::<Vec<_>>()
                .join(" / ")
        })
        .unwrap_or_default();
    let cover_url = album_obj.get("picUrl").and_then(|v| v.as_str()).map(|s| s.to_string());
    // 网易给的是**毫秒时间戳**，且总是北京时间零点（不是 UTC）。
    // 直接按 UTC 取年，元旦零点发行的专辑会落到上一年
    // （2001-01-01 00:00 +08 = 2000-12-31 16:00 UTC → 2000）。
    // 所以先位移到 UTC+8 再取年；缺失或非正数就不猜。
    let year = album_obj
        .get("publishTime")
        .or_else(|| song.get("publishTime"))
        .and_then(|v| v.as_i64())
        .filter(|t| *t > 0)
        .and_then(|t| chrono::DateTime::from_timestamp(t / 1000 + 8 * 3600, 0))
        .map(|d| chrono::Datelike::year(&d) as i64);
    let duration_ms = song.get("dt").and_then(|v| v.as_i64());

    SongFacts {
        name,
        album_name,
        singer_name,
        year,
        duration_ms,
        cover_url,
        extra: Some(song.to_string()),
        uri,
        kind: None,
        format: None,
        bitrate: None,
        sample_rate: None,
        size: None,
        source: None,
        version_label: None,
    }
}

/// 写入一首歌的全部关联行：歌手、专辑、歌曲，以及（可选）一个版本。
///
/// 返回 `None` 表示没有歌名，无法构成身份 —— 不写空记录。
pub async fn upsert_song(pool: &SqlitePool, facts: &SongFacts) -> Result<Option<String>, sqlx::Error> {
    let mut conn = pool.acquire().await?;
    upsert_song_conn(&mut *conn, facts).await
}

pub async fn upsert_song_conn(conn: &mut sqlx::SqliteConnection, facts: &SongFacts) -> Result<Option<String>, sqlx::Error> {
    if facts.name.trim().is_empty() {
        return Ok(None);
    }

    let singer_id = if facts.singer_name.trim().is_empty() {
        None
    } else {
        let id = media_id::singer_id(&facts.singer_name);
        MetadataRepository::upsert_conn(
            &mut *conn,
            &MediaMetadataUpsert {
                media_id: id.clone(),
                r#type: MediaKind::Singer.as_str().to_string(),
                name: facts.singer_name.clone(),
                cover_url: None,
                extra: None,
                ..Default::default()
            },
        )
        .await?;
        Some(id)
    };

    let album_id = if facts.album_name.trim().is_empty() {
        None
    } else {
        let id = media_id::album_id(&facts.album_name, &facts.singer_name);
        MetadataRepository::upsert_conn(
            &mut *conn,
            &MediaMetadataUpsert {
                media_id: id.clone(),
                r#type: MediaKind::Album.as_str().to_string(),
                name: facts.album_name.clone(),
                singer_name: Some(facts.singer_name.clone()),
                singer_media_id: singer_id.clone(),
                year: facts.year,
                cover_url: facts.cover_url.clone(),
                ..Default::default()
            },
        )
        .await?;
        Some(id)
    };

    let song_id = media_id::song_id(&facts.name, &facts.album_name, &facts.singer_name);
    MetadataRepository::upsert_conn(
        &mut *conn,
        &MediaMetadataUpsert {
            media_id: song_id.clone(),
            r#type: MediaKind::Song.as_str().to_string(),
            name: facts.name.clone(),
            album_name: Some(facts.album_name.clone()),
            singer_name: Some(facts.singer_name.clone()),
            album_media_id: album_id,
            singer_media_id: singer_id,
            year: facts.year,
            duration_ms: facts.duration_ms,
            cover_url: facts.cover_url.clone(),
            extra: facts.extra.clone(),
            ..Default::default()
        },
    )
    .await?;

    if let Some(uri) = facts.uri.as_deref().filter(|u| !u.trim().is_empty()) {
        VersionRepository::add_conn(
            &mut *conn,
            &MediaVersionUpsert {
                media_id: song_id.clone(),
                uri: uri.to_string(),
                kind: facts.kind.clone().unwrap_or_else(|| kind_from_uri(uri).to_string()),
                format: facts.format.clone(),
                bitrate: facts.bitrate,
                sample_rate: facts.sample_rate,
                size: facts.size,
                duration_ms: facts.duration_ms,
                source: facts.source.clone(),
                version_label: facts.version_label.clone(),
                is_primary: false,
            },
        )
        .await?;
    }

    Ok(Some(song_id))
}

/// 路径 → media_id。路径不认识时返回 `None`。
///
/// 顺序（越靠前越便宜，也越准）：
/// 1. `version.uri` 命中 —— 已经登记过；
/// 2. 本地库 `library_cache` 有这条路径 —— 用文件标签现场补登记；
/// 3. 云端歌单缓存 `playlist_source_tracks` 有这条路径 —— 用缓存的 song JSON 补登记；
/// 4. 都没有 —— 不猜，返回空。
///
/// 这样「播放」永远是唯一的入库触发点：听过一次的曲目才有目录行，
/// 曲库不会被没播过的歌塞满。
pub async fn ensure_for_path(pool: &SqlitePool, path: &str) -> Result<Option<String>, sqlx::Error> {
    if path.trim().is_empty() {
        return Ok(None);
    }
    if let Some(v) = VersionRepository::find_by_uri(pool, path).await? {
        let _ = VersionRepository::touch(pool, v.id).await;
        return Ok(Some(v.media_id));
    }

    #[derive(sqlx::FromRow)]
    struct CacheRow {
        title: Option<String>,
        artist: Option<String>,
        album: Option<String>,
        year: Option<String>,
        duration: Option<f64>,
        audio_format: Option<String>,
        bitrate: Option<i64>,
        sample_rate: Option<i64>,
        file_size: Option<i64>,
        thumbnail_path: Option<String>,
    }

    let row = sqlx::query_as::<_, CacheRow>(
        r#"
        SELECT title, artist, album, year, duration, audio_format,
               bitrate, sample_rate, file_size, thumbnail_path
          FROM library_cache
         WHERE path = ?
        "#,
    )
    .bind(path)
    .fetch_optional(pool)
    .await?;

    if let Some(row) = row {
        if let Some(title) = row.title.clone().filter(|t| !t.trim().is_empty()) {
            let facts = SongFacts {
                name: title,
                album_name: row.album.unwrap_or_default(),
                singer_name: row.artist.unwrap_or_default(),
                year: row
                    .year
                    .as_deref()
                    .and_then(|y| y.get(0..4))
                    .and_then(|y| y.parse::<i64>().ok())
                    .filter(|y| *y > 0),
                duration_ms: row.duration.map(|d| (d * 1000.0).round() as i64),
                cover_url: row.thumbnail_path,
                extra: None,
                uri: Some(path.to_string()),
                kind: Some("local".to_string()),
                format: row.audio_format,
                bitrate: row.bitrate,
                sample_rate: row.sample_rate,
                size: row.file_size,
                source: None,
                version_label: None,
            };
            return upsert_song(pool, &facts).await;
        }
    }

    // 3. 云端歌单曲目：`playlist_source_tracks` 里存了完整 song JSON。
    //    播放网易曲目时走这条 —— 不打网络请求，也不要求先批量入库。
    let extra = sqlx::query_scalar::<_, Option<String>>(
        "SELECT extra FROM playlist_source_tracks WHERE path = ? LIMIT 1",
    )
    .bind(path)
    .fetch_optional(pool)
    .await?
    .flatten();

    if let Some(extra) = extra {
        if let Ok(song) = serde_json::from_str::<Value>(&extra) {
            let facts = facts_from_netease_song(&song, Some(path.to_string()));
            return upsert_song(pool, &facts).await;
        }
    }

    Ok(None)
}

/// 播放计数：路径 → media_id → `userdata.play_count += 1`。
pub async fn record_play_for_path(
    pool: &SqlitePool,
    path: &str,
    profil_id: i64,
) -> Option<MediaUserData> {
    let media_id = ensure_for_path(pool, path).await.ok().flatten()?;
    UserdataRepository::record_play(pool, &media_id, profil_id).await.ok().flatten()
}

/// 播放进度：路径 → media_id → `userdata.position_ms`。
///
/// 失败全部吞掉：进度不是播放的前置条件，写不进去也不该影响听歌。
pub async fn save_progress_for_path(
    pool: &SqlitePool,
    path: &str,
    profil_id: i64,
    position_ms: i64,
    duration_ms: Option<i64>,
    listened_ms: i64,
) -> Option<MediaUserData> {
    let media_id = ensure_for_path(pool, path).await.ok().flatten()?;
    UserdataRepository::save_progress(pool, &media_id, profil_id, position_ms, duration_ms, listened_ms)
        .await
        .ok()
        .flatten()
}

/// 浏览计数（打开歌单/专辑详情用）。
pub async fn record_view(pool: &SqlitePool, media_id: &str, profil_id: i64) -> Option<MediaUserData> {
    UserdataRepository::record_view(pool, media_id, profil_id).await.ok().flatten()
}

/// 登记 / 刷新一个播放列表。
///
/// 曲目数量由 `track_ids` 的长度决定 —— 不再单独传数字。
/// 传两个来源（手填数量和实际条目）迟早会不一致，而 `track_count` 一旦
/// 和 `track_ids` 打架，列表页显示的数量就是假的。
pub async fn upsert_playlist(
    pool: &SqlitePool,
    name: &str,
    description: Option<String>,
    cover_url: Option<String>,
    track_ids: &[String],
) -> Result<crate::entity::media::metadata::MediaMetadata, sqlx::Error> {
    MetadataRepository::upsert(
        pool,
        &MediaMetadataUpsert {
            media_id: media_id::playlist_id(name),
            r#type: MediaKind::Playlist.as_str().to_string(),
            name: name.to_string(),
            description,
            cover_url,
            track_count: Some(track_ids.len() as i64),
            track_ids: Some(serde_json::to_string(track_ids).unwrap_or_else(|_| "[]".into())),
            ..Default::default()
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn song(publish: Option<i64>) -> Value {
        let mut al = json!({ "name": "华纳廿三周年纪念精选系列 - Beyond" });
        if let Some(p) = publish {
            al["publishTime"] = json!(p);
        }
        json!({
            "id": 1,
            "name": "海阔天空",
            "ar": [{ "name": "Beyond" }],
            "al": al,
            "dt": 239560
        })
    }

    #[test]
    fn publish_time_is_seconds_to_year() {
        // 2008-10-14 北京时间（1223913600000 ms）。
        assert_eq!(facts_from_netease_song(&song(Some(1_223_913_600_000)), None).year, Some(2008));
        // 你截图里的那张：999273600000 ms = 北京 2001-09-01。
        assert_eq!(facts_from_netease_song(&song(Some(999_273_600_000)), None).year, Some(2001));
    }

    #[test]
    fn publish_time_at_new_year_keeps_the_beijing_year() {
        // 北京 2001-01-01 00:00 = 978278400000 ms；按 UTC 取年会错成 2000。
        assert_eq!(facts_from_netease_song(&song(Some(978_278_400_000)), None).year, Some(2001));
    }

    #[test]
    fn missing_publish_time_is_none() {
        assert_eq!(facts_from_netease_song(&song(None), None).year, None);
        assert_eq!(facts_from_netease_song(&song(Some(0)), None).year, None);
    }

    #[tokio::test]
    async fn local_and_openlist_same_song_generate_different_versions() {
        let pool = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./SQL/").run(&pool).await.unwrap();

        let local_facts = SongFacts {
            name: "可爱女人".into(),
            album_name: "JAY".into(),
            singer_name: "周杰伦".into(),
            uri: Some(r"E:\2000.周杰伦.JAY\01.可爱女人.flac".into()),
            kind: Some("local".into()),
            format: Some("FLAC".into()),
            version_label: Some("FLAC".into()),
            ..Default::default()
        };
        let openlist_facts = SongFacts {
            name: "可爱女人".into(),
            album_name: "JAY".into(),
            singer_name: "周杰伦".into(),
            uri: Some("openlist://sync/2000.周杰伦.JAY/01.可爱女人.flac".into()),
            kind: Some("openlist".into()),
            format: Some("FLAC".into()),
            version_label: Some("FLAC".into()),
            ..Default::default()
        };

        let media_id1 = upsert_song(&pool, &local_facts).await.unwrap();
        let media_id2 = upsert_song(&pool, &openlist_facts).await.unwrap();

        // 统一媒体目录：相同歌曲生成同一个 media_id
        assert_eq!(media_id1, media_id2);
        let mid = media_id1.expect("media_id must be generated");

        // 但在 version 表中登记为 2 条不同 version 记录（local 与 openlist）
        let versions = VersionRepository::list_for(&pool, &mid).await.unwrap();
        assert_eq!(versions.len(), 2);
        let kinds: Vec<String> = versions.into_iter().map(|v| v.kind).collect();
        assert!(kinds.contains(&"local".to_string()));
        assert!(kinds.contains(&"openlist".to_string()));
    }
}
