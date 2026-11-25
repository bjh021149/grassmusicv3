<script lang="ts">
  // Titres likés : la page commune des playlists ; « Retirer des likes » dans le menu des morceaux.
  import Icon from "@iconify/svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { sourceFilter } from "#lib/stores/source/sourceFilter.store";
  import { untrack } from "svelte";
  import { t } from "#lib/i18n";
  import { liked, likedEvent } from "#lib/stores/playlist/like.store";
  import { neteaseSyncing } from "#lib/stores/netease/liked.store";
  import { profilSelector } from "#lib/stores/profil/profil.store";
  import { libraryStore } from "#lib/stores/library/library.store";
  import { toasts } from "#lib/stores/ui/toast.store";
  import { resetTagCache } from "#lib/config/trackColumns";
  import PlaylistTracksView from "#lib/components/playlist/PlaylistTracksView.svelte";
  import RoundButton from "#lib/components/ui/button/RoundButton.svelte";
  import { mapTrackOutsideLibrary } from "#lib/mapper/library/mapTrackOutsideLibrary";
  import { musicApi, type LikedOpenlistSyncProgress } from "#lib/services/musicapi";
  import type { TrackLikedView } from "#lib/types/ui/like/trackLikedView";
  import type { TrackListView } from "#lib/types/ui/library/track/TrackListView";

  let tracks = $state<TrackListView[]>([]);
  let loading = $state(true);
  let librarySyncing = $state(false);
  let syncProgress = $state<LikedOpenlistSyncProgress | null>(null);
  const isSyncRunning = $derived(!!syncProgress?.running);
  let run = 0;

  const libraryId = $derived(
    $libraryStore.libraries.find((l) => l.is_default)?.id ?? $libraryStore.libraries[0]?.id ?? 0,
  );
  const profilId = $derived($profilSelector.profilSelected?.id ?? null);

  $effect(() => {
    const id = profilId;
    void $sourceFilter; // relu quand la source change
    if (id != null) untrack(() => load(id, ++run));
  });

  // 监听并保持 OpenList 同步任务进度
  $effect(() => {
    musicApi.getLikedOpenlistSyncStatus().then((st) => {
      if (st && st.running) {
        syncProgress = st;
      }
    });

    const unlistenPromise = listen<LikedOpenlistSyncProgress>("liked_openlist_sync_progress", (event) => {
      syncProgress = event.payload;
      if (!event.payload.running) {
        if (event.payload.status === "completed") {
          toasts.push({
            type: "success",
            title: "OpenList 同步完成",
            message: event.payload.message ?? `成功同步 ${event.payload.success_count} 首歌曲`,
          });
          if (profilId != null) void load(profilId, ++run);
        } else if (event.payload.status === "cancelled") {
          toasts.push({
            type: "info",
            title: "同步已取消",
            message: `已停止同步，已完成 ${event.payload.success_count} 首`,
          });
          if (profilId != null) void load(profilId, ++run);
        }
      }
    });

    return () => {
      void unlistenPromise.then((unlisten) => unlisten());
    };
  });

  // 收藏表变动：`add`/`remove` 直接改这一行（不重读整表），只有整表重写才 reload。
  $effect(() => {
    const ev = $likedEvent;
    if (!ev) return;
    untrack(() => {
      likedEvent.set(null); // 消费掉，避免下次进页面重放旧事件
      if (ev.kind === "add") {
        const row = mapTrackOutsideLibrary(ev.row);
        if (!tracks.some((t) => t.path === row.path)) tracks = [row, ...tracks];
      } else if (ev.kind === "remove") {
        tracks = tracks.filter((t) => t.path !== ev.path);
      } else if (profilId != null) {
        void load(profilId, ++run);
      }
    });
  });

  async function load(id: number, n: number) {
    loading = true;
    try {
      const likes = await invoke<TrackLikedView[]>("get_tracks_liked", { profilId: id, sourceId: $sourceFilter });
      const paths = [...new Set(likes.map((x) => x.path).filter(Boolean))];
      // 网易逻辑路径不在 library_tracks 里：它们的标题/歌手/封面已由 get_tracks_liked
      // 从 library_cache 带出，不能再塞进 get_tracks_view_by_paths（2758 个绑定参数 + 查不到）。
      const localPaths = paths.filter((p) => !p.startsWith("netease://"));
      const view = localPaths.length ? await invoke<TrackListView[]>("get_tracks_view_by_paths", { paths: localPaths }) : [];
      if (n !== run) return;
      resetTagCache();
      // Dans l'ordre des likes, le plus récent d'abord.
      const byPath = new Map(view.map((x) => [x.path, x]));
      // Hors bibliothèque, le titre aimé reste là.
      const entries = new Map(likes.map((l) => [l.path, l]));
      const rawTracks = paths.map((p) => byPath.get(p) ?? mapTrackOutsideLibrary(entries.get(p) ?? { path: p }));

      // 前端兜底去重：同一标题+歌手的歌曲仅保留一条完整元数据（有封面/时长的优先）
      const seen = new Set<string>();
      const deduped: TrackListView[] = [];
      const sortedCandidates = [...rawTracks].sort((a, b) => {
        const scoreA = (a.thumbnail_path ? 2 : 0) + (a.duration ? 1 : 0);
        const scoreB = (b.thumbnail_path ? 2 : 0) + (b.duration ? 1 : 0);
        return scoreB - scoreA;
      });
      for (const t of sortedCandidates) {
        const titleKey = (t.title ?? "").trim().toLowerCase();
        if (titleKey && seen.has(titleKey)) {
          continue;
        }
        if (titleKey) {
          seen.add(titleKey);
        }
        deduped.push(t);
      }
      const orderMap = new Map(paths.map((p, idx) => [p, idx]));
      deduped.sort((a, b) => (orderMap.get(a.path) ?? 9999) - (orderMap.get(b.path) ?? 9999));
      tracks = deduped;
    } catch (e) {
      console.error("[likés] chargement :", e);
    } finally {
      if (n === run) loading = false;
    }
  }

  function remove(track: TrackListView) {
    // 网易逻辑路径：同时取消账号红心 + 删本地镜像。
    const m = /^netease:\/\/(\d+)\//.exec(track.path);
    if (m) {
      void import("#lib/stores/netease/liked.store").then(({ unlikeNeteaseSong }) =>
        unlikeNeteaseSong(Number(m[1])),
      );
    } else {
      liked.unlike(track.path);
    }
    tracks = tracks.filter((x) => x.id !== track.id);
  }

  async function handleSyncToLibrary() {
    if (profilId == null || librarySyncing) return;
    librarySyncing = true;
    try {
      const count = await musicApi.syncLikedTracksToLibrary(profilId);
      toasts.push({
        type: "success",
        title: "曲库同步完成",
        message: `已同步 ${count} 首红心歌曲至音乐库`,
      });
      await load(profilId, ++run);
    } catch (e) {
      toasts.push({
        type: "error",
        title: "同步失败",
        message: String(e),
      });
    } finally {
      librarySyncing = false;
    }
  }

  async function handleSyncToOpenlist() {
    if (profilId == null || isSyncRunning) return;
    try {
      await musicApi.syncLikedTracksToOpenlist(profilId);
      toasts.push({
        type: "info",
        title: "OpenList 同步已开始",
        message: "正在逐个同步红心歌曲至 OpenList（已启用防风控延时）",
      });
    } catch (e) {
      toasts.push({
        type: "error",
        title: "启动同步失败",
        message: String(e),
      });
    }
  }

  async function handleCancelOpenlistSync() {
    try {
      await musicApi.cancelLikedOpenlistSync();
    } catch (e) {
      console.error("Cancel OpenList sync failed:", e);
    }
  }
