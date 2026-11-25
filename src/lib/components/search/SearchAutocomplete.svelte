<script lang="ts">
  import { detectOS } from "#lib/helper/tools/osDetection";
  import { sourceFilter } from "#lib/stores/source/sourceFilter.store";
  import { profilSelector } from "#lib/stores/profil/profil.store";
  import Icon from "@iconify/svelte";
  import { invoke } from "@tauri-apps/api/core";
  import CoverImg from "#lib/components/ui/image/CoverImg.svelte";
  import { goto } from "$app/navigation";
  import { handlePlayTrack } from "#lib/actions/player/PlayerAction";
  import { toQueue } from "#lib/mapper/queue/mapQueueTrack";
  import { sidebarStore } from "#lib/stores/ui/sidebar.store";
  import { t } from "#lib/i18n";
  import CloudMark from "#lib/components/ui/status/CloudMark.svelte";
  import { libraryStore } from "#lib/stores/library/library.store";

  import { groupVersions, type SearchHit, type SearchResult } from "#lib/helper/search/searchVersions";
  import { composerHref } from "#lib/types/ui/library/composer/ComposerListView";
  import VersionMarks from "#lib/components/ui/status/VersionMarks.svelte";
  import { activeServers, currentSource } from "#lib/stores/source/source.store";
  import { settingsStore } from "#lib/stores/settings/settings.store";
  import { musicApi } from "#lib/services/musicapi";
  import { playNeteaseSongs, withNeteaseCovers, coverOf, artistOf, albumOf, type NeteaseSong } from "#lib/services/neteasePlay";
  import { withTimeout } from "#lib/helper/tools/asyncTools";
  import TrackContextMenu from "#lib/components/ui/contextmenu/TrackContextMenu.svelte";

  let contextMenu = $state<{ track: any; x: number; y: number } | null>(null);

  let { query = $bindable('') }: { query?: string } = $props();

  let results: SearchResult[] = $state([]);
  // 在线结果不写本地库：只在下拉里展示，点选时整组入队。
  let onlineSongs: NeteaseSong[] = $state([]);

  // « Toutes les sources » : un même résultat local et serveur n'en fait qu'un (version préférée en tête).
  const hits = $derived(groupVersions(results, $libraryStore.libraries, $currentSource === "all" && $activeServers.length > 0,
    $settingsStore.duplicate_version === "server"));

  type Entry =
    | { kind: "local"; hit: SearchHit }
    | { kind: "online"; song: NeteaseSong; index: number };

  // 本地在前、在线在后；键盘导航与点击共用这一份扁平列表。
  const entries = $derived.by((): Entry[] => [
    ...hits.map((hit) => ({ kind: "local" as const, hit })),
    ...onlineSongs.map((song, index) => ({ kind: "online" as const, song, index })),
  ]);

  let loading = $state(false);
  let showDropdown = $state(false);
  let debounceTimer: ReturnType<typeof setTimeout> | null = null;
  let selectedIndex = $state(-1);

  // Pas de recherche différée après la disparition du champ.
  $effect(() => () => { if (debounceTimer) clearTimeout(debounceTimer); });

  function handleInput() {
    if (debounceTimer) clearTimeout(debounceTimer);
    if (query.length < 2) {
      results = [];
      onlineSongs = [];
      loading = false;
      showDropdown = false;
      return;
    }

    debounceTimer = setTimeout(() => doSearch(), 200);
  }

  function doSearch() {
    const demande = query;
    if (demande.length < 2) return;
    loading = true;

    // 本地先到先显示：在线服务不可用/超时不能把本地结果一起拖住。
    void invoke<SearchResult[]>('search', {
      query: demande, limit: 10,
      profilId: $profilSelector.profilSelected?.id ?? 0,
      sourceId: $sourceFilter,
    })
      .then((r) => {
        if (demande !== query) return;
        results = r;
        selectedIndex = -1;
        showDropdown = true;
      })
      .catch(() => { if (demande === query) results = []; })
      .finally(() => { if (demande === query) loading = false; });

    // 在线失败时静默降级为「仅本地」，不弹错打断输入。
    void withTimeout(musicApi.search<any>(demande, 1, 8, 0), 2500)
      .then((r) => {
        if (demande !== query) return;
        const list = (r as any)?.result?.songs;
        onlineSongs = Array.isArray(list) ? list : [];
        selectedIndex = -1;
        showDropdown = true;
        // 搜索结果不带封面 URL：异步写回歌曲对象，展示与播放共用同一份数据。
        if (onlineSongs.length) {
          void withNeteaseCovers(onlineSongs)
            .then((enriched) => { if (demande === query) onlineSongs = enriched; })
            .catch(() => {});
        }
      })
      .catch(() => { if (demande === query) onlineSongs = []; });
  }

  function handleKeydown(e: KeyboardEvent) {
    if (!showDropdown) return;

    if (e.key === 'ArrowDown') {
      e.preventDefault();
      selectedIndex = Math.min(selectedIndex + 1, entries.length - 1);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      selectedIndex = Math.max(selectedIndex - 1, -1);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      if (selectedIndex >= 0 && entries[selectedIndex]) {
        handleEntryClick(entries[selectedIndex]);
      } else if (query.length >= 2) {
        // Aller à la page de résultats complète
        goto(`/search?q=${encodeURIComponent(query)}`);
        close();
      }
    } else if (e.key === 'Escape') {
      close();
    }
  }

  function handleEntryClick(entry: Entry) {
    if (entry.kind === "online") {
      void playNeteaseSongs(onlineSongs, entry.index);
      close();
    } else {
      handleResultClick(entry.hit);
    }
  }

  function handleResultClick(result: SearchResult) {
    if (result.result_type === 'track' && result.path) {
      // Seuls les morceaux de la liste entrent dans la file.
      handlePlayTrack(result.path, toQueue(
        hits.filter((r) => r.result_type === 'track' && r.path)
      ));
    } else if (result.result_type === 'album' && result.library_id) {
      goto(`/library/${result.library_id}/albums/${result.id}`);
    } else if (result.result_type === 'artist' && result.library_id) {
      goto(`/library/${result.library_id}/artists/${result.id}`);
    } else if (result.result_type === 'composer' && result.library_id) {
      goto(composerHref(result.library_id, result.title));
    }
    close();
  }

  // Une version choisie à la main : elle remplace la préférée dans la file.
  function openVersion(hit: SearchHit, r: SearchResult) {
    if (r.result_type === 'track' && r.path) {
      const pistes = hits.filter((x) => x.result_type === 'track' && x.path).map((x) => (x === hit ? { ...r, versions: hit.versions } : x));
      handlePlayTrack(r.path, toQueue(pistes));
      close();
    } else {
      handleResultClick(r);
    }
  }

  function close() {
    showDropdown = false;
    selectedIndex = -1;
    sidebarStore.close();
  }

  function handleFocus() {
    // 无结果时也要展开：底部的「在线音乐工具」入口始终可达。
    if (query.length >= 2) showDropdown = true;
  }

  function handleBlur() {
    // Petit délai pour permettre le clic sur un résultat
    setTimeout(() => { showDropdown = false; }, 200);
  }

  function getIcon(type: string) {
    switch (type) {
      case 'track': return 'lucide:music';
      case 'album': return 'lucide:disc-album';
      case 'artist': return 'lucide:mic-2';
      case 'composer': return 'material-symbols:stylus-note-rounded';
      default: return 'lucide:search';
    }
  }

  function getTypeLabel(type: string) {
    switch (type) {
      case 'track': return $t('track_view.kicker');
      case 'album': return $t('sidebar.album');
      case 'artist': return $t('sidebar.artist');
      case 'composer': return $t('composers_view.kicker');
      default: return '';
    }
  }
  const raccourci = detectOS() === 'macos' ? '⌘ K' : 'Ctrl K';
