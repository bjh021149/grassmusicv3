<script lang="ts">
  // 在线音乐：网易云搜索 + 四轨歌词预览 + local→cloud 同步（alist 上传 / meta·version 回写）。
  // 只调用已有的 musicApi TS 封装，后端命令与配置均未在此页面改动。
  import Icon from "@iconify/svelte";
  import { t } from "#lib/i18n";
  import { onMount, onDestroy } from "svelte";
  import { toasts } from "#lib/stores/ui/toast.store";
  import { musicApi, type ParsedLyric, type LyricTrack } from "#lib/services/musicapi";
  import { catalogApi } from "#lib/services/catalog";
  import KaraokeLyrics from "#lib/components/lyrics/KaraokeLyrics.svelte";
  import { playNeteaseSongs, withNeteaseCovers, coverOf } from "#lib/services/neteasePlay";
  import TrackContextMenu from "#lib/components/ui/contextmenu/TrackContextMenu.svelte";

  let contextMenu = $state<{ track: any; x: number; y: number } | null>(null);

  type Song = {
    id: number;
    name: string;
    artists?: { name: string }[];
    ar?: { name: string }[];
    album?: { name: string };
    al?: { name: string };
    duration?: number;
    dt?: number;
  };

  const LEVELS = ["standard", "excellent", "higher", "lossless", "hires"];
  type LyricTab = "lrc" | "tlyric" | "yrc" | "romalrc" | "klyric";

  let status = $state<Record<string, boolean>>({});
  let statusLoading = $state(true);
  let keyword = $state("");
  let searching = $state(false);
  let searched = $state(false);
  let songs = $state<Song[]>([]);
  let mediaIds = $state<Record<string, string>>({});

  let selected = $state<Set<number>>(new Set());
  // 实测：本网易 API 上 excellent/high 恒返回空直链（code -110），hires 可用。
  let level = $state("hires");
  let uploadAssets = $state(true);
  let syncing = $state(false);
  let results = $state<any[]>([]);

  let lyricSong = $state<Song | null>(null);
  let lyric = $state<ParsedLyric | null>(null);
  let lyricLoading = $state(false);
  let lyricTab = $state<LyricTab>("lrc");
  let lyricTrack = $derived<LyricTrack | null>(lyric ? (lyric as any)[lyricTab] ?? null : null);

  // ── 预览播放头（RAF 插值） ──
  // 在线页是「搜索预览」场景，歌未必在播，故不用 player.jsPosition；
  // 自己用 requestAnimationFrame 按真实时间推进，逐字高亮才能平滑到「半字」。
  let previewMs = $state(0);
  let previewPlaying = $state(false);
  let rafId = 0;
  let lastFrame = 0;
  let previewEnd = $derived.by(() => {
    const lines = lyricTrack?.lines ?? [];
    const tail = lines.length ? lines[lines.length - 1].end_ms : 0;
    return Math.max(tail, durationOf(lyricSong ?? { id: 0, name: "" }));
  });

  function tick(now: number) {
    if (!previewPlaying) return;
    const dt = lastFrame ? now - lastFrame : 0;
    lastFrame = now;
    previewMs = Math.min(previewEnd, previewMs + dt);
    if (previewMs >= previewEnd) {
      previewPlaying = false;
      return;
    }
    rafId = requestAnimationFrame(tick);
  }
  function togglePreview() {
    if (previewPlaying) {
      previewPlaying = false;
      cancelAnimationFrame(rafId);
      return;
    }
    if (previewMs >= previewEnd) previewMs = 0;
    previewPlaying = true;
    lastFrame = 0;
    rafId = requestAnimationFrame(tick);
  }
  function seekPreview(ms: number) {
    previewMs = Math.max(0, Math.min(previewEnd, ms));
  }
  function resetPreview() {
    previewPlaying = false;
    cancelAnimationFrame(rafId);
    previewMs = 0;
  }
  onDestroy(() => { cancelAnimationFrame(rafId); });

  const fmt = (ms: number) => {
    const s = Math.max(0, Math.floor((ms || 0) / 1000));
    return `${String(Math.floor(s / 60)).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`;
  };
  const artistOf = (s: Song) => (s.artists ?? s.ar ?? []).map((a) => a.name).join(" / ");
  const albumOf = (s: Song) => (s.album ?? s.al)?.name ?? "";
  const durationOf = (s: Song) => s.duration ?? s.dt ?? 0;

  onMount(() => { void refreshStatus(); });

  async function refreshStatus() {
    statusLoading = true;
    try {
      status = await musicApi.status();
    } catch (e) {
      toasts.push({ type: "error", title: $t("online.title"), message: String(e) });
    } finally {
      statusLoading = false;
    }
  }

  async function doSearch() {
    const q = keyword.trim();
    if (!q || searching) return;
    searching = true;
    searched = true;
    try {
      const r: any = await musicApi.search(q, 1, 30, 0);
      const list: Song[] = r?.result?.songs ?? [];
      songs = list;
      selected = new Set();

      // 搜索结果不含封面 URL / media_id：封面写回曲目对象（展示与播放共用），id 本地补。
      mediaIds = {};
      if (list.length) {
        void withNeteaseCovers(list)
          .then((enriched) => { if (q === keyword.trim()) songs = enriched; })
          .catch(() => {});
        for (const s of list) {
          const singer = (s.ar ?? s.artists ?? []).map((a) => a.name).join(" / ");
          void catalogApi.mediaId("song", s.name, s.al?.name ?? s.album?.name ?? "", singer).then((id: string) => {
            mediaIds = { ...mediaIds, [String(s.id)]: id };
          }).catch(() => {});
        }
      }
    } catch (e) {
      songs = [];
      toasts.push({ type: "error", title: $t("online.search"), message: String(e) });
    } finally {
      searching = false;
    }
  }

  function toggle(id: number) {
    const n = new Set(selected);
    if (n.has(id)) n.delete(id); else n.add(id);
    selected = n;
  }
  function selectAll() { selected = new Set(songs.map((s) => s.id)); }
  function clearSel() { selected = new Set(); }

  async function syncOne(s: Song) {
    if (syncing) return;
    syncing = true;
    try {
      const r = await musicApi.flowSyncSong(String(s.id), level, uploadAssets);
      results = [r, ...results].slice(0, 30);
      toasts.push({
        type: (r as any)?.ok ? "success" : "error",
        title: $t("online.sync"),
        message: `${s.name} · ${(r as any)?.ok ? $t("online.ok") : $t("online.failed")}`,
      });
    } catch (e) {
      toasts.push({ type: "error", title: $t("online.sync"), message: String(e) });
    } finally {
      syncing = false;
    }
  }

  async function syncBatch() {
    const ids = [...selected].map(String);
    if (!ids.length || syncing) return;
    syncing = true;
    try {
      const r: any = await musicApi.flowSyncSongs(ids, level, uploadAssets);
      results = [...(r?.results ?? []), ...results].slice(0, 30);
      toasts.push({
        type: r?.failed ? "error" : "success",
        title: $t("online.sync_batch"),
        message: $t("online.batch_done").replace("{ok}", String(r?.ok ?? 0)).replace("{failed}", String(r?.failed ?? 0)),
      });
    } catch (e) {
      toasts.push({ type: "error", title: $t("online.sync_batch"), message: String(e) });
    } finally {
      syncing = false;
    }
  }

  // 默认轨按「歌词格式」挑，不按轨名写死：优先含逐字数据(words)的轨，
  // 其次第一个有内容的轨。这样任一轨只要本身是逐字格式就会被优先展示。
  function pickDefaultLyricTab(p: ParsedLyric | null): LyricTab {
    if (!p) return "lrc";
    const order: LyricTab[] = ["lrc", "tlyric", "yrc", "romalrc", "klyric"];
    const track = (k: LyricTab) => (p as any)[k] as LyricTrack | undefined;
    const wordTrack = order.find((k) => {
      const tr = track(k);
      return !!tr?.has_content && !!tr.lines?.some((l) => l.words && l.words.length > 0);
    });
    if (wordTrack) return wordTrack;
    return order.find((k) => !!track(k)?.has_content) ?? "lrc";
  }

  async function openLyric(s: Song) {
    resetPreview();
    lyricSong = s;
    lyric = null;
    lyricLoading = true;
    // 打开歌词即「浏览这首歌」：顺带把 song 的 metadata 补进统一目录。
    void catalogApi.songView(s).catch(() => {});
    try {
      lyric = await musicApi.lyricParsed(String(s.id), durationOf(s));
      lyricTab = pickDefaultLyricTab(lyric);
    } catch (e) {
      toasts.push({ type: "error", title: $t("online.lyrics"), message: String(e) });
    } finally {
      lyricLoading = false;
    }
  }
  const LYRIC_TABS: { value: LyricTab; label: string }[] = [
    { value: "lrc", label: "LRC" },
    { value: "tlyric", label: "online.translation" },
    { value: "yrc", label: "YRC" },
    { value: "romalrc", label: "online.romaji" },
    { value: "klyric", label: "online.karaoke" },
  ];