</script>

<PlaylistTracksView
  title={$t("playlist_page.liked_title")}
  kicker={$t("playlist_page.collection")}
  subtitle={$neteaseSyncing ? $t("nplaylist.syncing") : null}
  color="#f43f5e"
  icon="material-symbols:favorite-rounded"
  {tracks}
  {loading}
  {libraryId}
  emptyTitle={$t("playlist_page.empty_liked")}
  emptyDesc={$t("playlist_page.empty_liked_desc")}
  onremove={remove}
  removeLabel={$t("playlist_page.remove_liked")}
>
  {#snippet actions()}
    <RoundButton
      icon={librarySyncing ? "material-symbols:progress-activity" : "material-symbols:library-music-outline-rounded"}
      title="导入曲库（将红心歌曲同步至音乐库）"
      disabled={librarySyncing || loading}
      onclick={handleSyncToLibrary}
    />
    {#if !isSyncRunning}
      <RoundButton
        icon="material-symbols:cloud-upload-outline-rounded"
        title="逐个同步至 OpenList（带防风控延时）"
        disabled={loading || !tracks.length}
        onclick={handleSyncToOpenlist}
      />
    {:else}
      <div class="flex items-center gap-2.5 h-12 px-4 rounded-full border border-rose-500/40 bg-rose-500/10 text-rose-300 text-xs font-medium backdrop-blur-sm select-none">
        <Icon icon="material-symbols:progress-activity" width="18" class="animate-spin text-rose-400 shrink-0" />
        <div class="flex flex-col min-w-0 max-w-[240px]">
          <span class="truncate font-semibold text-[11px] text-rose-200">
            {#if syncProgress?.status === 'waiting_backoff'}
              风控冷却等待中 (30秒)
            {:else if syncProgress?.status === 'waiting_delay'}
              延时冷却中 ({syncProgress?.current_index}/{syncProgress?.total})
            {:else}
              同步中 ({syncProgress?.current_index}/{syncProgress?.total})
            {/if}
          </span>
          <span class="truncate text-[10px] text-rose-300/80" title={syncProgress?.current_title}>
            {syncProgress?.current_title ? `${syncProgress.current_title} - ${syncProgress.current_artist}` : '准备中...'}
          </span>
        </div>
        <button
          type="button"
          class="ml-1 p-1 rounded-full hover:bg-rose-500/30 text-rose-300 hover:text-white transition-colors cursor-pointer"
          title="取消同步"
          onclick={handleCancelOpenlistSync}
        >
          <Icon icon="material-symbols:close-rounded" width="16" />
        </button>
      </div>
    {/if}
  {/snippet}
</PlaylistTracksView>
