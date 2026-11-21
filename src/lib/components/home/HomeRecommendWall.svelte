<script lang="ts">
  // 首页歌单封面墙：`/personalized/playlist` 的 30 个推荐歌单（`/recommend/resource`
  // 只回 6 条，不够铺），纯网格铺开。
  // 点进去走已有的 `/online/playlists/<remoteId>`，那里的曲目是 lazy 加载入库的。
  import { onMount } from "svelte";
  import { t } from "#lib/i18n";
  import PlaylistCard from "#lib/components/playlist/PlaylistCard.svelte";
  import { loadHomeRecommend, recommendedPlaylists, type RecommendedPlaylist } from "#lib/stores/netease/homeRecommend.store";

  const playlists = $derived($recommendedPlaylists);

  const COULEURS = ["#16a34a", "#0ea5e9", "#8b5cf6", "#f59e0b", "#ec4899", "#14b8a6"];

  onMount(() => { void loadHomeRecommend(); });

  function sousTitre(p: RecommendedPlaylist): string {
    const n = p.trackCount ?? 0;
    const tracks = $t("home_reco.tracks_n").replace("{n}", String(n));
    const by = p.creator?.nickname?.trim();
    return by ? `${by} · ${tracks}` : tracks;
  }

  // 「共 N 个」跟着实际条数走，别写死 —— 池子失败时会退化成 6 条。
  const desc = $derived($t("home_reco.wall_desc").replace("{n}", String(playlists.length)));
</script>

{#if playlists.length > 0}
<section class="flex flex-col gap-4">
  <div class="flex items-baseline justify-between gap-4">
    <h2 class="text-2xl font-bold tracking-tight text-neutral-900 dark:text-neutral-100">
      {$t("home_reco.wall_title")}
    </h2>
    <div class="flex items-center gap-4">
      <span class="hidden @3xl:inline text-sm text-neutral-500 dark:text-[#9aa39e]">{desc}</span>
      <a href="/online/playlists" class="shrink-0 text-sm font-semibold text-emerald-600 dark:text-emerald-400 hover:underline">
        {$t("home_reco.wall_all")}
      </a>
    </div>
  </div>

  <div class="grid grid-cols-2 @2xl:grid-cols-3 @4xl:grid-cols-4 @6xl:grid-cols-6 gap-4 @4xl:gap-5">
    {#each playlists as p, i (p.id)}
      <PlaylistCard
        href={`/online/playlists/${p.id}`}
        nom={p.name}
        sousTitre={sousTitre(p)}
        couleur={COULEURS[i % COULEURS.length]}
        icone="material-symbols:queue-music-rounded"
        couvertures={p.picUrl ? [p.picUrl] : []}
      />
    {/each}
  </div>
</section>
{/if}
