use sqlx::SqlitePool;

use crate::entity::media::userdata::{MediaUserData, MediaUserDataStats};
use crate::repository::media::metadata_repository::MetadataRepository;

pub struct UserdataRepository;

impl UserdataRepository {
    /// 读取某用户对某个 media 的行为数据。
    pub async fn get(
        pool: &SqlitePool,
        media_id: &str,
        profil_id: i64,
    ) -> Result<Option<MediaUserData>, sqlx::Error> {
        sqlx::query_as::<_, MediaUserData>(
            "SELECT * FROM userdata WHERE media_id = ? AND profil_id = ?",
        )
        .bind(media_id)
        .bind(profil_id)
        .fetch_optional(pool)
        .await
    }

    /// 记一次「浏览」。
    ///
    /// 元数据不存在时返回 `Ok(None)` 而不是报外键错 ——
    /// 浏览统计不是关键数据，不该让打开页面失败。
    pub async fn record_view(
        pool: &SqlitePool,
        media_id: &str,
        profil_id: i64,
    ) -> Result<Option<MediaUserData>, sqlx::Error> {
        if !MetadataRepository::exists(pool, media_id).await? {
            return Ok(None);
        }
        sqlx::query_as::<_, MediaUserData>(
            r#"
            INSERT INTO userdata (media_id, profil_id, view_count, first_viewed_at, last_viewed_at)
            VALUES (?, ?, 1, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
            ON CONFLICT(media_id, profil_id) DO UPDATE SET
                view_count      = userdata.view_count + 1,
                first_viewed_at = COALESCE(userdata.first_viewed_at, CURRENT_TIMESTAMP),
                last_viewed_at  = CURRENT_TIMESTAMP
            RETURNING *
            "#,
        )
        .bind(media_id)
        .bind(profil_id)
        .fetch_optional(pool)
        .await
    }

    /// 记一次「播放」。
    pub async fn record_play(
        pool: &SqlitePool,
        media_id: &str,
        profil_id: i64,
    ) -> Result<Option<MediaUserData>, sqlx::Error> {
        if !MetadataRepository::exists(pool, media_id).await? {
            return Ok(None);
        }
        sqlx::query_as::<_, MediaUserData>(
            r#"
            INSERT INTO userdata (media_id, profil_id, play_count, first_played_at, last_played_at)
            VALUES (?, ?, 1, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
            ON CONFLICT(media_id, profil_id) DO UPDATE SET
                play_count      = userdata.play_count + 1,
                first_played_at = COALESCE(userdata.first_played_at, CURRENT_TIMESTAMP),
                last_played_at  = CURRENT_TIMESTAMP
            RETURNING *
            "#,
        )
        .bind(media_id)
        .bind(profil_id)
        .fetch_optional(pool)
        .await
    }

    /// 保存播放进度，并把这一段的收听时长累加进 `total_listen_ms`。
    ///
    /// `listened_ms` 是「这次上报新听的时长」，不是累计值 —— 由调用方算增量，
    /// 否则每次上报都把总时长覆盖成当前进度，长曲会重复计数。
    pub async fn save_progress(
        pool: &SqlitePool,
        media_id: &str,
        profil_id: i64,
        position_ms: i64,
        duration_ms: Option<i64>,
        listened_ms: i64,
    ) -> Result<Option<MediaUserData>, sqlx::Error> {
        if !MetadataRepository::exists(pool, media_id).await? {
            return Ok(None);
        }
        let listened = listened_ms.max(0);
        sqlx::query_as::<_, MediaUserData>(
            r#"
            INSERT INTO userdata (
                media_id, profil_id, position_ms, duration_ms,
                progress_updated_at, total_listen_ms
            ) VALUES (?, ?, ?, ?, CURRENT_TIMESTAMP, ?)
            ON CONFLICT(media_id, profil_id) DO UPDATE SET
                position_ms         = excluded.position_ms,
                duration_ms         = COALESCE(excluded.duration_ms, userdata.duration_ms),
                total_listen_ms     = userdata.total_listen_ms + excluded.total_listen_ms,
                progress_updated_at = CURRENT_TIMESTAMP
            RETURNING *
            "#,
        )
        .bind(media_id)
        .bind(profil_id)
        .bind(position_ms.max(0))
        .bind(duration_ms)
        .bind(listened)
        .fetch_optional(pool)
        .await
    }

    /// 该用户最常播的 media（`play_count > 0`）。
    pub async fn top_played(
        pool: &SqlitePool,
        profil_id: i64,
        limit: i64,
    ) -> Result<Vec<MediaUserData>, sqlx::Error> {
        sqlx::query_as::<_, MediaUserData>(
            r#"
            SELECT * FROM userdata
             WHERE profil_id = ? AND play_count > 0
             ORDER BY play_count DESC, last_played_at DESC
             LIMIT ?
            "#,
        )
        .bind(profil_id)
        .bind(limit)
        .fetch_all(pool)
        .await
    }

    pub async fn recent_played(
        pool: &SqlitePool,
        profil_id: i64,
        limit: i64,
    ) -> Result<Vec<MediaUserData>, sqlx::Error> {
        sqlx::query_as::<_, MediaUserData>(
            "SELECT * FROM userdata WHERE profil_id = ? AND last_played_at IS NOT NULL \
             ORDER BY last_played_at DESC LIMIT ?",
        )
        .bind(profil_id)
        .bind(limit)
        .fetch_all(pool)
        .await
    }

    pub async fn recent_viewed(
        pool: &SqlitePool,
        profil_id: i64,
        limit: i64,
    ) -> Result<Vec<MediaUserData>, sqlx::Error> {
        sqlx::query_as::<_, MediaUserData>(
            "SELECT * FROM userdata WHERE profil_id = ? AND last_viewed_at IS NOT NULL \
             ORDER BY last_viewed_at DESC LIMIT ?",
        )
        .bind(profil_id)
        .bind(limit)
        .fetch_all(pool)
        .await
    }

    pub async fn stats(pool: &SqlitePool, profil_id: i64) -> Result<MediaUserDataStats, sqlx::Error> {
        let (tracked, views, plays, listen): (i64, i64, i64, i64) = sqlx::query_as(
            r#"
            SELECT COUNT(*),
                   COALESCE(SUM(view_count), 0),
                   COALESCE(SUM(play_count), 0),
                   COALESCE(SUM(total_listen_ms), 0)
              FROM userdata
             WHERE profil_id = ?
            "#,
        )
        .bind(profil_id)
        .fetch_one(pool)
        .await?;

        let last_played_media_id = sqlx::query_scalar::<_, String>(
            "SELECT media_id FROM userdata WHERE profil_id = ? AND last_played_at IS NOT NULL \
             ORDER BY last_played_at DESC LIMIT 1",
        )
        .bind(profil_id)
        .fetch_optional(pool)
        .await?;

        Ok(MediaUserDataStats {
            tracked,
            total_views: views,
            total_plays: plays,
            total_listen_ms: listen,
            last_played_media_id,
        })
    }

    /// 清除某用户对某个 media 的行为数据（「忘记这首歌」）。
    pub async fn clear(pool: &SqlitePool, media_id: &str, profil_id: i64) -> Result<u64, sqlx::Error> {
        let res = sqlx::query("DELETE FROM userdata WHERE media_id = ? AND profil_id = ?")
            .bind(media_id)
            .bind(profil_id)
            .execute(pool)
            .await?;
        Ok(res.rows_affected())
    }
}
