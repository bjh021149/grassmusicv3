<script lang="ts">
  // 首页「每日推荐」：`/recommend/songs` 的 30 首日推，整行可横向滑动。
  // 只有登录网易后才渲染（父组件判 `neteaseUid`）；拿不到数据就整块不出现。
  import Icon from "@iconify/svelte";
  import { onMount } from "svelte";
  import { t } from "#lib/i18n";
  import { toasts } from "#lib/stores/ui/toast.store";
  import Carousel from "#lib/components/ui/carousel/Carousel.svelte";
  import CoverImg from "#lib/components/ui/image/CoverImg.svelte";
  import { artistOf, coverOf, playNeteaseSongs } from "#lib/services/neteasePlay";
  import {
    dailyReasons,
    dailySongs,
    dislikeDailySong,
    loadHomeRecommend,
  } from "#lib/stores/netease/homeRecommend.store";

  const songs = $derived($dailySongs);
  const reasons = $derived($dailyReasons);
  let busy = $state(false);

  onMount(() => { void loadHomeRecommend(); });

  const reasonOf = (id: number) => reasons[id] ?? "";

  async function playAll() {
    if (songs.length) await playNeteaseSongs(songs, 0);
  }

  async function dislike(index: number) {
    if (busy) return;
    busy = true;
    try {
      await dislikeDailySong(index);
    } catch (e) {
      toasts.push({ type: "error", title: $t("home_reco.daily_title"), message: String(e) });
    } finally {
      busy = false;
    }
  }
</script>

{#if songs.length > 0}
<section class="flex flex-col gap-4">
  <div class="flex items-baseline justify-between gap-4">
    <h2 class="text-2xl font-bold tracking-tight text-neutral-900 dark:text-neutral-100">
      {$t("home_reco.daily_title")}
    </h2>
    <div class="flex items-center gap-4">
      <span class="hidden @3xl:inline text-sm text-neutral-500 dark:text-[#9aa39e]">{$t("home_reco.daily_desc")}</span>
      <button type="button" onclick={() => void playAll()}
              class="flex items-center gap-1.5 text-sm font-semibold text-emerald-600 dark:text-emerald-400
                     hover:text-emerald-500 dark:hover:text-emerald-300 cursor-pointer transition-colors">
        <Icon icon="material-symbols:play-circle-rounded" width={16} /> {$t("home_reco.daily_play_all")}
      </button>
    </div>
  </div>

  <Carousel axe="80px" class="gap-4 @4xl:gap-5 pt-1.5 pb-2">
    {#each songs as song, i (song.id)}
      <div class="group relative w-40 @4xl:w-44 shrink-0 snap-start">
        <button type="button" onclick={() => void playNeteaseSongs(songs, i)}
                class="flex flex-col gap-2.5 min-w-0 w-full text-left cursor-pointer">
          <span class="relative block aspect-square w-full rounded-2xl overflow-hidden
                       shadow-[0_10px_26px_rgba(0,0,0,0.18)] dark:shadow-[0_10px_26px_rgba(0,0,0,0.5)]
                       transition-transform duration-200 group-hover:-translate-y-0.5">
            <CoverImg path={coverOf(song)} alt="" size="2x" class="absolute inset-0 w-full h-full object-cover" />
            <span class="absolute inset-0 ring-1 ring-inset ring-black/8 dark:ring-white/8 pointer-events-none rounded-2xl"></span>
            <span class="absolute bottom-2 right-2 w-9 h-9 rounded-full flex items-center justify-center
                         bg-(--rg-g) text-(--rg-on-g) shadow-lg opacity-0 translate-y-1
                         group-hover:opacity-100 group-hover:translate-y-0 transition">
              <Icon icon="material-symbols:play-arrow-rounded" width="20" />
            </span>
          </span>
          <span class="min-w-0 px-0.5">
            <span class="block truncate text-[15px] font-bold text-(--rg-tx)">{song.name}</span>
            <span class="block truncate text-[13px] text-(--rg-mu)">
              {reasonOf(song.id) || artistOf(song)}
            </span>
          </span>
        </button>
        <button type="button" onclick={() => void dislike(i)} disabled={busy}
                title={$t("home_reco.daily_dislike")} aria-label={$t("home_reco.daily_dislike")}
                class="absolute right-2 top-2 w-7 h-7 rounded-full flex items-center justify-center cursor-pointer
                       bg-black/55 text-white backdrop-blur-sm hover:bg-black/75 transition
                       opacity-0 group-hover:opacity-100 focus-visible:opacity-100 disabled:opacity-40">
          <Icon icon="material-symbols:thumb-down-outline-rounded" width="15" />
        </button>
      </div>
    {/each}
  </Carousel>
</section>
{/if}
