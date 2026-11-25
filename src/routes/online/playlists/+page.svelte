<script lang="ts">
  // 网易云「我的歌单」海报墙。歌单元数据先入库到统一目录 playlist_sources，
  // 之后整页从本地目录渲染；曲目在打开歌单详情时才 lazy 加载并入库。
  import Icon from "@iconify/svelte";
  import { onMount } from "svelte";
  import { t } from "#lib/i18n";
  import { musicApi } from "#lib/services/musicapi";
  import { toasts } from "#lib/stores/ui/toast.store";
  import PlaylistCard from "#lib/components/playlist/PlaylistCard.svelte";

  // 统一歌单目录行（后端 PlaylistSource 的字段子集）。
  type PlaylistSource = {
    id: number;
    kind: string;
    remote_id: string | null;
    name: string;
    description?: string | null;
    cover_url?: string | null;
    cover_override?: string | null;
    track_count: number;
    pinned: number;
    extra?: string | null;
  };

  // 「我喜欢的音乐」= likelist（specialType=5），它对应本地 Liked tracks。
  // specialType 存在 extra（完整歌单 JSON）里。
  const isLikedList = (s: PlaylistSource): boolean => {
    try {
      return JSON.parse(s.extra ?? "{}")?.specialType === 5;
    } catch {
      return false;
    }
  };

  const coverOf = (s: PlaylistSource) => s.cover_override || s.cover_url || null;

  const DEFAULT_UID = "10934775";
  const COULEURS = ["#16a34a", "#0ea5e9", "#8b5cf6", "#f59e0b", "#ec4899", "#14b8a6"];

  let uid = $state(DEFAULT_UID);
  let loading = $state(false);
  let loaded = $state(false);
  let sources = $state<PlaylistSource[]>([]);

  onMount(() => {
    try {
      uid = localStorage.getItem("netease:uid") || DEFAULT_UID;
    } catch { /* stockage indisponible */ }
    void load();
  });

  async function load() {
    if (!/^\d+$/.test(uid.trim())) {
      toasts.push({ type: "error", title: $t("nplaylist.title"), message: $t("nplaylist.invalid_uid") });
      return;
    }
    loading = true;
    try {
      // 先同步元数据入库，返回统一目录；页面从此只读本地目录。
      const r: any = await musicApi.syncNeteasePlaylists(uid.trim());
      sources = Array.isArray(r?.sources) ? r.sources.filter((s: PlaylistSource) => s.kind === "netease") : [];
      loaded = true;
      try { localStorage.setItem("netease:uid", uid.trim()); } catch { /* ignore */ }
    } catch (e) {
      toasts.push({ type: "error", title: $t("nplaylist.title"), message: String(e) });
    } finally {
      loading = false;
    }
  }

  // 置顶/取消置顶：写库后本地同步状态，避免整页重载。
  async function togglePin(s: PlaylistSource) {
    const next = s.pinned ? 0 : 1;
    try {
      await musicApi.playlistSourcePin(s.id, !!next);
      sources = sources.map((x) => (x.id === s.id ? { ...x, pinned: next } : x));
    } catch (e) {
      toasts.push({ type: "error", title: $t("nplaylist.title"), message: String(e) });
    }
  }

  let cloudMenu = $state<{ x: number; y: number; source: PlaylistSource } | null>(null);

  async function handleUnsubscribe(s: PlaylistSource) {
    if (!s.remote_id) return;
    try {
      await musicApi.playlistSubscribe(Number(s.remote_id), 2);
      sources = sources.filter((x) => x.id !== s.id);
      toasts.push({
        type: "success",
        title: "已取消收藏歌单",
        message: s.name,
      });
    } catch (e: any) {
      toasts.push({
        type: "error",
        title: "取消收藏失败",
        message: typeof e === "string" ? e : (e?.message ?? "取消收藏失败"),
      });
    }
  }

  const countLabel = (n = 0) => $t("nplaylist.tracks").replace("{n}", String(n));
  const hrefOf = (s: PlaylistSource) => (isLikedList(s) ? "/playlist/liked" : `/online/playlists/${s.remote_id}`);
</script>

