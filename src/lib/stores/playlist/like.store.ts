import { get, writable } from "svelte/store";
import { invoke } from "@tauri-apps/api/core";
import { profilSelector } from "../profil/profil.store";
import { sourceFilter } from "#lib/stores/source/sourceFilter.store";
import type { TrackLikedView } from "#lib/types/ui/like/trackLikedView";

/** 插一行新收藏所需的最小字段（后端 `netease_like_track_local` 直接回传）。 */
export type LikedRowInput = {
  path: string;
  title?: string | null;
  artist?: string | null;
  album?: string | null;
  duration?: number | null;
  thumbnail_path?: string | null;
};

/**
 * 「收藏表变了」的通知。
 * `add` / `remove` 带上具体那一行 ⇒ Liked tracks 页**就地**插/删，不重读整表；
 * 只有整表被重写（云端对账、导入）才发 `reload`。
 */
export type LikedEvent =
  | { kind: "add"; row: LikedRowInput }
  | { kind: "remove"; path: string }
  | { kind: "reload" };

type LikedState = {
  paths: Set<string>;
  loading: boolean;
};

/** Liked tracks 页订阅这个：`add`/`remove` 就地改列表，`reload` 才重读。 */
export const likedEvent = writable<LikedEvent | null>(null);

function createLikedStore() {
  const { subscribe, set, update } = writable<LikedState>({
    paths: new Set(),
    loading: false
  });

  const likedCount = writable(0);

  async function refresh() {

    let profil = get(profilSelector);
    if(!profil.profilSelected) return;

    update((s) => ({ ...s, loading: true }));

    try {
      const rows = await invoke<TrackLikedView[]>('get_tracks_liked', { profilId: profil.profilSelected.id, sourceId: get(sourceFilter) });
      const next = new Set(rows.map((r) => r.path));
      set({ paths: next, loading: false });
      likedEvent.set({ kind: "reload" });
      likedCount.set(next.size);
    } catch (e) {
      console.error('[likes] rechargement :', e);
      update((s) => ({ ...s, loading: false }));
    }
  }

  async function like(path: string) {

    let profil = get(profilSelector);

    if(!profil.profilSelected) return;

    // si déjà présent, on évite de compter deux fois
    let already = false;
    update((s) => {
      already = s.paths.has(path);
      if (already) return s;

      const next = new Set(s.paths);
      next.add(path);
      likedCount.update((n) => n + 1);
      return { ...s, paths: next };
    });
    if (already) return;

    try {
      
      await invoke('add_track_liked', { path: path, profilId: profil.profilSelected.id});
      likedEvent.set({ kind: "add", row: { path } });

    } catch (e) {
      // rollback
      update((s) => {
        const next = new Set(s.paths);
        if (next.delete(path)) likedCount.update((n) => Math.max(0, n - 1));
        return { ...s, paths: next };
      });
      throw e;
    }
  }

  async function unlike(path: string) {

    let profil = get(profilSelector);

    if(!profil.profilSelected) return;

    let existed = false;
    update((s) => {
      existed = s.paths.has(path);
      if (!existed) return s;

      const next = new Set(s.paths);
      next.delete(path);
      likedCount.update((n) => Math.max(0, n - 1));
      return { ...s, paths: next };
    });
    if (!existed) return;

    try {

      await invoke('remove_track_liked', { path: path, profilId: profil.profilSelected.id});
      likedEvent.set({ kind: "remove", path });
      
    } catch (e) {
      // rollback
      update((s) => {
        const next = new Set(s.paths);
        next.add(path);
        likedCount.update((n) => n + 1);
        return { ...s, paths: next };
      });
      throw e;
    }
  }

  async function toggle(path: string) {
    let isLikedNow = false;
    update((s) => {
      isLikedNow = s.paths.has(path);
      return s;
    });
    return isLikedNow ? unlike(path) : like(path);
  }

  /** Aime (ou retire) toute une liste : un album, un artiste. */
  async function toggleAll(paths: string[], aimer: boolean) {
    const deja = get({ subscribe }).paths;
    await Promise.all(paths.map((p) => (aimer ? (deja.has(p) ? null : like(p)) : unlike(p))));
  }

  /**
   * 登记一行已经在库里写好的收藏（网易点心：后端已落库并回传展示字段）。
   * **不重读整表** —— 只更新集合/计数，再把这一行交给 Liked tracks 页就地插入。
   */
  function recordAdd(row: LikedRowInput) {
    let added = false;
    update((s) => {
      if (s.paths.has(row.path)) return s;
      added = true;
      const next = new Set(s.paths);
      next.add(row.path);
      likedCount.update((n) => n + 1);
      return { ...s, paths: next };
    });
    if (added) likedEvent.set({ kind: "add", row });
  }

  /** 登记一行已从库里删掉的收藏（网易取消点心）。同样不重读整表。 */
  function recordRemove(path: string) {
    let removed = false;
    update((s) => {
      if (!s.paths.has(path)) return s;
      removed = true;
      const next = new Set(s.paths);
      next.delete(path);
      likedCount.update((n) => Math.max(0, n - 1));
      return { ...s, paths: next };
    });
    if (removed) likedEvent.set({ kind: "remove", path });
  }

  return { subscribe, likedCount, refresh, like, unlike, toggle, toggleAll, recordAdd, recordRemove };
}

export const liked = createLikedStore();
export const likedCount = liked.likedCount;
