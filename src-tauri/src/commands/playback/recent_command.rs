use std::path::Path;

use tauri::State;

use crate::{mapper::recent::recent_file_list_view::RecentFileListView, repository::recent::recent_file_repository::RecentFileRepository, state::AppState};

/// L'historique du profil (chaque profil a le sien).
#[tauri::command]
pub async fn get_recent_files(
    state: State<'_, AppState>,
    profil_id: i64,
    source_id: Option<i64>,
) -> Result<Vec<RecentFileListView>, String> {

    let recent_files: Vec<RecentFileListView> = match RecentFileRepository::get_recent_files(&state.pool, profil_id, source_id).await {
        Ok(recent_files) => recent_files,
        Err(e) => return Err(format!("Failed to get recent files : {}", e))
    };

    Ok(recent_files)
}


#[tauri::command]
pub async fn insert_recent_file(
    state: State<'_, AppState>,
    profil_id: i64,
    path: String,
) -> Result<(), String> {
    // Les épisodes ont leur propre suivi : l'historique reste musical.
    if crate::core::podcast::download::is_episode_path(Path::new(&path)) {
        return Ok(());
    }

    let _ = match RecentFileRepository::insert_recent_file(&state.pool, profil_id, path.clone()).await {
        Ok(library) => library,
        Err(e) => return Err(format!("Failed to insert recent file : {}", e))
    };

    // 网易库外歌没有 library_cache 行 ⇒ recent 拿不到封面。后台补水，
    // 绝不 await 网络：这一笔在起播关键路径上。写完 cache 后 recent 的
    // `LEFT JOIN lc.path = rf.path` 会自动带出 thumbnail_path（与点心同源）。
    if path.starts_with("netease://") {
        let pool = state.pool.clone();
        tauri::async_runtime::spawn(async move {
            let _ = crate::musicapi::commands::hydrate_netease_path(&pool, &path).await;
        });
    }

    Ok(())
}

/// 打开历史页时补齐库外网易歌的封面（含本次会话之前就听过的老记录）。
///
/// 播放写入只存路径、不能等网络，所以历史里可能有旧的无封面行；这里在用户
/// 真的去看历史时按 id 问 `/song/detail` 写回 `library_cache`。已有封面的歌在
/// `hydrate_netease_path` 内部短路，不会重复打网络。返回补齐后的完整历史，
/// 前端据此一次刷新（不用先显示空封面再等第二次加载）。
#[tauri::command]
pub async fn hydrate_recent_covers(
    state: State<'_, AppState>,
    profil_id: i64,
    source_id: Option<i64>,
) -> Result<Vec<RecentFileListView>, String> {
    let pool = state.pool.clone();
    let files = RecentFileRepository::get_recent_files(&pool, profil_id, source_id)
        .await
        .map_err(|e| format!("Failed to get recent files : {e}"))?;

    let missing: Vec<String> = files
        .iter()
        .filter(|f| {
            f.path.starts_with("netease://")
                && f.thumbnail_path.as_deref().unwrap_or("").is_empty()
        })
        .map(|f| f.path.clone())
        .collect();

    if !missing.is_empty() {
        let hydrate_pool = pool.clone();
        // 限并发 + 整体硬上限：API 卡住时不能让历史页一直转圈。
        // 超时只丢掉未完成的请求（JoinSet drop 会 abort），已写入的封面照常生效。
        let hydrate = async move {
            for chunk in missing.chunks(6) {
                let mut set = tokio::task::JoinSet::new();
                for path in chunk {
                    let p = hydrate_pool.clone();
                    let path = path.clone();
                    set.spawn(async move {
                        let _ = crate::musicapi::commands::hydrate_netease_path(&p, &path).await;
                    });
                }
                while set.join_next().await.is_some() {}
            }
        };
        let _ = tokio::time::timeout(std::time::Duration::from_secs(8), hydrate).await;
    }

    RecentFileRepository::get_recent_files(&pool, profil_id, source_id)
        .await
        .map_err(|e| format!("Failed to get recent files : {e}"))
}

#[tauri::command]
pub async fn remove_recent_file(
    state: State<'_, AppState>,
    profil_id: i64,
    path: String,
) -> Result<(), String> {

    let _ = match RecentFileRepository::remove_recent_file(&state.pool, profil_id, path).await {
        Ok(r) => r,
        Err(e) => return Err(format!("Failed to remove recent file : {}", e))
    };

    Ok(())
}

#[tauri::command]
pub async fn clear_recent_files(
    state: State<'_, AppState>,
    profil_id: i64,
    source_id: Option<i64>,
) -> Result<(), String> {

    let _ = match RecentFileRepository::clear_recent_files(&state.pool, profil_id, source_id).await {
        Ok(r) => r,
        Err(e) => return Err(format!("Failed to clear recent files : {}", e))
    };

    Ok(())
}

/// Mémorise où l'on en est dans le morceau en cours, pour pouvoir reprendre.
#[tauri::command]
pub async fn save_playback_position(
    state: State<'_, AppState>,
    profil_id: i64,
    path: String,
    position: f64,
    duration: Option<f64>,
    listened_ms: Option<i64>,
) -> Result<(), String> {
    if crate::service::podcast::podcast_service::save_position(&state.pool, Path::new(&path), position, duration).await {
        return Ok(());
    }
    RecentFileRepository::save_position(&state.pool, profil_id, &path, position)
        .await
        .map_err(|e| format!("Position d'écoute : {e}"))?;

    // 统一媒体模型：同一次上报也写进 `userdata`（进度 + 累计收听时长）。
    // 这里用 `?` 之后的旁路写法：最近播放写失败要报错，媒体目录写失败不报错。
    let _ = crate::service::media::catalog_service::save_progress_for_path(
        &state.pool,
        &path,
        profil_id,
        (position.max(0.0) * 1000.0) as i64,
        duration.map(|d| (d.max(0.0) * 1000.0) as i64),
        listened_ms.unwrap_or(0),
    )
    .await;

    Ok(())
}
