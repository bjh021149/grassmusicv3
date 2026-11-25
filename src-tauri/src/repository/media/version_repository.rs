use sqlx::SqlitePool;

use crate::entity::media::version::{MediaVersion, MediaVersionUpsert};

pub struct VersionRepository;

impl VersionRepository {
    /// 登记一个版本（同一 `media_id` + `uri` 幂等）。
    ///
    /// 「谁是主版本」单独算，不交给 upsert：
    /// - 显式要求 primary 时，清掉同曲其它 primary；
    /// - 该曲一个 primary 都没有时，这一行自动成为 primary。
    /// 这样即使网易/本地两条链路先后写入，也始终只有一个主版本。
    pub async fn add(pool: &SqlitePool, data: &MediaVersionUpsert) -> Result<MediaVersion, sqlx::Error> {
        let mut tx = pool.begin().await?;
        let row = Self::add_conn(&mut *tx, data).await?;
        tx.commit().await?;
        Ok(row)
    }

    pub async fn add_conn(conn: &mut sqlx::SqliteConnection, data: &MediaVersionUpsert) -> Result<MediaVersion, sqlx::Error> {
        let row = sqlx::query_as::<_, MediaVersion>(
            r#"
            INSERT INTO "version" (
                media_id, uri, kind, format, bitrate, sample_rate, size,
                duration_ms, source, version_label, is_primary, last_seen_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, CURRENT_TIMESTAMP)
            ON CONFLICT(media_id, uri) DO UPDATE SET
                kind          = excluded.kind,
                format        = COALESCE(excluded.format, "version".format),
                bitrate       = COALESCE(excluded.bitrate, "version".bitrate),
                sample_rate   = COALESCE(excluded.sample_rate, "version".sample_rate),
                size          = COALESCE(excluded.size, "version".size),
                duration_ms   = COALESCE(excluded.duration_ms, "version".duration_ms),
                source        = COALESCE(excluded.source, "version".source),
                version_label = COALESCE(excluded.version_label, "version".version_label),
                last_seen_at  = CURRENT_TIMESTAMP
            RETURNING *
            "#,
        )
        .bind(&data.media_id)
        .bind(&data.uri)
        .bind(&data.kind)
        .bind(&data.format)
        .bind(data.bitrate)
        .bind(data.sample_rate)
        .bind(data.size)
        .bind(data.duration_ms)
        .bind(&data.source)
        .bind(&data.version_label)
        .fetch_one(&mut *conn)
        .await?;

        let has_primary = sqlx::query_scalar::<_, i64>(
            "SELECT 1 FROM \"version\" WHERE media_id = ? AND is_primary = 1 LIMIT 1",
        )
        .bind(&data.media_id)
        .fetch_optional(&mut *conn)
        .await?
        .is_some();

        let row = if data.is_primary || !has_primary {
            sqlx::query("UPDATE \"version\" SET is_primary = 0 WHERE media_id = ? AND id <> ?")
                .bind(&data.media_id)
                .bind(row.id)
                .execute(&mut *conn)
                .await?;
            sqlx::query_as::<_, MediaVersion>("UPDATE \"version\" SET is_primary = 1 WHERE id = ? RETURNING *")
                .bind(row.id)
                .fetch_one(&mut *conn)
                .await?
        } else {
            row
        };

        Ok(row)
    }

    pub async fn list_for(pool: &SqlitePool, media_id: &str) -> Result<Vec<MediaVersion>, sqlx::Error> {
        sqlx::query_as::<_, MediaVersion>(
            "SELECT * FROM \"version\" WHERE media_id = ? ORDER BY is_primary DESC, id ASC",
        )
        .bind(media_id)
        .fetch_all(pool)
        .await
    }

    /// 播放时只有路径，靠 `uri` 反查「这是哪首歌的哪个版本」。
    pub async fn find_by_uri(pool: &SqlitePool, uri: &str) -> Result<Option<MediaVersion>, sqlx::Error> {
        sqlx::query_as::<_, MediaVersion>(
            "SELECT * FROM \"version\" WHERE uri = ? ORDER BY is_primary DESC, id ASC LIMIT 1",
        )
        .bind(uri)
        .fetch_optional(pool)
        .await
    }

    pub async fn get(pool: &SqlitePool, id: i64) -> Result<Option<MediaVersion>, sqlx::Error> {
        sqlx::query_as::<_, MediaVersion>("SELECT * FROM \"version\" WHERE id = ?")
            .bind(id)
            .fetch_optional(pool)
            .await
    }

    /// 某首歌当前的版本数量。
    ///
    /// 生产代码里暂时只有「批量统计 / 排查」会用到，界面还没接；
    /// 测试依赖它断言「重复登记同一个 uri 不会多出版本」，所以保留。
    #[cfg_attr(not(test), allow(dead_code))]
    pub async fn count_for(pool: &SqlitePool, media_id: &str) -> Result<i64, sqlx::Error> {
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM \"version\" WHERE media_id = ?")
            .bind(media_id)
            .fetch_one(pool)
            .await
    }

    /// 指定主版本（切「播放哪一个位置」）。
    pub async fn set_primary(pool: &SqlitePool, id: i64) -> Result<Option<MediaVersion>, sqlx::Error> {
        let Some(row) = Self::get(pool, id).await? else {
            return Ok(None);
        };
        let mut tx = pool.begin().await?;
        sqlx::query("UPDATE \"version\" SET is_primary = 0 WHERE media_id = ? AND id <> ?")
            .bind(&row.media_id)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        let updated = sqlx::query_as::<_, MediaVersion>("UPDATE \"version\" SET is_primary = 1 WHERE id = ? RETURNING *")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(Some(updated))
    }

    /// 删除一个版本；若删的是主版本，顺位提升同曲剩下的第一行，
    /// 避免「歌还在，但没有可播版本」这种悬空状态。
    pub async fn remove(pool: &SqlitePool, id: i64) -> Result<bool, sqlx::Error> {
        let Some(row) = Self::get(pool, id).await? else {
            return Ok(false);
        };
        let mut tx = pool.begin().await?;
        sqlx::query("DELETE FROM \"version\" WHERE id = ?").bind(id).execute(&mut *tx).await?;
        if row.is_primary == 1 {
            sqlx::query(
                "UPDATE \"version\" SET is_primary = 1 WHERE id = (SELECT id FROM \"version\" WHERE media_id = ? ORDER BY id ASC LIMIT 1)",
            )
            .bind(&row.media_id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(true)
    }

    /// 播放命中后刷新「这个位置还在」的时间戳。
    pub async fn touch(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
        sqlx::query("UPDATE \"version\" SET last_seen_at = CURRENT_TIMESTAMP WHERE id = ?")
            .bind(id)
            .execute(pool)
            .await?;
        Ok(())
    }
}
