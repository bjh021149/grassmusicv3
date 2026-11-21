-- 本机红心的「自持」标记。
--
-- 背景（2026-11-21 探针实测）：这台网易 API 服务的 `/like` 是**假成功** ——
-- 返回 `{"code":200,"songs":[],"playlistId":...}`，而账号 likelist 与
-- 「我喜欢的音乐」trackIds 一个字都没变。于是本地必须能区分两种红心：
--
--   origin = 'local'   用户在本机点的心，服务端没记 ⇒ 对账时**不能删**
--   origin = 'remote'  账号 likelist 里确实有     ⇒ 账号里没了才删
--
-- 不区分的话，每次启动的整表对账都会把本机点的心当成「账号里已经没有」删掉，
-- 表现就是「点了心，重启后没了」。

ALTER TABLE track_liked ADD COLUMN origin TEXT NOT NULL DEFAULT 'local';

-- 既有 netease 行全部来自 likelist 同步（本机点的心早被历次对账清掉了），标回 remote。
UPDATE track_liked SET origin = 'remote' WHERE path LIKE 'netease://%';

CREATE INDEX IF NOT EXISTS idx_track_liked_origin ON track_liked (profil_id, origin);

-- 「本机取消过的红心」墓碑：服务端 likelist 里还留着，但用户在本机取消了。
-- 对账时按 path 前缀（`netease://<id>/`，只到 id 段，不认标题的编码）跳过，
-- 否则下次启动又会长回来。用户重新点心时清掉对应行。
CREATE TABLE IF NOT EXISTS track_liked_hidden (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  profil_id INTEGER NOT NULL,
  path TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
  UNIQUE (profil_id, path),
  FOREIGN KEY (profil_id) REFERENCES profil(id) ON DELETE CASCADE
);
