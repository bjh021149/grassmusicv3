<script lang="ts">
  // 网易歌单详情：曲目在打开时 lazy 加载并入库，之后离线也能列出。
  // 支持歌单收藏 / 取消收藏，以及从歌单中删除歌曲（需创建者权限）。
  import Icon from "@iconify/svelte";
  import { onMount } from "svelte";
  import { page } from "$app/state";
  import { goto } from "$app/navigation";
  import { t } from "#lib/i18n";
  import { musicApi } from "#lib/services/musicapi";
  import { toasts } from "#lib/stores/ui/toast.store";
  import { durationOf, playNeteaseSongs, type NeteaseSong } from "#lib/services/neteasePlay";
  import LikeButton from "#lib/components/player/LikeButton.svelte";
  import TrackContextMenu from "#lib/components/ui/contextmenu/TrackContextMenu.svelte";

  // 统一歌单目录行（后端 PlaylistSource 字段子集）。
  type PlaylistSource = {
    id: number;
    name: string;
    description?: string | null;
    cover_url?: string | null;
    cover_override?: string | null;
    track_count: number;
    extra?: string | null;
  };

  const id = $derived(page.params.id ?? "");
  let source = $state<PlaylistSource | null>(null);
  let songs = $state<NeteaseSong[]>([]);
  let loading = $state(true);
  let refreshing = $state(false);
  let subscribing = $state(false);
  let cached = $state(false);
  let currentUid = $state<number | null>(null);
  let localSubscribed = $state<boolean | null>(null);
  let menu = $state<{ x: number; y: number; song: NeteaseSong } | null>(null);

  const plExtra = $derived.by(() => {
    try {
      return JSON.parse(source?.extra ?? "{}");
    } catch {
      return {};
    }
  });

  const isSubscribed = $derived(localSubscribed !== null ? localSubscribed : !!plExtra?.subscribed);
  const isCreator = $derived(
    currentUid != null && plExtra?.creator?.userId != null && Number(currentUid) === Number(plExtra?.creator?.userId)
  );
  const isLikedList = $derived(plExtra?.specialType === 5);

  onMount(() => {
    void load();
  });

  async function load(force = false) {
    if (force) refreshing = true; else loading = true;
    try {
      if (currentUid == null) {
        currentUid = await musicApi.currentUid();
      }
      // remoteId 直接定位/补登记歌单，并把曲目 lazy 入库；返回曲目与歌单元数据。
      const r: any = await musicApi.neteasePlaylistTracks({ remoteId: id, force });
      songs = Array.isArray(r?.songs) ? r.songs : [];
      source = r?.source ?? null;
      cached = !!r?.cached;
      localSubscribed = null;
      if (!songs.length) toasts.push({ type: "error", title: $t("nplaylist.title"), message: $t("nplaylist.empty") });
    } catch (e) {
      toasts.push({ type: "error", title: $t("nplaylist.title"), message: String(e) });
    } finally {
      loading = false;
      refreshing = false;
    }
  }

  async function toggleSubscribe() {
    if (!id) return;
    const pid = Number(id);
    if (!pid) return;
    subscribing = true;
    const nextSub = !isSubscribed;
    try {
      await musicApi.playlistSubscribe(pid, nextSub ? 1 : 2);
      localSubscribed = nextSub;
      toasts.push({
        type: "success",
        title: nextSub ? "已收藏歌单" : "已取消收藏",
        message: source?.name ?? "",
      });
    } catch (e: any) {
      console.error("Failed to toggle subscribe:", e);
      toasts.push({
        type: "error",
        title: "操作失败",
        message: typeof e === "string" ? e : (e?.message ?? "收藏/取消收藏失败"),
      });
    } finally {
      subscribing = false;
    }
  }

  async function handleDeleteTrack(song: NeteaseSong) {
    if (!id || !song?.id) return;
    const pid = Number(id);
    if (!pid) return;
    try {
      await musicApi.playlistManipulateTracks("del", pid, String(song.id));
      songs = songs.filter((s) => s.id !== song.id);
      if (source) {
        source = { ...source, track_count: Math.max(0, (source.track_count || songs.length) - 1) };
      }
      toasts.push({
        type: "success",
        title: "已从歌单中删除",
        message: song.name,
      });
    } catch (e: any) {
      console.error("Failed to delete track from playlist:", e);
      toasts.push({
        type: "error",
        title: "删除失败",
        message: typeof e === "string" ? e : (e?.message ?? "无法从歌单中删除歌曲"),
      });
    }
  }

  function openTrackMenu(e: MouseEvent, s: NeteaseSong) {
    e.preventDefault();
    menu = { x: e.clientX, y: e.clientY, song: s };
  }

  const cover = $derived(source?.cover_override || source?.cover_url || null);
  const fmt = (ms: number) => {
    const s = Math.max(0, Math.floor((ms || 0) / 1000));
    return `${String(Math.floor(s / 60)).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`;
  };
  const artistOf = (s: NeteaseSong) => (s.artists ?? s.ar ?? []).map((a) => a.name).join(" / ");
  const albumOf = (s: NeteaseSong) => s.al?.name ?? s.album?.name ?? "";
  const coverOfSong = (s: NeteaseSong) => s.al?.picUrl ?? s.album?.picUrl ?? null;
