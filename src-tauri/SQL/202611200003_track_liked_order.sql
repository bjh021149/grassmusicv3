-- 红心列表的显示顺序
--
-- 问题：所有网易红心都是一次同步写进来的，`created_at` 全落在同一秒
-- （实测 2758 行只有 2 个不同的时间戳），`ORDER BY created_at DESC`
-- 在这些并列值上等于没有排序 —— 显示顺序随索引扫描方向变化，
-- 和网易「我喜欢的音乐」的原始顺序对不上。
--
-- 做法：加一列显式序号，**数字越小越新**。
--   - 网易同步：按 /likelist 返回顺序写 0,1,2…（likelist 本身就是最新在前）
--   - 单点红心 / 本地红心：取当前最小值 - 1，插到最前
--   - 存量行：回填 id（id 是插入顺序，正是当初同步的顺序）
--
-- 为什么不直接按 id：删掉再红心会拿到新 id 排到最后，语义就错了；
-- 序号是「最近红心」的显式表达，id 只是自增。
ALTER TABLE track_liked ADD COLUMN sort_rank INTEGER;

UPDATE track_liked SET sort_rank = id WHERE sort_rank IS NULL;

CREATE INDEX IF NOT EXISTS idx_track_liked_rank ON track_liked (profil_id, sort_rank);
