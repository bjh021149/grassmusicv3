// 网易云「我喜欢」红心状态：uid + 喜欢的歌曲 id 集合。
// 前端乐观更新，写失败回滚。uid 从 /login/status 读；liked ids 用登录态视图（不带 uid）。
import { writable, get } from "svelte/store";
import { musicApi } from "#lib/services/musicapi";

export const neteaseUid = writable<number | null>(null);
/** 已登录用户红心的歌曲 id 集合。未登录时为空。 */
export const likedIds = writable<Set<number>>(new Set());
export const likedLoading = writable(false);

/** 是否已登录网易云（uid 可用） */
export const isNeteaseLoggedIn = (): boolean => get(neteaseUid) !== null;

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
  } catch (e) {
    console.error("[netease] load liked state failed:", e);
  } finally {
    likedLoading.set(false);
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
    await musicApi.setLike(n, want);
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
