-- 统一播放列表目录：本地歌单与云端歌单（网易等）在同一张表里登记。
-- 老的 `playlists` 表继续服务本地曲目的播放列表（playlist_items 硬绑定 library_tracks）；
-- 本表是「歌单元数据」层——记录每个歌单的来源、封面、置顶、曲目数，以及云端曲目
-- 点击后 lazy 落库的位置。曲目本身用 path 键控，不强制是本地库曲目。
--
-- kind: 'netease' | 'local' | ...（来源类型，未来接 OpenList/AList 只需加枚举值）
-- remote_id: 云端歌单 id（kind != local 时）；本地歌单为 NULL
-- local_playlist_id: kind = 'local' 时指向 playlists.id
-- cover_url: 远端返回的原始封面 URL
-- cover_override: 用户替换的封面（本地文件路径或 URL），优先于 cover_url
-- extra: JSON，存放来源相关的其余元数据（创建者、播放数等），不进固定列
CREATE TABLE IF NOT EXISTS playlist_sources (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL,
    remote_id TEXT NULL,
    local_playlist_id INTEGER NULL,
    name TEXT NOT NULL,
    description TEXT NULL,
    cover_url TEXT NULL,
    cover_override TEXT NULL,
    track_count INTEGER NOT NULL DEFAULT 0,
    pinned INTEGER NOT NULL DEFAULT 0,
    position INTEGER NOT NULL DEFAULT 0,
    synced_at DATETIME NULL,
    extra TEXT NULL,
    created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at DATETIME NULL,
    FOREIGN KEY (local_playlist_id) REFERENCES playlists(id) ON DELETE CASCADE
);

-- (kind, remote_id) 唯一：同一云端歌单只登记一次；本地歌单 remote_id 为 NULL，
-- SQLite 的 UNIQUE 允许多行 NULL，因此不冲突。
CREATE UNIQUE INDEX IF NOT EXISTS idx_playlist_sources_remote
    ON playlist_sources(kind, remote_id);
-- 本地歌单按 (kind, local_playlist_id) 唯一（部分索引，排除 NULL）。
-- 供 register_local 的 ON CONFLICT 目标使用。
CREATE UNIQUE INDEX IF NOT EXISTS idx_playlist_sources_local
    ON playlist_sources(kind, local_playlist_id)
    WHERE local_playlist_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_playlist_sources_pinned
    ON playlist_sources(pinned, position);

-- 歌单曲目：点击打开歌单时才 lazy 拉取并落库，之后离线也能列出曲目。
-- path 键控，兼容本地文件路径与 netease://<id>/<name> 逻辑路径；
-- extra 存完整歌曲对象，播放时无需再次请求歌单详情。
CREATE TABLE IF NOT EXISTS playlist_source_tracks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    source_id INTEGER NOT NULL,
    path TEXT NOT NULL,
    sort_index INTEGER NOT NULL DEFAULT 0,
    title TEXT NULL,
    artist TEXT NULL,
    album TEXT NULL,
    cover_url TEXT NULL,
    duration REAL NULL,
    extra TEXT NULL,
    synced_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (source_id) REFERENCES playlist_sources(id) ON DELETE CASCADE
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_playlist_source_tracks_path
    ON playlist_source_tracks(source_id, path);
CREATE INDEX IF NOT EXISTS idx_playlist_source_tracks_order
    ON playlist_source_tracks(source_id, sort_index);
