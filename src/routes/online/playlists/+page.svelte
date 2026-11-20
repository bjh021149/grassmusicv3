<script lang="ts">
  // 网易云「我的歌单」海报墙。歌单详情在 ./[id]，点播时整份歌单进队列。
  import Icon from "@iconify/svelte";
  import { onMount } from "svelte";
  import { t } from "#lib/i18n";
  import { musicApi } from "#lib/services/musicapi";
  import { toasts } from "#lib/stores/ui/toast.store";
  import PlaylistCard from "#lib/components/playlist/PlaylistCard.svelte";

  type CloudPlaylist = {
    id: number;
    name: string;
    coverImgUrl?: string;
    trackCount?: number;
    playCount?: number;
    description?: string;
    creator?: { nickname?: string };
  };

  const DEFAULT_UID = "10934775";
  const COULEURS = ["#16a34a", "#0ea5e9", "#8b5cf6", "#f59e0b", "#ec4899", "#14b8a6"];

  let uid = $state(DEFAULT_UID);
  let loading = $state(false);
  let loaded = $state(false);
  let playlists = $state<CloudPlaylist[]>([]);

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
      const r: any = await musicApi.userPlaylists(uid.trim());
      playlists = Array.isArray(r?.playlist) ? r.playlist : [];
      loaded = true;
      try { localStorage.setItem("netease:uid", uid.trim()); } catch { /* ignore */ }
    } catch (e) {
      toasts.push({ type: "error", title: $t("nplaylist.title"), message: String(e) });
    } finally {
      loading = false;
    }
  }

  const countLabel = (n = 0) => $t("nplaylist.tracks").replace("{n}", String(n));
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
    {:else if !playlists.length}
      <div class="flex flex-col items-center justify-center text-center py-20 text-(--rg-mu)">
        <Icon icon="material-symbols:library-music-rounded" width="44" />
        <p class="mt-3 text-sm">{loaded ? $t("nplaylist.empty") : $t("nplaylist.loading")}</p>
      </div>
    {:else}
      <div class="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-4 xl:grid-cols-5 2xl:grid-cols-6 gap-5">
        {#each playlists as p, i (p.id)}
          <PlaylistCard
            href={`/online/playlists/${p.id}`}
            nom={p.name}
            sousTitre={`${countLabel(p.trackCount ?? 0)}${p.creator?.nickname ? ` · ${p.creator.nickname}` : ""}`}
            couleur={COULEURS[i % COULEURS.length]}
            icone="material-symbols:album-rounded"
            couvertures={p.coverImgUrl ? [p.coverImgUrl] : []}
          />
        {/each}
      </div>
    {/if}
  </div>
</div>