</script>

<div class="biblio-maquette flex flex-col h-full">
  <!-- 头部 -->
  <div class="shrink-0 flex flex-wrap items-center gap-x-5 gap-y-3 px-4 md:pl-8 md:pr-14 pt-6 pb-4">
    <div class="w-16 h-16 shrink-0 rounded-2xl border flex items-center justify-center text-(--rg-g)
                bg-(--rg-gbg) border-(--rg-gbd) dark:bg-linear-145 dark:from-[#15402a] dark:to-[#0e2519] max-sm:w-12 max-sm:h-12">
      <Icon icon="material-symbols:cloud-sync-rounded" width="30" />
    </div>
    <div class="flex-[1_1_260px] min-w-56">
      <p class="text-xs font-bold uppercase tracking-widest text-(--rg-mu)">{$t("online.kicker")}</p>
      <h1 class="mt-0.5 text-[30px] max-sm:text-2xl font-extrabold tracking-[-0.02em] leading-tight text-(--rg-tx)">{$t("online.title")}</h1>
      <p class="mt-1 text-[13px] text-(--rg-mu)">{$t("online.subtitle")}</p>
    </div>
    <div class="flex items-center gap-2">
      {#if statusLoading}
        <span class="text-[13px] text-(--rg-mu)">{$t("common.loading")}</span>
      {:else}
        {#each [["netease", "online.svc_netease"], ["alist", "online.svc_alist"], ["metadata", "online.svc_meta"]] as [key, label] (key)}
          <span class="inline-flex items-center gap-1.5 px-2 py-1 rounded-lg border text-[12px] font-semibold bg-(--rg-carte) border-(--rg-bd) text-(--rg-tx2)"
                title={label}>
            <span class="w-2 h-2 rounded-full {status[key as string] ? 'bg-emerald-500' : 'bg-red-500'}"></span>
            {$t(label as string)}
          </span>
        {/each}
      {/if}
      <button type="button" onclick={refreshStatus} title={$t("online.refresh")} aria-label={$t("online.refresh")}
              class="w-8 h-8 rounded-lg flex items-center justify-center cursor-pointer text-(--rg-mu) hover:text-(--rg-tx) hover:bg-(--rg-s2)">
        <Icon icon="material-symbols:refresh-rounded" width="19" />
      </button>
    </div>
  </div>

  <!-- 搜索栏 -->
  <div class="shrink-0 flex flex-wrap items-center gap-2 px-4 md:pl-8 md:pr-14 py-3 border-t border-(--rg-line)">
    <div class="flex-[1_1_280px] min-w-48 flex items-center gap-2 h-10 px-3 rounded-xl border bg-(--rg-carte) border-(--rg-bd) focus-within:border-(--rg-gbd)">
      <Icon icon="material-symbols:search-rounded" width="18" class="text-(--rg-mu)" />
      <input bind:value={keyword} onkeydown={(e) => { if (e.key === "Enter") void doSearch(); }}
             type="text" placeholder={$t("online.search_placeholder")} aria-label={$t("online.search")}
             class="flex-1 min-w-0 bg-transparent outline-none text-sm text-(--rg-tx) placeholder:text-(--rg-mu)" />
    </div>
    <button type="button" onclick={() => void doSearch()} disabled={searching || !keyword.trim()}
            class="h-10 px-4 inline-flex items-center gap-2 rounded-xl cursor-pointer text-sm font-bold bg-(--rg-g) text-(--rg-on-g) hover:brightness-110 transition disabled:opacity-50 disabled:cursor-wait">
      <Icon icon={searching ? "material-symbols:progress-activity" : "material-symbols:search-rounded"} width="18" class={searching ? "animate-spin" : ""} />
      {$t("online.search")}
    </button>
  </div>

  <!-- 同步选项 -->
  <div class="shrink-0 flex flex-wrap items-center gap-x-5 gap-y-2 px-4 md:pl-8 md:pr-14 py-2.5 border-t border-(--rg-line) text-[13px]">
    <span class="font-semibold text-(--rg-tx2)">{$t("online.quality")}</span>
    <div class="flex flex-wrap items-center gap-1">
      {#each LEVELS as lv (lv)}
        <button type="button" onclick={() => (level = lv)}
                class="px-2.5 py-1 rounded-lg border cursor-pointer text-[12px] font-semibold transition
                       {level === lv ? 'bg-(--rg-gbg) border-(--rg-gbd) text-(--rg-gtx)' : 'bg-(--rg-carte) border-(--rg-bd) text-(--rg-tx2) hover:border-(--rg-bd2)'}">
          {$t(`online.level_${lv}`)}
        </button>
      {/each}
    </div>
    <label class="inline-flex items-center gap-2 cursor-pointer text-(--rg-tx2)">
      <input type="checkbox" bind:checked={uploadAssets} class="accent-(--rg-g) w-4 h-4" />
      <span>{$t("online.upload_assets")}</span>
    </label>
    <span class="flex-1"></span>
    {#if songs.length}
      <button type="button" onclick={selectAll} class="cursor-pointer text-(--rg-gtx) hover:underline text-[12px] font-semibold">{$t("online.select_all")}</button>
      <button type="button" onclick={clearSel} class="cursor-pointer text-(--rg-mu) hover:underline text-[12px]">{$t("online.clear")}</button>
      <span class="text-(--rg-mu)">{$t("online.selected").replace("{n}", String(selected.size))}</span>
      <button type="button" onclick={() => void syncBatch()} disabled={syncing || selected.size === 0}
              class="h-8 px-3 inline-flex items-center gap-1.5 rounded-lg cursor-pointer text-[12px] font-bold bg-(--rg-g) text-(--rg-on-g) hover:brightness-110 disabled:opacity-50 disabled:cursor-wait">
        <Icon icon={syncing ? "material-symbols:progress-activity" : "material-symbols:cloud-upload-rounded"} width="16" class={syncing ? "animate-spin" : ""} />
        {$t("online.sync_batch")}
      </button>
    {/if}
  </div>

  <!-- 结果 + 详情 -->
  <div class="flex-1 min-h-0 overflow-y-auto scrollbar-app px-4 md:pl-8 md:pr-14 py-4 pb-16">
    {#if !searched}
      <div class="flex flex-col items-center justify-center text-center py-20 text-(--rg-mu)">
        <Icon icon="material-symbols:travel-explore-rounded" width="44" />
        <p class="mt-3 text-sm">{$t("online.hint")}</p>
      </div>
    {:else if searching && !songs.length}
      <div class="flex items-center justify-center py-16 text-(--rg-mu)"><Icon icon="material-symbols:progress-activity" width="26" class="animate-spin" /></div>
    {:else if !songs.length}
      <div class="flex flex-col items-center justify-center text-center py-20 text-(--rg-mu)">
        <Icon icon="material-symbols:search-off-rounded" width="40" />
        <p class="mt-3 text-sm">{$t("online.no_results")}</p>
      </div>
    {:else}
      <div class="grid grid-cols-1 xl:grid-cols-[minmax(0,1fr)_minmax(340px,0.85fr)] gap-6">
        <!-- 歌曲列表 -->
        <div class="min-w-0 flex flex-col gap-1">
          {#each songs as s, i (s.id)}
            {@const mid = mediaIds[String(s.id)] ?? ""}
            {@const cover = coverOf(s)}
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div
              class="group grid grid-cols-[22px_48px_minmax(0,1fr)_auto] items-center gap-3 px-2.5 py-2 rounded-xl transition-colors hover:bg-(--rg-hover)"
              oncontextmenu={(e) => {
                e.preventDefault();
                contextMenu = {
                  x: e.clientX,
                  y: e.clientY,
                  track: {
                    id: String(s.id),
                    path: `netease://${s.id}/${encodeURIComponent(s.name)}`,
                    title: s.name,
                    artist: artistOf(s),
                    album: albumOf(s),
                    duration: durationOf(s) / 1000,
                    cover: cover
                  }
                };
              }}
            >
              <input type="checkbox" checked={selected.has(s.id)} onchange={() => toggle(s.id)}
                     aria-label={$t("online.select")} class="accent-(--rg-g) w-4 h-4 cursor-pointer" />
              {#if cover}
                <img src={cover} alt="" class="w-12 h-12 rounded-lg object-cover bg-(--rg-s2)" />
              {:else}
                <span class="w-12 h-12 rounded-lg flex items-center justify-center bg-(--rg-s2) text-(--rg-mu)"><Icon icon="material-symbols:music-note-rounded" width="20" /></span>
              {/if}
              <div class="min-w-0">
                <button type="button" onclick={() => void playNeteaseSongs(songs, i)}
                        class="block max-w-full text-[14px] font-semibold truncate text-left cursor-pointer text-(--rg-tx) hover:text-(--rg-gtx) hover:underline"
                        title={$t("online.play")} aria-label={$t("online.play")}>{s.name}</button>
                <p class="text-[12.5px] truncate text-(--rg-mu)">{[artistOf(s), albumOf(s)].filter(Boolean).join(" · ")}</p>
                {#if mid}<p class="text-[10.5px] truncate text-(--rg-mu) font-mono" title={mid}>{mid.slice(0, 16)}…</p>{/if}
              </div>
              <div class="flex items-center gap-1.5">
                <span class="text-[12px] tabular-nums text-(--rg-mu) max-sm:hidden">{fmt(durationOf(s))}</span>
                <button type="button" onclick={() => void playNeteaseSongs(songs, i)} title={$t("online.play")} aria-label={$t("online.play")}
                        class="w-8 h-8 rounded-full flex items-center justify-center cursor-pointer bg-(--rg-g) text-(--rg-on-g) hover:brightness-110">
                  <Icon icon="material-symbols:play-arrow-rounded" width="18" />
                </button>
                <button type="button" onclick={() => void openLyric(s)} title={$t("online.lyrics")} aria-label={$t("online.lyrics")}
                        class="w-8 h-8 rounded-lg flex items-center justify-center cursor-pointer text-(--rg-mu) hover:text-(--rg-tx) hover:bg-(--rg-s2)">
                  <Icon icon="material-symbols:lyrics-rounded" width="18" />
                </button>
                <button type="button" onclick={() => void syncOne(s)} disabled={syncing} title={$t("online.sync")} aria-label={$t("online.sync")}
                        class="w-8 h-8 rounded-lg flex items-center justify-center cursor-pointer text-(--rg-g) hover:bg-(--rg-gbg) disabled:opacity-50">
                  <Icon icon="material-symbols:cloud-upload-rounded" width="18" />
                </button>
                <button type="button" onclick={(e) => {
                  e.stopPropagation();
                  const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
                  contextMenu = {
                    x: r.left,
                    y: r.bottom,
                    track: {
                      id: String(s.id),
                      path: `netease://${s.id}/${encodeURIComponent(s.name)}`,
                      title: s.name,
                      artist: artistOf(s),
                      album: albumOf(s),
                      duration: durationOf(s) / 1000,
                      cover: cover
                    }
                  };
                }} title="更多操作" class="w-8 h-8 rounded-lg flex items-center justify-center cursor-pointer text-(--rg-mu) hover:text-(--rg-tx) hover:bg-(--rg-s2)">
                  <Icon icon="material-symbols:more-vert" width="18" />
                </button>
              </div>
            </div>
          {/each}
        </div>

        <!-- 侧栏：歌词预览 + 同步结果 -->
        <aside class="min-w-0 flex flex-col gap-4">
          <div class="rounded-2xl border bg-(--rg-carte) border-(--rg-bd) overflow-hidden">
            <div class="flex items-center gap-2 px-4 py-3 border-b border-(--rg-line)">
              <Icon icon="material-symbols:lyrics-rounded" width="18" class="text-(--rg-g)" />
              <p class="text-sm font-bold text-(--rg-tx) truncate">{$t("online.lyrics")}{lyricSong ? ` · ${lyricSong.name}` : ""}</p>
            </div>
            {#if !lyricSong}
              <p class="px-4 py-8 text-center text-[13px] text-(--rg-mu)">{$t("online.lyric_hint")}</p>
            {:else if lyricLoading}
              <div class="flex items-center justify-center py-8 text-(--rg-mu)"><Icon icon="material-symbols:progress-activity" width="22" class="animate-spin" /></div>
            {:else if lyric}
              <div class="px-3 py-2 border-b border-(--rg-line)">
                <div class="flex flex-wrap gap-1">
                  {#each LYRIC_TABS as tab (tab.value)}
                    <button type="button" onclick={() => { lyricTab = tab.value; resetPreview(); }}
                            class="px-2 py-1 rounded-lg text-[11px] font-bold cursor-pointer border transition
                                   {lyricTab === tab.value ? 'bg-(--rg-gbg) border-(--rg-gbd) text-(--rg-gtx)' : 'bg-transparent border-transparent text-(--rg-mu) hover:text-(--rg-tx)'}">
                      {$t(tab.label)}
                    </button>
                  {/each}
                </div>
              </div>
              <!-- 预览播放头：逐字高亮（含半字填充）靠它推进 -->
              <div class="flex items-center gap-2 px-4 py-2 border-b border-(--rg-line)">
                <button type="button" onclick={togglePreview}
                        title={previewPlaying ? $t("online.pause") : $t("online.play_preview")}
                        aria-label={previewPlaying ? $t("online.pause") : $t("online.play_preview")}
                        class="w-8 h-8 shrink-0 rounded-full flex items-center justify-center cursor-pointer
                               bg-(--rg-g) text-(--rg-on-g) hover:brightness-110">
                  <Icon icon={previewPlaying ? "material-symbols:pause-rounded" : "material-symbols:play-arrow-rounded"} width="18" />
                </button>
                <input type="range" min="0" max={previewEnd || 1} step="1" value={previewMs}
                       oninput={(e) => seekPreview(Number((e.currentTarget as HTMLInputElement).value))}
                       aria-label={$t("online.preview_seek")}
                       class="flex-1 min-w-0 h-1 cursor-pointer accent-(--rg-g)" />
                <span class="shrink-0 text-[11px] tabular-nums text-(--rg-mu)">{fmt(previewMs)} / {fmt(previewEnd)}</span>
              </div>
              <div class="h-80 text-[14px]">
                {#if lyricTrack?.lines?.length}
                  <KaraokeLyrics
                    lines={lyricTrack.lines}
                    currentMs={previewMs}
                    onSeek={seekPreview}
                    hlColor="var(--rg-g)"
                    dimColor="var(--rg-mu)"
                  />
                {:else}
                  <p class="text-(--rg-mu) text-center py-4">{$t("online.empty_track")}</p>
                {/if}
              </div>
            {/if}
          </div>

          <div class="rounded-2xl border bg-(--rg-carte) border-(--rg-bd) overflow-hidden">
            <div class="flex items-center gap-2 px-4 py-3 border-b border-(--rg-line)">
              <Icon icon="material-symbols:cloud-done-rounded" width="18" class="text-(--rg-g)" />
              <p class="text-sm font-bold text-(--rg-tx)">{$t("online.results")}</p>
            </div>
            {#if !results.length}
              <p class="px-4 py-8 text-center text-[13px] text-(--rg-mu)">{$t("online.results_hint")}</p>
            {:else}
              <div class="max-h-96 overflow-y-auto scrollbar-app divide-y divide-(--rg-line)">
                {#each results as r, i (i)}
                  {@const ok = !!r?.ok}
                  <div class="px-4 py-3">
                    <div class="flex items-center justify-between gap-2">
                      <p class="text-[13px] font-bold truncate text-(--rg-tx)">{r?.song_name ?? r?.netease_id ?? "—"}</p>
                      <span class="shrink-0 px-1.5 py-0.5 rounded text-[11px] font-bold {ok ? 'bg-(--rg-gbg) text-(--rg-gtx)' : 'bg-red-500/12 text-red-600 dark:text-red-400'}">
                        {ok ? $t("online.ok") : $t("online.failed")}
                      </span>
                    </div>
                    <p class="mt-0.5 text-[12px] text-(--rg-mu)">{[r?.singer, r?.album].filter(Boolean).join(" · ")}</p>
                    {#if r?.error}<p class="mt-1 text-[12px] text-red-500">{r.error}</p>{/if}
                    {#if r?.assets?.length}
                      <div class="mt-1.5 flex flex-wrap gap-1">
                        {#each r.assets as a (a.kind)}
                          <span class="px-1.5 py-0.5 rounded border border-(--rg-bd) text-[11px] text-(--rg-tx2)" title={a.path}>
                            {a.kind}{a.ok ? "" : " ✕"}
                          </span>
                        {/each}
                      </div>
                    {/if}
                    <p class="mt-1 text-[11px] text-(--rg-mu)">
                      {$t("online.meta_written").replace("{n}", String(r?.meta_write?.written ?? 0))}
                      {$t("online.version_written").replace("{n}", String(r?.version_write?.written ?? 0))}
                    </p>
                  </div>
                {/each}
              </div>
            {/if}
          </div>
        </aside>
      </div>
    {/if}
  </div>
</div>

{#if contextMenu}
  <TrackContextMenu
    track={contextMenu.track}
    x={contextMenu.x}
    y={contextMenu.y}
    onclose={() => (contextMenu = null)}
  />
{/if}
