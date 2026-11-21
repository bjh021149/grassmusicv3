-- 统一媒体模型：metadata / version / userdata
--
-- 设计要点
-- --------
-- 1) media_id 是「内容身份」，不是「文件身份」。由名称按固定规则做 sha256：
--      song     = sha256(name \x1f album_name \x1f singer_name)
--      album    = sha256(album_name \x1f singer_name)
--      singer   = sha256(singer_name)
--      playlist = sha256(name)
--    \x1f 是 ASCII Unit Separator —— 用它而不用拼接，是为了避免
--    ("ab","c") 与 ("a","bc") 拼出同一个字符串。
--    同一首歌存在多个位置（本地 / openlist / netease）时共享同一个 media_id，
--    「存在哪儿」全部下沉到 version 表。
--
-- 2) version.uri 是播放路径：本地绝对路径、openlist/alist 路径、或
--    netease://<song_id>/<name>。一个 media_id 允许多行 —— 同一首歌存多份是常态。
--
-- 3) userdata 按 (media_id, profil_id) 记录浏览/播放次数、播放进度与时间。
--    它不含任何「媒体本身」的字段，删掉也不影响曲库。

CREATE TABLE IF NOT EXISTS metadata (
    -- 64 位小写十六进制 sha256，见文件头规则
    media_id        TEXT PRIMARY KEY,

    -- song | singer | album | playlist
    type            TEXT NOT NULL CHECK (type IN ('song', 'singer', 'album', 'playlist')),

    -- 名称本身（展示用）与其归一化形式（查找/去重用）
    name            TEXT NOT NULL,
    name_normalized TEXT NOT NULL,

    -- song：所属专辑 / 歌手（冗余名称，便于直接展示与重建 media_id）
    -- album：歌手；singer / playlist：NULL
    album_name      TEXT,
    singer_name     TEXT,

    -- 指向 metadata 自身的关联 id，方便 join（song -> album / singer）
    album_media_id  TEXT,
    singer_media_id TEXT,

    -- 发行年份（song / album）
    year            INTEGER,

    -- album / singer / playlist 的简单介绍
    description     TEXT,

    -- playlist：曲目数量与有序曲目 media_id 列表（JSON 数组）
    track_count     INTEGER,
    track_ids       TEXT,

    -- 时长（song，毫秒）
    duration_ms     INTEGER,

    -- 封面：原始来源封面 + 用户本地覆盖（覆盖优先，且不被同步覆盖掉）
    cover_url       TEXT,
    cover_override  TEXT,

    -- 原始载荷（网易 song/album/artist 对象等），换来源时不丢信息
    extra           TEXT,

    created_at      DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at      DATETIME
);

CREATE INDEX IF NOT EXISTS idx_metadata_type      ON metadata(type);
CREATE INDEX IF NOT EXISTS idx_metadata_name      ON metadata(type, name_normalized);
CREATE INDEX IF NOT EXISTS idx_metadata_singer    ON metadata(singer_media_id);
CREATE INDEX IF NOT EXISTS idx_metadata_album     ON metadata(album_media_id);

CREATE TABLE IF NOT EXISTS version (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,

    -- 只对歌曲建版本；外键保证不会出现野 media_id
    media_id      TEXT NOT NULL REFERENCES metadata(media_id) ON DELETE CASCADE,

    -- 播放路径 / 远端 id（见文件头）
    uri           TEXT NOT NULL,

    -- local | openlist | alist | netease | other
    kind          TEXT NOT NULL DEFAULT 'other',

    -- 该版本自身的属性
    format        TEXT,
    bitrate       INTEGER,
    sample_rate   INTEGER,
    size          INTEGER,
    duration_ms   INTEGER,

    -- 归属：库 id / 服务器 id / 歌单 id 等（字符串，跨来源统一）
    source        TEXT,

    -- 展示用标签：FLAC / MP3 / NETEASE_ID ...
    version_label TEXT,

    -- 同一 media_id 下选哪个版本播放
    is_primary    INTEGER NOT NULL DEFAULT 0,

    created_at    DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    last_seen_at  DATETIME,

    -- 同一首歌的同一个 uri 只登记一次
    UNIQUE (media_id, uri)
);

CREATE INDEX IF NOT EXISTS idx_version_media ON version(media_id, is_primary DESC);
-- 播放时只知道路径，要从 uri 反查 media_id
CREATE INDEX IF NOT EXISTS idx_version_uri   ON version(uri);

CREATE TABLE IF NOT EXISTS userdata (
    media_id           TEXT NOT NULL REFERENCES metadata(media_id) ON DELETE CASCADE,
    profil_id          INTEGER NOT NULL DEFAULT 1,

    -- 浏览次数（打开专辑/歌单详情、点开歌曲详情等）
    view_count         INTEGER NOT NULL DEFAULT 0,
    -- 播放次数（真正开始播放并达到计数门槛）
    play_count         INTEGER NOT NULL DEFAULT 0,

    -- 播放进度（毫秒）
    position_ms        INTEGER NOT NULL DEFAULT 0,
    duration_ms        INTEGER,
    progress_updated_at DATETIME,

    -- 累计收听时长（毫秒），用于统计
    total_listen_ms    INTEGER NOT NULL DEFAULT 0,

    first_viewed_at    DATETIME,
    last_viewed_at     DATETIME,
    first_played_at    DATETIME,
    last_played_at     DATETIME,

    extra              TEXT,

    PRIMARY KEY (media_id, profil_id)
);

CREATE INDEX IF NOT EXISTS idx_userdata_played ON userdata(profil_id, last_played_at DESC);
CREATE INDEX IF NOT EXISTS idx_userdata_viewed ON userdata(profil_id, last_viewed_at DESC);
