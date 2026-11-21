<script lang="ts">
  // Titres likés : la page commune des playlists ; « Retirer des likes » dans le menu des morceaux.
  import { invoke } from "@tauri-apps/api/core";
  import { sourceFilter } from "#lib/stores/source/sourceFilter.store";
  import { untrack } from "svelte";
  import { t } from "#lib/i18n";
  import { liked, likedEvent } from "#lib/stores/playlist/like.store";
  import { neteaseSyncing } from "#lib/stores/netease/liked.store";
  import { profilSelector } from "#lib/stores/profil/profil.store";
  import { libraryStore } from "#lib/stores/library/library.store";
  import { resetTagCache } from "#lib/config/trackColumns";
  import PlaylistTracksView from "#lib/components/playlist/PlaylistTracksView.svelte";
  import { mapTrackOutsideLibrary } from "#lib/mapper/library/mapTrackOutsideLibrary";
  import type { TrackLikedView } from "#lib/types/ui/like/trackLikedView";
  import type { TrackListView } from "#lib/types/ui/library/track/TrackListView";

  let tracks = $state<TrackListView[]>([]);
  let loading = $state(true);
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

  // 收藏表变动：`add`/`remove` 直接改这一行（不重读整表），只有整表重写才 reload。
  // 这就是「点了心但列表不动」的根因修复 —— 页面列表是自己 invoke 的，
  // 后端写库不会自动传到这儿。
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
      tracks = paths.map((p) => byPath.get(p) ?? mapTrackOutsideLibrary(entries.get(p) ?? { path: p }));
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
/>
