import { get, writable } from "svelte/store";
import { sourceFilter } from "#lib/stores/source/sourceFilter.store";
import { profilSelector } from "#lib/stores/profil/profil.store";
import { invoke } from "@tauri-apps/api/core";
import type { RecentFileListView } from "#lib/types/ui/recent/RecentFileListView";

function createRecentStore() {
  const { subscribe, set, update } = writable<RecentFileListView[]>([]);

  let loading = false;
  const totalTracks = writable(0);

  async function refreshRecent() {
    if (loading) return;
        loading = true;
    try {

      // 走 hydrate 版本：库外网易歌在这里按 id 补封面（写回 library_cache），
      // 返回的是补齐后的历史。播放恢复等关心速度的调用点仍用 get_recent_files。
      const files = await invoke<RecentFileListView[]>('hydrate_recent_covers', { profilId: get(profilSelector).profilSelected?.id ?? 0, sourceId: get(sourceFilter) });
      
      set(files);
      totalTracks.set(files.length);

    } finally {
      loading = false;
    }
  }

  async function clearRecent(): Promise<void> {
      set([])
      totalTracks.set(0);

      await invoke<void>('clear_recent_files', { profilId: get(profilSelector).profilSelected?.id ?? 0, sourceId: get(sourceFilter) });
  }

  return { subscribe, refreshRecent, totalTracks, clearRecent };
}

export const recent = createRecentStore();
export const recentCount = recent.totalTracks;
