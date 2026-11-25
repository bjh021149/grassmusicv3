use sqlx::SqlitePool;

use crate::core::media_id::normalize_for_id;
use crate::entity::media::metadata::{MediaMetadata, MediaMetadataUpsert};

pub struct MetadataRepository;

/// 把用户输入转成 `LIKE` 模式，转义 `%` `_` `\`，避免它们被当成通配符。
fn like_pattern(q: &str) -> String {
    let escaped = q
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{}%", escaped)
}

impl MetadataRepository {
    /// 写入 / 更新一条元数据。
    ///
    /// 两条刻意的规则：
    /// 1. `cover_override` 不在写入列里 —— 它是用户本地选择，任何同步都不该覆盖它。
    /// 2. 冲突更新用 `COALESCE(excluded.x, metadata.x)` —— 这次没提供的字段
    ///    （网易没给年份、批量同步没带简介）不会把上次已有的值清成 NULL。
    pub async fn upsert(pool: &SqlitePool, data: &MediaMetadataUpsert) -> Result<MediaMetadata, sqlx::Error> {
        let mut conn = pool.acquire().await?;
        Self::upsert_conn(&mut *conn, data).await
    }

    pub async fn upsert_conn(conn: &mut sqlx::SqliteConnection, data: &MediaMetadataUpsert) -> Result<MediaMetadata, sqlx::Error> {
        let normalized = normalize_for_id(&data.name);
        sqlx::query_as::<_, MediaMetadata>(
            r#"
            INSERT INTO metadata (
                media_id, type, name, name_normalized, album_name, singer_name,
                album_media_id, singer_media_id, year, description, track_count,
                track_ids, duration_ms, cover_url, extra, updated_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, CURRENT_TIMESTAMP)
            ON CONFLICT(media_id) DO UPDATE SET
                type           = excluded.type,
                name           = excluded.name,
                name_normalized = excluded.name_normalized,
                album_name     = COALESCE(excluded.album_name, metadata.album_name),
                singer_name    = COALESCE(excluded.singer_name, metadata.singer_name),
                album_media_id = COALESCE(excluded.album_media_id, metadata.album_media_id),
                singer_media_id = COALESCE(excluded.singer_media_id, metadata.singer_media_id),
                year           = COALESCE(excluded.year, metadata.year),
                description    = COALESCE(excluded.description, metadata.description),
                track_count    = COALESCE(excluded.track_count, metadata.track_count),
                track_ids      = COALESCE(excluded.track_ids, metadata.track_ids),
                duration_ms    = COALESCE(excluded.duration_ms, metadata.duration_ms),
                cover_url      = COALESCE(excluded.cover_url, metadata.cover_url),
                extra          = COALESCE(excluded.extra, metadata.extra),
                updated_at     = CURRENT_TIMESTAMP
            RETURNING *
            "#,
        )
        .bind(&data.media_id)
        .bind(&data.r#type)
        .bind(&data.name)
        .bind(&normalized)
        .bind(&data.album_name)
        .bind(&data.singer_name)
        .bind(&data.album_media_id)
        .bind(&data.singer_media_id)
        .bind(data.year)
        .bind(&data.description)
        .bind(data.track_count)
        .bind(&data.track_ids)
        .bind(data.duration_ms)
        .bind(&data.cover_url)
        .bind(&data.extra)
        .fetch_one(&mut *conn)
        .await
    }

    pub async fn get(pool: &SqlitePool, media_id: &str) -> Result<Option<MediaMetadata>, sqlx::Error> {
        sqlx::query_as::<_, MediaMetadata>("SELECT * FROM metadata WHERE media_id = ?")
            .bind(media_id)
            .fetch_optional(pool)
            .await
    }

    /// 批量取（用于「置顶/最近播放」等列表补齐名称与封面）。
    /// 传入空列表时直接返回空，避免 `IN ()` 这种非法 SQL。
    pub async fn get_many(pool: &SqlitePool, ids: &[String]) -> Result<Vec<MediaMetadata>, sqlx::Error> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let placeholders = vec!["?"; ids.len()].join(",");
        let sql = format!("SELECT * FROM metadata WHERE media_id IN ({placeholders})");
        let mut q = sqlx::query_as::<_, MediaMetadata>(sqlx::AssertSqlSafe(sql));
        for id in ids {
            q = q.bind(id);
        }
        q.fetch_all(pool).await
    }