</script>

<div class="biblio-maquette flex flex-col h-full">
  <div class="shrink-0 flex items-center gap-3 px-4 md:pl-8 md:pr-14 pt-5">
    <button type="button" onclick={() => goto("/online/playlists")}
            title={$t("nplaylist.back")} aria-label={$t("nplaylist.back")}
            class="w-9 h-9 shrink-0 rounded-lg flex items-center justify-center cursor-pointer text-(--rg-mu) hover:text-(--rg-tx) hover:bg-(--rg-s2)">
      <Icon icon="material-symbols:arrow-back-rounded" width="20" />
    </button>
    <p class="text-[13px] text-(--rg-mu)">{$t("nplaylist.title")}</p>
  </div>

  <div class="shrink-0 flex flex-wrap items-center gap-5 px-4 md:pl-8 md:pr-14 py-4">
    {#if cover}
      <img src={cover} alt="" class="w-28 h-28 max-sm:w-20 max-sm:h-20 rounded-2xl object-cover bg-(--rg-s2) shadow-lg" />
    {:else}
      <span class="w-28 h-28 rounded-2xl flex items-center justify-center bg-(--rg-s2) text-(--rg-mu)">
        <Icon icon="material-symbols:album-rounded" width="40" />
      </span>
    {/if}
    <div class="flex-[1_1_260px] min-w-56">
      <div class="flex items-center gap-2 flex-wrap">
        <p class="text-sm font-bold text-(--rg-tx)">{source?.name ?? "—"}</p>
        {#if isCreator}
          <span class="px-2 py-0.5 rounded-md text-[11px] font-semibold bg-emerald-500/10 text-emerald-500 border border-emerald-500/20">
            我创建的歌单
          </span>
        {/if}
      </div>
      <p class="mt-1 text-[13px] text-(--rg-mu)">
        {$t("nplaylist.tracks").replace("{n}", String(source?.track_count ?? songs.length))}
        {#if cached}<span class="ml-1 opacity-70">· {$t("nplaylist.cached_badge")}</span>{/if}
      </p>
      {#if source?.description}
        <p class="mt-2 text-[12.5px] text-(--rg-mu) line-clamp-2 max-w-2xl">{source.description.replace(/\s+/g, " ")}</p>
      {/if}
      <p class="mt-2 text-[12px] text-(--rg-mu)">{$t("nplaylist.detail_hint")}</p>
    </div>
    <div class="flex items-center gap-2">
      {#if songs.length}
        <button type="button" onclick={() => void playNeteaseSongs(songs, 0)}
                class="h-10 px-4 inline-flex items-center gap-2 rounded-xl cursor-pointer text-sm font-bold bg-(--rg-g) text-(--rg-on-g) hover:brightness-110">
          <Icon icon="material-symbols:play-arrow-rounded" width="18" />{$t("nplaylist.play_all")}
        </button>
      {/if}

      {#if !isLikedList && !isCreator}
        <button type="button" onclick={toggleSubscribe} disabled={subscribing || loading}
                title={isSubscribed ? "取消收藏" : "收藏歌单"}
                class="h-10 px-3.5 inline-flex items-center gap-1.5 rounded-xl cursor-pointer text-xs font-semibold transition-all border
                       {isSubscribed
                         ? 'bg-pink-500/15 text-pink-500 hover:bg-pink-500/25 border-pink-500/30'
                         : 'bg-(--rg-s2) text-(--rg-tx) hover:bg-(--rg-hover) border-(--rg-bd)'}
                       disabled:opacity-50">
          <Icon icon={isSubscribed ? "material-symbols:bookmark-rounded" : "material-symbols:bookmark-outline-rounded"} width="16" />
          {isSubscribed ? "已收藏" : "收藏歌单"}
        </button>
      {/if}

      <button type="button" onclick={() => void load(true)} disabled={refreshing || loading}
              title={$t("nplaylist.refresh")} aria-label={$t("nplaylist.refresh")}
              class="h-10 w-10 inline-flex items-center justify-center rounded-xl cursor-pointer border border-(--rg-bd) text-(--rg-mu) hover:text-(--rg-tx) disabled:opacity-50">
        <Icon icon="material-symbols:refresh-rounded" width="18" class={refreshing ? "animate-spin" : ""} />
      </button>
    </div>
  </div>

  <div class="flex-1 min-h-0 overflow-y-auto scrollbar-app px-4 md:pl-8 md:pr-14 py-3 pb-16">
    {#if loading}
      <div class="flex items-center justify-center py-20 text-(--rg-mu)"><Icon icon="material-symbols:progress-activity" width="28" class="animate-spin" /></div>
    {:else if !songs.length}
      <div class="flex flex-col items-center justify-center text-center py-20 text-(--rg-mu)">
        <Icon icon="material-symbols:music-off-rounded" width="40" />
        <p class="mt-3 text-sm">{$t("nplaylist.empty")}</p>
      </div>
    {:else}
      <div class="flex flex-col gap-0.5">
        {#each songs as s, i (s.id)}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            class="group grid grid-cols-[26px_44px_minmax(0,1fr)_auto] items-center gap-3 px-2.5 py-2 rounded-xl transition-colors hover:bg-(--rg-hover)"
            oncontextmenu={(e) => openTrackMenu(e, s)}
          >
            <span class="text-center text-[12px] tabular-nums text-(--rg-mu)">{i + 1}</span>
            {#if coverOfSong(s)}
              <img src={coverOfSong(s)} alt="" class="w-11 h-11 rounded-lg object-cover bg-(--rg-s2)" />
            {:else}
              <span class="w-11 h-11 rounded-lg flex items-center justify-center bg-(--rg-s2) text-(--rg-mu)"><Icon icon="material-symbols:music-note-rounded" width="18" /></span>
            {/if}
            <div class="min-w-0">
              <p class="text-[14px] font-semibold truncate text-(--rg-tx)">{s.name}</p>
              <p class="text-[12.5px] truncate text-(--rg-mu)">{[artistOf(s), albumOf(s)].filter(Boolean).join(" · ")}</p>
            </div>
            <div class="flex items-center gap-1.5">
              <span class="text-[12px] tabular-nums text-(--rg-mu) max-sm:hidden">{fmt(durationOf(s))}</span>
              <LikeButton songId={s.id} class="w-8 h-8 rounded-full hover:bg-(--rg-hover)" />
              {#if isCreator}
                <button
                  type="button"
                  onclick={() => void handleDeleteTrack(s)}
                  title="从歌单删除"
                  aria-label="从歌单删除"
                  class="w-8 h-8 rounded-full flex items-center justify-center cursor-pointer text-(--rg-mu) hover:text-red-500 hover:bg-red-500/15 transition-colors"
                >
                  <Icon icon="material-symbols:delete-outline-rounded" width="16" />
                </button>
              {/if}
              <button type="button" onclick={() => void playNeteaseSongs(songs, i)}
                      title={$t("online.play")} aria-label={$t("online.play")}
                      class="w-8 h-8 rounded-full flex items-center justify-center cursor-pointer bg-(--rg-g) text-(--rg-on-g) hover:brightness-110">
                <Icon icon="material-symbols:play-arrow-rounded" width="18" />
              </button>
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </div>
</div>

{#if menu}
  <TrackContextMenu
    track={{
      id: menu.song.id,
      path: `netease://${menu.song.id}/${encodeURIComponent(menu.song.name)}`,
      title: menu.song.name,
      artist: artistOf(menu.song),
      duration: Math.round(durationOf(menu.song) / 1000),
      thumbnail_path: coverOfSong(menu.song),
    }}
    x={menu.x}
    y={menu.y}
    showDelete={isCreator}
    deleteLabel="从歌单中删除"
    ondelete={() => {
      if (menu?.song) void handleDeleteTrack(menu.song);
    }}
    onclose={() => (menu = null)}
  />
{/if}
