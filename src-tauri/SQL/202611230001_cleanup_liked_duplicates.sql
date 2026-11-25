-- 清理 track_liked 中因同步产生的重复 openlist 记录：
-- 当同一 profile 下已存在相同 media_id 的其它收藏记录（如 netease://）时，删除冗余的 openlist:// 记录。
DELETE FROM track_liked
WHERE path LIKE 'openlist://%'
  AND EXISTS (
    SELECT 1 FROM version v_open
    JOIN version v_alt ON v_open.media_id = v_alt.media_id
    JOIN track_liked tl2 ON tl2.path = v_alt.uri AND tl2.profil_id = track_liked.profil_id
    WHERE v_open.uri = track_liked.path AND tl2.path != track_liked.path
  );
