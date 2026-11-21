//! 三张表的真实迁移 + 往返测试。
//!
//! 全部跑 `sqlx::migrate!("./SQL/")`，也就是说这些测试一旦通过，
//! 就证明迁移文件本身能在空库上完整执行，而不只是「SQL 看着对」。

use sqlx::sqlite::SqlitePoolOptions;
use sqlx::SqlitePool;

use crate::core::media_id;
use crate::entity::media::metadata::MediaMetadataUpsert;
use crate::entity::media::version::MediaVersionUpsert;
use crate::repository::media::metadata_repository::MetadataRepository;
use crate::repository::media::userdata_repository::UserdataRepository;
use crate::repository::media::version_repository::VersionRepository;
use crate::service::media::catalog_service;

/// `:memory:` 每个连接都是一个独立库，所以必须限制成 1 条连接。
async fn pool() -> SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("open memory sqlite");
    sqlx::migrate!("./SQL/").run(&pool).await.expect("migrations");
    pool
}

fn song(name: &str, album: &str, singer: &str) -> MediaMetadataUpsert {
    MediaMetadataUpsert {
        media_id: media_id::song_id(name, album, singer),
        r#type: "song".to_string(),
        name: name.to_string(),
        album_name: Some(album.to_string()),
        singer_name: Some(singer.to_string()),
        ..Default::default()
    }
}

#[tokio::test]
async fn migration_creates_the_three_tables() {
    let p = pool().await;
    let names: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name IN ('metadata','version','userdata')",
    )
    .fetch_all(&p)
    .await
    .unwrap();
    for expected in ["metadata", "version", "userdata"] {
        assert!(names.iter().any(|n| n == expected), "缺表: {expected}");
    }
}

#[tokio::test]
async fn metadata_upsert_keeps_local_state_and_never_nulls_out() {
    let p = pool().await;
    let mut row = song("稻香", "魔杰座", "周杰伦");
    row.year = Some(2008);
    row.cover_url = Some("https://cdn/a.jpg".into());
    let first = MetadataRepository::upsert(&p, &row).await.unwrap();

    // 用户换了本地封面
    MetadataRepository::set_cover_override(&p, &first.media_id, Some("/local/b.jpg"))
        .await
        .unwrap();

    // 第二次同步只带歌名（没带年份/封面）
    let mut sparse = song("稻香", "魔杰座", "周杰伦");
    sparse.year = None;
    sparse.cover_url = None;
    let second = MetadataRepository::upsert(&p, &sparse).await.unwrap();

    assert_eq!(second.media_id, first.media_id, "同一首歌必须是同一 id");
    assert_eq!(second.year, Some(2008), "未提供的年份不能被清空");
    assert_eq!(second.cover_url.as_deref(), Some("https://cdn/a.jpg"));
    assert_eq!(second.cover_override.as_deref(), Some("/local/b.jpg"), "本地封面不能被同步覆盖");
    assert_eq!(second.display_cover(), Some("/local/b.jpg"));
    assert_eq!(second.name_normalized, "稻香");
}