    pub async fn exists(pool: &SqlitePool, media_id: &str) -> Result<bool, sqlx::Error> {
        sqlx::query_scalar::<_, i64>("SELECT 1 FROM metadata WHERE media_id = ? LIMIT 1")
            .bind(media_id)
            .fetch_optional(pool)
            .await
            .map(|v| v.is_some())
    }

    /// 按名称模糊搜索。`kind` 为空表示四类都搜。
    pub async fn search(
        pool: &SqlitePool,
        q: &str,
        kind: Option<&str>,
        limit: i64,
    ) -> Result<Vec<MediaMetadata>, sqlx::Error> {
        let pattern = like_pattern(&normalize_for_id(q));
        match kind {
            Some(k) => {
                sqlx::query_as::<_, MediaMetadata>(
                    r#"
                    SELECT * FROM metadata
                    WHERE type = ? AND name_normalized LIKE ? ESCAPE '\'
                    ORDER BY
                        CASE WHEN name_normalized = ? THEN 0 ELSE 1 END,
                        length(name), name
                    LIMIT ?
                    "#,
                )
                .bind(k)
                .bind(&pattern)
                .bind(normalize_for_id(q))
                .bind(limit)
                .fetch_all(pool)
                .await
            }
            None => {
                sqlx::query_as::<_, MediaMetadata>(
                    r#"
                    SELECT * FROM metadata
                    WHERE name_normalized LIKE ? ESCAPE '\'
                    ORDER BY
                        CASE WHEN name_normalized = ? THEN 0 ELSE 1 END,
                        length(name), name
                    LIMIT ?
                    "#,
                )
                .bind(&pattern)
                .bind(normalize_for_id(q))
                .bind(limit)
                .fetch_all(pool)
                .await
            }
        }
    }

    pub async fn list_by_type(
        pool: &SqlitePool,
        kind: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<MediaMetadata>, sqlx::Error> {
        sqlx::query_as::<_, MediaMetadata>(
            "SELECT * FROM metadata WHERE type = ? ORDER BY name_normalized ASC LIMIT ? OFFSET ?",
        )
        .bind(kind)
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await
    }

    /// 设置 / 清除用户本地封面（传 NULL 恢复来源封面）。
    pub async fn set_cover_override(
        pool: &SqlitePool,
        media_id: &str,
        cover: Option<&str>,
    ) -> Result<u64, sqlx::Error> {
        let res = sqlx::query(
            "UPDATE metadata SET cover_override = ?, updated_at = CURRENT_TIMESTAMP WHERE media_id = ?",
        )
        .bind(cover)
        .bind(media_id)
        .execute(pool)
        .await?;
        Ok(res.rows_affected())
    }

    /// 覆写播放列表的有序曲目，并同步曲目数量。
    pub async fn set_playlist_tracks(
        pool: &SqlitePool,
        media_id: &str,
        track_ids: &[String],
    ) -> Result<MediaMetadata, sqlx::Error> {
        let json = serde_json::to_string(track_ids).unwrap_or_else(|_| "[]".to_string());
        sqlx::query_as::<_, MediaMetadata>(
            r#"
            UPDATE metadata
               SET track_ids = ?, track_count = ?, updated_at = CURRENT_TIMESTAMP
             WHERE media_id = ?
            RETURNING *
            "#,
        )
        .bind(json)
        .bind(track_ids.len() as i64)
        .bind(media_id)
        .fetch_one(pool)
        .await
    }

    pub async fn delete(pool: &SqlitePool, media_id: &str) -> Result<u64, sqlx::Error> {
        let res = sqlx::query("DELETE FROM metadata WHERE media_id = ?")
            .bind(media_id)
            .execute(pool)
            .await?;
        Ok(res.rows_affected())
    }
}
