// 网易云「我喜欢」红心状态：uid + 喜欢的歌曲 id 集合。
// 前端乐观更新，写失败回滚。uid 从 /login/status 读；liked ids 用登录态视图（不带 uid）。
import { writable, get } from "svelte/store";
import { invoke } from "@tauri-apps/api/core";
import { musicApi } from "#lib/services/musicapi";
import { profilSelector } from "#lib/stores/profil/profil.store";
import type { TrackLikedView } from "#lib/types/ui/like/trackLikedView";

export const neteaseUid = writable<number | null>(null);
/** 已登录用户红心的歌曲 id 集合。未登录时为空。 */
export const likedIds = writable<Set<number>>(new Set());
export const likedLoading = writable(false);
/** 网易「我喜欢的音乐」镜像到本地 Liked tracks 的进度，供 UI 显示。 */
export const neteaseSyncing = writable(false);

/** 是否已登录网易云（uid 可用） */
export const isNeteaseLoggedIn = (): boolean => get(neteaseUid) !== null;

/** 把本地 Liked tracks 表里的网易歌 id 并进 `likedIds`。
 *
 *  必须并：本机点的心先落本地表，云端写入可能失败/延迟（且 likelist 读有缓存），
 *  只看服务端的话，刚点的红心会被显示成「未收藏」。 */
async function mergeLocalLikedIds(): Promise<void> {
  const profil = get(profilSelector).profilSelected;
  if (!profil) return;
  try {
    const rows = await invoke<TrackLikedView[]>("get_tracks_liked", {
      profilId: profil.id,
      sourceId: null,
    });
    const locals = new Set<number>();
    for (const r of rows) {
      const m = /^netease:\/\/(\d+)\//.exec(r.path);
      if (m) locals.add(Number(m[1]));
    }
    if (!locals.size) return;
    likedIds.update((set) => new Set([...set, ...locals]));
  } catch (e) {
    console.warn("[netease] 本地红心合并失败:", e);
  }
}

/** 拉取 uid 与喜欢列表。启动时调一次。 */
export async function loadLikedState(): Promise<void> {
  likedLoading.set(true);
  try {
    const uid = await musicApi.currentUid();
    neteaseUid.set(uid);
    if (uid == null) {
      likedIds.set(new Set());
      return;
    }
    // 用登录态视图（不传 uid）：服务端带 uid 的 likelist 实测可能是过期快照。
    const ids = await musicApi.likedIds(null);
    likedIds.set(new Set(ids));
    await mergeLocalLikedIds();
  } catch (e) {
    console.error("[netease] load liked state failed:", e);
  } finally {
    likedLoading.set(false);
  }
}

/**
 * 把网易「我喜欢的音乐」（=likelist）整份增量镜像到本地 Liked tracks 表。
 * 后端按 netease://<id>/<标题> 落库，已存在的行跳过、账号里 removed 的删掉。
 * 需要在 profile 初始化之后调用（取 profilId）。失败静默，不影响离线使用。
 */
export async function syncNeteaseLikedToLocal(): Promise<void> {
  const profil = get(profilSelector).profilSelected;
  if (!profil || get(neteaseUid) == null) return;
  neteaseSyncing.set(true);
  try {
    await musicApi.syncLikedTracks(profil.id);
    // 让侧栏计数与 Liked tracks 页重读本地表。
    const { liked } = await import("#lib/stores/playlist/like.store");
    await liked.refresh();
  } catch (e) {
    console.warn("[netease] liked->local sync failed:", e);
  } finally {
    neteaseSyncing.set(false);
  }
}

/** 从本地 Liked tracks 移除一首网易歌时，同时取消账号红心（幂等）。 */
export async function unlikeNeteaseSong(id: number | string): Promise<void> {
  const n = typeof id === "number" ? id : Number(id);
  if (!Number.isFinite(n)) return;
  likedIds.update((set) => {
    const next = new Set(set);
    next.delete(n);
    return next;
  });
  try {
    // 1) 云端先写：code 不是 200 会抛错，那才算没取消成功。
    await musicApi.setLike(n, false);
    // 2) 本地表跟上，并把那一行**就地**从 Liked tracks 摘掉（不重读整表）。
    const profil = get(profilSelector).profilSelected;
    if (profil) {
      try {
        const r = await musicApi.likeTrackLocal(profil.id, n, false);
        const { liked } = await import("#lib/stores/playlist/like.store");
        liked.recordRemove(r.paths?.[0] ?? `netease://${n}/`);
      } catch (e) {
        console.warn("[netease] local unlike mirror failed:", e);
      }
    }
  } catch (e) {
    likedIds.update((set) => {
      const next = new Set(set);
      next.add(n);
      return next;
    });
    throw e;
  }
}

export function isLiked(id: number | string | undefined | null): boolean {
  if (id == null) return false;
  const n = typeof id === "number" ? id : Number(id);
  return Number.isFinite(n) && get(likedIds).has(n);
}

/**
 * 切换红心。乐观更新 UI；写失败时回滚并抛错，让调用方提示用户。
 * 返回最终是否处于「喜欢」状态。
 */
export async function toggleLiked(id: number | string): Promise<boolean> {
  const n = typeof id === "number" ? id : Number(id);
  if (!Number.isFinite(n)) return false;
  const wasLiked = get(likedIds).has(n);
  const want = !wasLiked;

  // 乐观更新
  likedIds.update((set) => {
    const next = new Set(set);
    want ? next.add(n) : next.delete(n);
    return next;
  });

  try {
    // 1) 云端先写：响应码不是 200 由后端 ensure_code 抛错 —— 那才算没点上。
    await musicApi.setLike(n, want);
    // 2) 后端把这一行落本地表并回传展示字段；随后**直接插进 Liked tracks**，
    //    不重读整表（列表是页面自己 invoke 的，靠事件就地更新）。
    const profil = get(profilSelector).profilSelected;
    if (profil) {
      const r = await musicApi.likeTrackLocal(profil.id, n, want);
      const { liked } = await import("#lib/stores/playlist/like.store");
      if (want) {
        if (r.track) liked.recordAdd(r.track);
      } else {
        liked.recordRemove(r.paths?.[0] ?? `netease://${n}/`);
      }
    }
    return want;
  } catch (e) {
    // 回滚
    likedIds.update((set) => {
      const next = new Set(set);
      wasLiked ? next.add(n) : next.delete(n);
      return next;
    });
    throw e;
  }
}
