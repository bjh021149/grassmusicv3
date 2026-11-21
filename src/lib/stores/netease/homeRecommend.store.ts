/**
 * 首页「每日推荐」：日推歌曲 + 推荐歌单墙。
 *
 * 三个接口：`/recommend/songs`、`/recommend/resource` 要登录，
 * `/personalized/playlist` 是公开池（专门用来把墙填满）。
 * 未登录或服务不可用时保持空数组 —— 首页据此自行隐藏整个区域，不做任何报错弹窗。
 * 结果按自然日缓存：网易的日推一天只变一次，切页面不该重复请求。
 */
import { get, writable } from "svelte/store";
import { musicApi } from "#lib/services/musicapi";
import { withNeteaseCovers, type NeteaseSong } from "#lib/services/neteasePlay";

/** 歌单墙的一项（**统一后的**字段名，不跟接口原样走）。
 *
 *  两个接口的字段拼写不一致，实测 2026-11-20：
 *  - `/recommend/resource` → `playcount`（全小写）+ `creator` + `copywriter`
 *  - `/personalized/playlist` → `playCount`（驼峰），无 `creator`
 *  统一读成 `playCount`；封面两边都叫 `picUrl`。 */
export type RecommendedPlaylist = {
  id: number;
  name: string;
  picUrl?: string;
  playCount?: number;
  trackCount?: number;
  copywriter?: string;
  creator?: { nickname?: string };
};

/** 首页歌单墙的目标条数：6 列 × 5 行 = 一整屏，再多就变成长列表了。 */
export const WALL_TARGET = 30;

/** 两个接口的原始条目（字段名不同，见上）。 */
type RawPlaylist = {
  id?: number | string;
  name?: string;
  picUrl?: string;
  coverImgUrl?: string;
  playcount?: number;
  playCount?: number;
  trackCount?: number;
  copywriter?: string;
  creator?: { nickname?: string };
};

/** 归一化一条；缺 id 或 name 的直接丢弃（脏数据不该占位）。 */
function normalize(p: RawPlaylist): RecommendedPlaylist | null {
  const id = Number(p?.id);
  const name = (p?.name ?? "").trim();
  if (!Number.isFinite(id) || !id || !name) return null;
  return {
    id,
    name,
    picUrl: p.picUrl || p.coverImgUrl || undefined,
    playCount: p.playcount ?? p.playCount,
    trackCount: p.trackCount,
    copywriter: p.copywriter || undefined,
    creator: p.creator,
  };
}

/**
 * 拼出歌单墙：公共推荐池当骨架（顺序即网易的推荐排序），
 * 再让个性化接口的那几条**覆盖**同 id 的字段 —— 后者的名字更干净
 * （"私人雷达" 而不是 "今天从《词不达意》听起|私人雷达"），还带推荐理由。
 *
 * 为什么不能只用 `/recommend/resource`：它是个性化裁剪过的，这个账号实测只回
 * 6 条（2026-11-20），墙永远填不满；而 `/personalized/playlist` 要多少给多少。
 */
function buildWall(curated: RawPlaylist[], pool: RawPlaylist[]): RecommendedPlaylist[] {
  const merged = new Map<number, RecommendedPlaylist>();
  for (const raw of pool) {
    const p = normalize(raw);
    if (p) merged.set(p.id, p);
  }
  for (const raw of curated) {
    const p = normalize(raw);
    if (!p) continue;
    const prev = merged.get(p.id);
    merged.set(
      p.id,
      prev
        ? {
            ...prev,
            name: p.name,
            picUrl: p.picUrl ?? prev.picUrl,
            playCount: p.playCount ?? prev.playCount,
            trackCount: p.trackCount ?? prev.trackCount,
            copywriter: p.copywriter ?? prev.copywriter,
            creator: p.creator ?? prev.creator,
          }
        : p,
    );
  }
  return [...merged.values()];
}

export const dailySongs = writable<NeteaseSong[]>([]);
/** 日推每首的推荐理由（`recommendReasons`，按 songId 索引）。 */
export const dailyReasons = writable<Record<number, string>>({});
export const recommendedPlaylists = writable<RecommendedPlaylist[]>([]);
export const homeRecommendLoading = writable(false);

/** 已成功加载的日期，用于"一天只拉一次"。 */
let loadedFor = "";
let inflight: Promise<void> | null = null;

const todayKey = (): string => {
  const d = new Date();
  return `${d.getFullYear()}-${d.getMonth() + 1}-${d.getDate()}`;
};

/**
 * 拉取首页推荐。`force` 忽略当日缓存（下拉刷新/手动重试）。
 * 两个接口独立降级：任一个失败不影响另一个已经拿到的内容。
 */
export async function loadHomeRecommend(force = false): Promise<void> {
  const day = todayKey();
  if (!force && loadedFor === day) return;
  if (inflight) return inflight;

  homeRecommendLoading.set(true);
  inflight = (async () => {
    const [daily, resource, pool] = await Promise.all([
      musicApi.dailySongs<any>().catch(() => null),
      musicApi.recommendResource<any>().catch(() => null),
      musicApi.personalizedPlaylist<any>(WALL_TARGET).catch(() => null),
    ]);

    const songs: NeteaseSong[] = daily?.data?.dailySongs ?? daily?.songs ?? [];
    const reasons: Record<number, string> = {};
    for (const r of daily?.data?.recommendReasons ?? []) {
      if (r?.songId != null && r?.reason) reasons[r.songId] = r.reason;
    }
    // 池子是主体，个性化裁剪的几条覆盖字段；池子挂了就退化成那 6 条。
    const playlists = buildWall(resource?.recommend ?? [], pool?.result ?? []);

    // 日推接口自带 `al.picUrl`；缺封面时再补一次，避免首页出现一片占位图。
    if (songs.length) {
      dailySongs.set(await withNeteaseCovers(songs));
      dailyReasons.set(reasons);
    }
    if (playlists.length) recommendedPlaylists.set(playlists);

    // 只有拿到东西才记「今日已加载」，否则下次进首页还会再试一次。
    if (songs.length || playlists.length) loadedFor = day;
  })()
    .catch(() => {
      // 登录态失效 / 服务不可用：保持空，首页自动不显示这一块。
    })
    .finally(() => {
      inflight = null;
      homeRecommendLoading.set(false);
    });

  return inflight;
}

/** 把日推里第 `index` 首标为「不感兴趣」，用接口返回的新歌原地替换。 */
export async function dislikeDailySong(index: number): Promise<boolean> {
  const songs = get(dailySongs);
  const song = songs[index];
  if (!song) return false;
  const r = await musicApi.recommendDislike<any>(song.id);
  const fresh: NeteaseSong | undefined = r?.data;
  if (!fresh?.id) {
    // 接口没给替换曲：至少把这首从首页移走。
    dailySongs.set(songs.filter((_, i) => i !== index));
    return true;
  }
  const [withCover] = await withNeteaseCovers([fresh]);
  dailySongs.set(songs.map((s, i) => (i === index ? withCover : s)));
  return true;
}