</script>

<div class="relative w-full">
  <!-- Champ. En contraste élevé, le trait de focus fait le tour du champ (`row`)
       plutôt que de la seule zone de saisie. -->
  <div
    data-focus-ring="row"
    class="group relative flex items-center gap-2.5 h-9 pl-3 pr-1.5 rounded-[10px] border
           transition-[background-color,border-color,box-shadow] duration-150
           bg-white border-(--c-bord) hover:border-(--c-bord2)
           focus-within:border-emerald-500/60 focus-within:shadow-[0_0_0_3px_rgba(34,197,94,0.14)]
           dark:bg-[#131715] dark:border-[#1f2522] dark:hover:border-[#2e3632]
           dark:focus-within:bg-[#151a17] dark:focus-within:border-emerald-500/50
           dark:focus-within:shadow-[0_0_0_3px_rgba(34,197,94,0.12)]"
  >
    {#if loading}
      <Icon icon="lucide:loader-2" class="h-4 w-4 shrink-0 animate-spin text-green-500" />
    {:else}
      <Icon icon="mynaui:search" class="h-4 w-4 shrink-0 transition-colors text-[#5e625d] dark:text-[#8b948f]
                                        group-focus-within:text-emerald-500" />
    {/if}

    <input
      type="search"
      data-focus-ring="none"
      bind:value={query}
      oninput={handleInput}
      onkeydown={handleKeydown}
      onfocus={handleFocus}
      onblur={handleBlur}
      class="w-full bg-transparent outline-none text-[13px]
             dark:text-neutral-100 dark:placeholder:text-[#8b948f]
             text-[#1a1c1a] placeholder:text-[#6f736d]"
      placeholder={$t("search.placeholder")}
      autocomplete="off"
      spellcheck="false"
    />
    <!-- Le raccourci existe (layout) : on le montre tant que le champ est vide. -->
    {#if !query}
      <kbd class="hidden lg:inline-flex group-focus-within:hidden shrink-0 items-center h-5.5 px-1.5 rounded-md border pointer-events-none
                  font-mono text-[10.5px] leading-none text-[#5e625d] dark:text-[#8b948f]
                  border-(--c-bord) dark:border-[#2e3632] bg-(--c-kbd) dark:bg-[#0b0d0c]">{raccourci}</kbd>
    {/if}
  </div>

  <!-- Dropdown résultats : local d'abord, puis les titres网易云. -->
  {#if showDropdown}
    <div class="absolute top-full left-0 right-0 mt-2 z-50
                bg-white dark:bg-neutral-900
                border border-neutral-200/60 dark:border-white/10
                rounded-xl shadow-2xl shadow-black/20
                overflow-hidden max-h-[400px] overflow-y-auto">

      {#if hits.length}
        <div class="px-4 pt-2.5 pb-1 text-[10px] font-bold uppercase tracking-wider text-neutral-400 dark:text-neutral-500">
          {$t("search.local_group")}
        </div>
      {/if}
      {#each hits as result, i (result.id + result.result_type)}
        <!-- Pas un <button> : les pastilles de version, cliquables, sont à l'intérieur. -->
        <div
          role="option"
          tabindex="-1"
          aria-selected={i === selectedIndex}
          onkeydown={(e) => { if (e.key === 'Enter') handleResultClick(result); }}
          class="w-full flex items-center gap-3 px-4 py-2.5 text-left cursor-pointer
                 transition-colors duration-100
                 {i === selectedIndex
                   ? 'bg-green-500/10 dark:bg-green-500/15'
                   : 'hover:bg-neutral-50 dark:hover:bg-white/5'}"
          onclick={() => handleResultClick(result)}
          oncontextmenu={(e) => {
            if (result.result_type === "track") {
              e.preventDefault();
              contextMenu = {
                x: e.clientX,
                y: e.clientY,
                track: {
                  id: result.id,
                  path: result.path,
                  title: result.title,
                  artist: result.subtitle,
                  cover: result.thumbnail_path,
                  library_id: result.library_id
                }
              };
            }
          }}
        >
          <!-- Thumbnail -->
          {#if result.thumbnail_path}
            <CoverImg path={result.thumbnail_path} alt=""
                 class="w-10 h-10 rounded-lg object-cover shrink-0" />
          {:else}
            <div class="w-10 h-10 rounded-lg shrink-0 flex items-center justify-center
                        bg-neutral-100 dark:bg-neutral-800">
              <Icon icon={getIcon(result.result_type)} width="16"
                    class="text-neutral-400" />
            </div>
          {/if}

          <!-- Infos -->
          <div class="flex-1 min-w-0">
            <p class="text-sm font-medium text-neutral-800 dark:text-neutral-200 truncate">
              {#if result.versions.length > 1}
                <VersionMarks versions={result.versions} onopen={(r) => openVersion(result, r)} />
              {:else}
                <CloudMark path={result.path} libraryId={result.library_id} size={13} />
              {/if}{" "}{result.title}
            </p>
            {#if result.subtitle}
              <p class="text-xs text-neutral-500 dark:text-neutral-400 truncate">
                {result.subtitle}
              </p>
            {/if}
          </div>

          <!-- Type badge -->
          <span class="text-[9px] uppercase tracking-wider font-semibold px-1.5 py-0.5 rounded
                       bg-neutral-100 dark:bg-white/5
                       text-neutral-400 dark:text-neutral-500 shrink-0">
            {getTypeLabel(result.result_type)}
          </span>
        </div>
      {/each}

      {#if !entries.length && !loading}
        <p class="px-4 py-6 text-center text-xs text-neutral-400 dark:text-neutral-500">
          {$t("search.no_result_for").replace("{query}", query)}
        </p>
      {/if}

      {#if onlineSongs.length}
        <div class="px-4 pt-2.5 pb-1 text-[10px] font-bold uppercase tracking-wider text-neutral-400 dark:text-neutral-500
                    border-t border-neutral-200/60 dark:border-white/5">
          {$t("search.online_group")}
        </div>
      {/if}
      {#each onlineSongs as song, i (song.id)}
        {@const cover = coverOf(song)}
        {@const actif = hits.length + i === selectedIndex}
        <div
          role="option"
          tabindex="-1"
          aria-selected={actif}
          onkeydown={(e) => { if (e.key === 'Enter') handleEntryClick({ kind: "online", song, index: i }); }}
          class="w-full flex items-center gap-3 px-4 py-2.5 text-left cursor-pointer
                 transition-colors duration-100
                 {actif
                   ? 'bg-green-500/10 dark:bg-green-500/15'
                   : 'hover:bg-neutral-50 dark:hover:bg-white/5'}"
          onclick={() => handleEntryClick({ kind: "online", song, index: i })}
          oncontextmenu={(e) => {
            e.preventDefault();
            contextMenu = {
              x: e.clientX,
              y: e.clientY,
              track: {
                id: String(song.id),
                path: `netease://${song.id}/${encodeURIComponent(song.name)}`,
                title: song.name,
                artist: artistOf(song),
                album: albumOf(song),
                cover: cover
              }
            };
          }}
        >
          {#if cover}
            <img src={cover} alt="" class="w-10 h-10 rounded-lg object-cover shrink-0 bg-neutral-100 dark:bg-neutral-800" />
          {:else}
            <div class="w-10 h-10 rounded-lg shrink-0 flex items-center justify-center bg-neutral-100 dark:bg-neutral-800">
              <Icon icon="lucide:music" width="16" class="text-neutral-400" />
            </div>
          {/if}
          <div class="flex-1 min-w-0">
            <p class="text-sm font-medium text-neutral-800 dark:text-neutral-200 truncate">{song.name}</p>
            <p class="text-xs text-neutral-500 dark:text-neutral-400 truncate">
              {[artistOf(song), albumOf(song)].filter(Boolean).join(" · ")}
            </p>
          </div>
          <span class="text-[9px] uppercase tracking-wider font-semibold px-1.5 py-0.5 rounded shrink-0
                       bg-emerald-500/10 text-emerald-600 dark:text-emerald-400">
            {$t("search.online_badge")}
          </span>
        </div>
      {/each}

      <!-- Voir tous les résultats / outils en ligne -->
      <div class="flex border-t border-neutral-200/60 dark:border-white/5">
        <button
          class="flex-1 flex items-center justify-center gap-2 px-3 py-2.5 text-xs
                 text-green-600 dark:text-green-400 font-medium
                 hover:bg-green-500/5 cursor-pointer transition-colors"
          onclick={() => { goto(`/search?q=${encodeURIComponent(query)}`); close(); }}
        >
          <Icon icon="lucide:search" width="12" />
          {$t("search.see_all")}
        </button>
        <button
          class="flex-1 flex items-center justify-center gap-2 px-3 py-2.5 text-xs
                 text-neutral-500 dark:text-neutral-400 font-medium cursor-pointer transition-colors
                 border-l border-neutral-200/60 dark:border-white/5 hover:bg-neutral-50 dark:hover:bg-white/5"
          onclick={() => { goto("/online"); close(); }}
        >
          <Icon icon="material-symbols:cloud-sync-rounded" width="13" />
          {$t("search.online_tool")}
        </button>
      </div>
    </div>
  {/if}
</div>

{#if contextMenu}
  <TrackContextMenu
    track={contextMenu.track}
    x={contextMenu.x}
    y={contextMenu.y}
    onclose={() => (contextMenu = null)}
  />
{/if}
