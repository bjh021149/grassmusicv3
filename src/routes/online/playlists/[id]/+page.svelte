<script lang="ts">
  // 网易歌单详情：曲目在打开时 lazy 加载并入库，之后离线也能列出。
  // 点哪首就从哪首开始，不需要先同步 AList。
  import Icon from "@iconify/svelte";
  import { onMount } from "svelte";
  import { page } from "$app/state";
  import { goto } from "$app/navigation";
  import { t } from "#lib/i18n";
  import { musicApi } from "#lib/services/musicapi";
  import { toasts } from "#lib/stores/ui/toast.store";
  import { durationOf, playNeteaseSongs, type NeteaseSong } from "#lib/services/neteasePlay";
  import LikeButton from "#lib/components/player/LikeButton.svelte";

  // 统一歌单目录行（后端 PlaylistSource 字段子集）。
  type PlaylistSource = {
    id: number;
    name: string;
    description?: string | null;
    cover_url?: string | null;
    cover_override?: string | null;
    track_count: number;
  };

  const id = $derived(page.params.id ?? "");
  let source = $state<PlaylistSource | null>(null);
  let songs = $state<NeteaseSong[]>([]);
  let loading = $state(true);
  let refreshing = $state(false);
  let cached = $state(false);

  onMount(() => { void load(); });

  async function load(force = false) {
    if (force) refreshing = true; else loading = true;
    try {
      // remoteId 直接定位/补登记歌单，并把曲目 lazy 入库；返回曲目与歌单元数据。
      const r: any = await musicApi.neteasePlaylistTracks({ remoteId: id, force });
      songs = Array.isArray(r?.songs) ? r.songs : [];
      source = r?.source ?? null;
      cached = !!r?.cached;
      if (!songs.length) toasts.push({ type: "error", title: $t("nplaylist.title"), message: $t("nplaylist.empty") });
    } catch (e) {
      toasts.push({ type: "error", title: $t("nplaylist.title"), message: String(e) });
    } finally {
      loading = false;
      refreshing = false;
    }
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
      <p class="text-sm font-bold text-(--rg-tx)">{source?.name ?? "—"}</p>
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
          <div class="group grid grid-cols-[26px_44px_minmax(0,1fr)_auto] items-center gap-3 px-2.5 py-2 rounded-xl transition-colors hover:bg-(--rg-hover)">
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