<div class="biblio-maquette flex flex-col h-full">
  <div class="shrink-0 flex flex-wrap items-center gap-x-5 gap-y-3 px-4 md:pl-8 md:pr-14 pt-6 pb-4">
    <div class="w-16 h-16 shrink-0 rounded-2xl border flex items-center justify-center text-(--rg-g)
                bg-(--rg-gbg) border-(--rg-gbd) dark:bg-linear-145 dark:from-[#15402a] dark:to-[#0e2519] max-sm:w-12 max-sm:h-12">
      <Icon icon="material-symbols:library-music-rounded" width="30" />
    </div>
    <div class="flex-[1_1_260px] min-w-56">
      <p class="text-xs font-bold uppercase tracking-widest text-(--rg-mu)">{$t("nplaylist.kicker")}</p>
      <h1 class="mt-0.5 text-[30px] max-sm:text-2xl font-extrabold tracking-[-0.02em] leading-tight text-(--rg-tx)">{$t("nplaylist.title")}</h1>
      <p class="mt-1 text-[13px] text-(--rg-mu)">{$t("nplaylist.subtitle")}</p>
    </div>
    <div class="flex items-center gap-2">
      <label class="flex items-center gap-2 h-10 px-3 rounded-xl border bg-(--rg-carte) border-(--rg-bd) text-[13px] text-(--rg-mu)">
        {$t("nplaylist.uid")}
        <input bind:value={uid} inputmode="numeric"
               onkeydown={(e) => { if (e.key === "Enter") void load(); }}
               aria-label={$t("nplaylist.uid")}
               class="w-28 bg-transparent outline-none font-mono text-(--rg-tx)" />
      </label>
      <button type="button" onclick={() => void load()} disabled={loading}
              class="h-10 px-4 inline-flex items-center gap-2 rounded-xl cursor-pointer text-sm font-bold bg-(--rg-g) text-(--rg-on-g) hover:brightness-110 disabled:opacity-50">
        <Icon icon={loading ? "material-symbols:progress-activity" : "material-symbols:refresh-rounded"} width="18" class={loading ? "animate-spin" : ""} />
        {$t("nplaylist.load")}
      </button>
    </div>
  </div>

  <div class="flex-1 min-h-0 overflow-y-auto scrollbar-app px-4 md:pl-8 md:pr-14 py-5 pb-16">
    {#if loading}
      <div class="flex items-center justify-center py-20 text-(--rg-mu)"><Icon icon="material-symbols:progress-activity" width="28" class="animate-spin" /></div>
    {:else if !sources.length}
      <div class="flex flex-col items-center justify-center text-center py-20 text-(--rg-mu)">
        <Icon icon="material-symbols:library-music-rounded" width="44" />
        <p class="mt-3 text-sm">{loaded ? $t("nplaylist.empty") : $t("nplaylist.loading")}</p>
      </div>
    {:else}
      <div class="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-4 xl:grid-cols-5 2xl:grid-cols-6 gap-5">
        {#each sources as s, i (s.id)}
          <PlaylistCard
            href={hrefOf(s)}
            nom={s.name}
            sousTitre={`${isLikedList(s) ? `${$t("nplaylist.liked_badge")} · ` : ""}${countLabel(s.track_count ?? 0)}`}
            couleur={isLikedList(s) ? "#f43f5e" : COULEURS[i % COULEURS.length]}
            icone={isLikedList(s) ? "material-symbols:favorite-rounded" : "material-symbols:album-rounded"}
            couvertures={coverOf(s) ? [coverOf(s) as string] : []}
            epinglee={!!s.pinned}
            onepingler={() => void togglePin(s)}
            onmenu={(x, y) => (cloudMenu = { x, y, source: s })}
          />
        {/each}
      </div>
    {/if}
  </div>
</div>

{#if cloudMenu}
  <button
    type="button"
    class="fixed inset-0 z-9998 cursor-default"
    onclick={() => (cloudMenu = null)}
    oncontextmenu={(e) => { e.preventDefault(); cloudMenu = null; }}
    aria-label={$t("menu.close_menu")}
  ></button>
  <div
    role="menu"
    tabindex="-1"
    oncontextmenu={(e) => e.preventDefault()}
    class="fixed z-[9999] w-48 py-1.5
           bg-(--rg-carte) dark:bg-(--rg-s2) 
           border border-(--rg-bd) dark:border-[#2a312d]
           rounded-xl shadow-[0_18px_40px_rgba(0,0,0,0.18)] dark:shadow-[0_18px_40px_rgba(0,0,0,0.6)] 
           overflow-hidden"
    style="left: {Math.min(cloudMenu.x, 800)}px; top: {Math.min(cloudMenu.y, 600)}px;"
  >
    <a
      href={hrefOf(cloudMenu.source)}
      class="w-full flex items-center gap-2.5 px-3.5 py-2 text-sm text-left cursor-pointer
             text-(--rg-tx) hover:bg-(--rg-hover) transition-colors"
      onclick={() => (cloudMenu = null)}
    >
      <Icon icon="lucide:external-link" width="14" class="opacity-60" />
      <span>查看详情</span>
    </a>
    <button
      type="button"
      class="w-full flex items-center gap-2.5 px-3.5 py-2 text-sm text-left cursor-pointer
             text-(--rg-tx) hover:bg-(--rg-hover) transition-colors"
      onclick={() => {
        if (cloudMenu) void togglePin(cloudMenu.source);
        cloudMenu = null;
      }}
    >
      <Icon icon={cloudMenu.source.pinned ? "material-symbols:keep-off-outline-rounded" : "material-symbols:keep-rounded"} width="14" class="opacity-60" />
      <span>{cloudMenu.source.pinned ? $t("sidebar.unpin") : $t("sidebar.pin")}</span>
    </button>
    {#if !isLikedList(cloudMenu.source)}
      <div class="h-px mx-2 my-1 bg-(--rg-bd) dark:bg-white/8"></div>
      <button
        type="button"
        class="w-full flex items-center gap-2.5 px-3.5 py-2 text-sm text-left cursor-pointer
               text-red-600 dark:text-red-400 hover:bg-red-500/15 transition-colors"
        onclick={() => {
          if (cloudMenu) void handleUnsubscribe(cloudMenu.source);
          cloudMenu = null;
        }}
      >
        <Icon icon="material-symbols:bookmark-remove-outline-rounded" width="14" class="opacity-60" />
        <span>取消收藏歌单</span>
      </button>
    {/if}
  </div>
{/if}