#[tokio::test]
async fn one_song_can_have_many_versions_and_exactly_one_primary() {
    let p = pool().await;
    let row = MetadataRepository::upsert(&p, &song("稻香", "魔杰座", "周杰伦")).await.unwrap();
    let mid = row.media_id;

    let a = VersionRepository::add(
        &p,
        &MediaVersionUpsert {
            media_id: mid.clone(),
            uri: "D:/music/稻香.flac".into(),
            kind: "local".into(),
            format: Some("flac".into()),
            is_primary: false,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(a.is_primary, 1, "第一条版本自动成为主版本");

    let b = VersionRepository::add(
        &p,
        &MediaVersionUpsert {
            media_id: mid.clone(),
            uri: "netease://3381542797/%E7%A8%BB%E9%A6%99".into(),
            kind: "netease".into(),
            is_primary: false,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(b.is_primary, 0, "第二条不能抢主版本");

    // 重复登记同一个 uri 是幂等的
    VersionRepository::add(
        &p,
        &MediaVersionUpsert {
            media_id: mid.clone(),
            uri: "D:/music/稻香.flac".into(),
            kind: "local".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(VersionRepository::count_for(&p, &mid).await.unwrap(), 2);

    let versions = VersionRepository::list_for(&p, &mid).await.unwrap();
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[0].id, a.id, "主版本排在最前");

    // 切主版本
    VersionRepository::set_primary(&p, b.id).await.unwrap();
    let versions = VersionRepository::list_for(&p, &mid).await.unwrap();
    assert_eq!(versions.iter().filter(|v| v.is_primary == 1).count(), 1);
    assert_eq!(versions[0].id, b.id);

    // 删掉主版本后必须有别的版本顶上，不能出现「歌在但没得播」
    VersionRepository::remove(&p, b.id).await.unwrap();
    let left = VersionRepository::list_for(&p, &mid).await.unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].is_primary, 1);

    // 按路径反查
    let found = VersionRepository::find_by_uri(&p, "D:/music/稻香.flac").await.unwrap();
    assert_eq!(found.map(|v| v.media_id), Some(mid));
}

#[tokio::test]
async fn userdata_tracks_views_plays_and_progress() {
    let p = pool().await;
    let mid = MetadataRepository::upsert(&p, &song("稻香", "魔杰座", "周杰伦"))
        .await
        .unwrap()
        .media_id;

    assert!(UserdataRepository::record_view(&p, &mid, 1).await.unwrap().is_some());
    let ud = UserdataRepository::record_view(&p, &mid, 1).await.unwrap().unwrap();
    assert_eq!(ud.view_count, 2);
    assert!(ud.first_viewed_at.is_some() && ud.last_viewed_at.is_some());

    let ud = UserdataRepository::record_play(&p, &mid, 1).await.unwrap().unwrap();
    assert_eq!(ud.play_count, 1);
    assert!(ud.first_played_at.is_some());

    // 两段 10 秒的收听，进度累加、时长相加
    UserdataRepository::save_progress(&p, &mid, 1, 10_000, Some(200_000), 10_000)
        .await
        .unwrap();
    let ud = UserdataRepository::save_progress(&p, &mid, 1, 20_000, Some(200_000), 10_000)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ud.position_ms, 20_000);
    assert_eq!(ud.total_listen_ms, 20_000);
    assert_eq!(ud.progress_percent(), 10.0);

    // 另一个用户看到的是自己的一份
    let other = UserdataRepository::record_play(&p, &mid, 2).await.unwrap().unwrap();
    assert_eq!(other.play_count, 1);
    assert_eq!(other.view_count, 0);

    let stats = UserdataRepository::stats(&p, 1).await.unwrap();
    assert_eq!(stats.tracked, 1);
    assert_eq!(stats.total_views, 2);
    assert_eq!(stats.total_plays, 1);
    assert_eq!(stats.total_listen_ms, 20_000);
    assert_eq!(stats.last_played_media_id.as_deref(), Some(mid.as_str()));

    let top = UserdataRepository::top_played(&p, 1, 10).await.unwrap();
    assert_eq!(top.len(), 1);
}

#[tokio::test]
async fn userdata_silently_ignores_unknown_media() {
    let p = pool().await;
    // 没有 metadata 行，不该写出一条孤儿数据，也不该报错
    assert!(UserdataRepository::record_view(&p, &"0".repeat(64), 1).await.unwrap().is_none());
    assert!(UserdataRepository::record_play(&p, &"0".repeat(64), 1).await.unwrap().is_none());
    let stats = UserdataRepository::stats(&p, 1).await.unwrap();
    assert_eq!(stats.tracked, 0);
}

#[tokio::test]
async fn playlist_upsert_derives_track_count_from_ids() {
    let p = pool().await;
    let ids: Vec<String> = (1..=3)
        .map(|i| media_id::song_id(&format!("歌{i}"), "专辑", "歌手"))
        .collect();

    let row = catalog_service::upsert_playlist(
        &p,
        "我喜欢的音乐",
        Some("收藏".into()),
        Some("https://cdn/pl.jpg".into()),
        &ids,
    )
    .await
    .unwrap();

    assert_eq!(row.media_id, media_id::playlist_id("我喜欢的音乐"));
    assert_eq!(row.r#type, "playlist");
    assert_eq!(row.track_count, Some(3));
    assert_eq!(row.track_id_list(), ids);

    // 再同步一次少了首歌，数量必须跟着变
    let row = catalog_service::upsert_playlist(&p, "我喜欢的音乐", None, None, &ids[..2])
        .await
        .unwrap();
    assert_eq!(row.track_count, Some(2));
    assert_eq!(row.track_id_list().len(), 2);
    // 简介/封面不被空值清掉
    assert_eq!(row.description.as_deref(), Some("收藏"));
    assert_eq!(row.cover_url.as_deref(), Some("https://cdn/pl.jpg"));
}

#[tokio::test]
async fn ensure_for_path_registers_local_track_once() {
    let p = pool().await;
    sqlx::query(
        r#"
        INSERT INTO library_cache (path, title, artist, album, year, duration, audio_format, bitrate, file_size)
        VALUES ('D:/music/稻香.flac', '稻香', '周杰伦', '魔杰座', '2008-10-15', 200.0, 'flac', 900, 1234)
        "#,
    )
    .execute(&p)
    .await
    .unwrap();

    let mid = catalog_service::ensure_for_path(&p, "D:/music/稻香.flac")
        .await
        .unwrap()
        .expect("本地路径应能识别");

    assert_eq!(mid, media_id::song_id("稻香", "魔杰座", "周杰伦"));
    let meta = MetadataRepository::get(&p, &mid).await.unwrap().unwrap();
    assert_eq!(meta.year, Some(2008));
    assert_eq!(meta.duration_ms, Some(200_000));

    let versions = VersionRepository::list_for(&p, &mid).await.unwrap();
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0].kind, "local");
    assert_eq!(versions[0].format.as_deref(), Some("flac"));
    assert_eq!(versions[0].bitrate, Some(900));

    // 再播一次不能多出版本
    let again = catalog_service::ensure_for_path(&p, "D:/music/稻香.flac").await.unwrap();
    assert_eq!(again, Some(mid.clone()));
    assert_eq!(VersionRepository::count_for(&p, &mid).await.unwrap(), 1);
}

#[tokio::test]
async fn ensure_for_path_resolves_netease_from_playlist_tracks() {
    let p = pool().await;
    // 先有一个已登记的歌单 + 一条缓存曲目（lazy 落库后的状态）
    sqlx::query(
        "INSERT INTO playlist_sources (kind, remote_id, name, track_count) VALUES ('netease', '999', '测试歌单', 1)",
    )
    .execute(&p)
    .await
    .unwrap();
    let source_id: i64 = sqlx::query_scalar("SELECT id FROM playlist_sources LIMIT 1")
        .fetch_one(&p)
        .await
        .unwrap();
    let song_json = serde_json::json!({
        "id": 3381542797u64,
        "name": "稻香",
        "ar": [{ "name": "周杰伦" }],
        "al": { "name": "魔杰座", "picUrl": "https://cdn/cover.jpg", "publishTime": 1223913600000i64 },
        "dt": 200000
    });
    sqlx::query(
        "INSERT INTO playlist_source_tracks (source_id, path, sort_index, title, artist, album, extra) \
         VALUES (?, 'netease://3381542797/%E7%A8%BB%E9%A6%99', 0, '稻香', '周杰伦', '魔杰座', ?)",
    )
    .bind(source_id)
    .bind(song_json.to_string())
    .execute(&p)
    .await
    .unwrap();

    let mid = catalog_service::ensure_for_path(&p, "netease://3381542797/%E7%A8%BB%E9%A6%99")
        .await
        .unwrap()
        .expect("歌单缓存里的路径应能识别");

    assert_eq!(mid, media_id::song_id("稻香", "魔杰座", "周杰伦"));
    let versions = VersionRepository::list_for(&p, &mid).await.unwrap();
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0].kind, "netease");

    let meta = MetadataRepository::get(&p, &mid).await.unwrap().unwrap();
    assert_eq!(meta.year, Some(2008));
    assert_eq!(meta.cover_url.as_deref(), Some("https://cdn/cover.jpg"));
    assert_eq!(meta.singer_media_id, Some(media_id::singer_id("周杰伦")));
    assert_eq!(meta.album_media_id, Some(media_id::album_id("魔杰座", "周杰伦")));
}

#[tokio::test]
async fn deleting_metadata_cascades_versions_and_userdata() {
    let p = pool().await;
    let mid = MetadataRepository::upsert(&p, &song("稻香", "魔杰座", "周杰伦"))
        .await
        .unwrap()
        .media_id;
    VersionRepository::add(
        &p,
        &MediaVersionUpsert { media_id: mid.clone(), uri: "x.flac".into(), kind: "local".into(), ..Default::default() },
    )
    .await
    .unwrap();
    UserdataRepository::record_play(&p, &mid, 1).await.unwrap();

    MetadataRepository::delete(&p, &mid).await.unwrap();
    assert_eq!(VersionRepository::count_for(&p, &mid).await.unwrap(), 0);
    assert!(UserdataRepository::get(&p, &mid, 1).await.unwrap().is_none());
}
