<script lang="ts">
  // 全屏大播放：由 mini 条展开。极简——大封面、标题、进度、传输控制、音量。
  // 需带 `.lecteur` 类，播放器配色变量（--lc-*）才生效；--lh/--ls 跟随曲目封面色。
  import Icon from "@iconify/svelte";
  import { t } from "#lib/i18n";
  import { player } from "#lib/stores/player/player.store";
  import { queueState } from "#lib/stores/queue/queueState.store";
  import { playerService } from "#lib/services/player/player.service";
  import { volume, applyVolume } from "#lib/stores/player/volume.store";
  import { couleurMorceau } from "#lib/stores/player/trackColor.store";
  import PlayerProgressBar from "./PlayerProgressBar.svelte";
  import { closeNowPlaying, toggleDecodePanel } from "#lib/stores/ui/nowPlaying.store";
  import InlineLyrics from "./InlineLyrics.svelte";
  import LikeButton from "./LikeButton.svelte";
  import { displayTitle } from "#lib/helper/tools/stringTools";
  import { playbackCover } from "#lib/helper/tools/playbackCover";
  import { minutesSeconds } from "#lib/helper/tools/dateTools";

  // 歌词与封面同层显示，顶部按钮切换显隐。
  let showLyrics = $state(true);

  const audioFile = $derived($player?.audioFile);
  const tags = $derived(audioFile?.tags);
  const hasTrack = $derived(!!$player?.pathFile);
  const isPlaying = $derived($player?.status === "playing");
  const duration = $derived($player?.duration ?? 0);
  const position = $derived($player?.jsPosition ?? 0);
  const percent = $derived(duration ? Math.min(100, Math.max(0, (position / duration) * 100)) : 0);
  const cover = $derived(
    playbackCover($queueState.tracks[$queueState.currentIndex]?.cover, tags?.attached_images?.[0]?.image_src),
  );
  const title = $derived(displayTitle(tags?.title, $player?.pathFile, $t("common.unknown_title")));

  const repetitions = ["off", "one", "all"] as const;
  function cycleRepeat() {
    const i = repetitions.indexOf($queueState.repeatMode as (typeof repetitions)[number]);
    queueState.setRepeatMode(repetitions[(i + 1) % 3]);
  }
  const repeatLabel = $derived(
    $queueState.repeatMode === "one" ? $t("player.repeat_one") : $queueState.repeatMode === "all" ? $t("player.repeat_all") : $t("player.repeat_off"),
  );
  function seek(p: number) {
    if (duration) playerService.seekTo((p / 100) * duration);
  }

  const ic = "w-10 h-10 flex items-center justify-center rounded-full cursor-pointer transition-colors text-(--lc-ic) hover:text-(--lc-ic-fort) hover:bg-(--lc-survol)";
  const on = "text-(--lc-acc)!";
</script>

<div
  class="lecteur fixed inset-0 z-[90] flex flex-col select-none bg-(--c-fond) text-(--lc-tx)"
  style:--lh={$couleurMorceau.h}
  style:--ls={$couleurMorceau.s}
>
  <header class="shrink-0 flex items-center gap-3 px-5 h-14">
    <button type="button" class={ic} title={$t("common.close")} aria-label={$t("common.close")} onclick={closeNowPlaying}>
      <Icon icon="lucide:x" width="22" />
    </button>
    <span class="text-[11px] font-bold uppercase tracking-[0.16em] text-(--lc-mu)">{$t("now_playing.kicker")}</span>
    <div class="ml-auto flex items-center gap-1">
      <LikeButton class="w-10 h-10 {ic}" />
      <button type="button" class="{ic} {showLyrics ? on : ''}" title={$t("player.lyrics")} aria-label={$t("player.lyrics")} aria-pressed={showLyrics} onclick={() => (showLyrics = !showLyrics)}>
        <Icon icon="material-symbols-light:lyrics-outline-rounded" width="22" />
      </button>
      <button type="button" class={ic} title={$t("decode.title")} aria-label={$t("decode.title")} onclick={toggleDecodePanel}>
        <Icon icon="material-symbols-light:graphic-eq-rounded" width="22" />
      </button>
    </div>
  </header>

  <main class="flex-1 min-h-0 flex flex-col lg:flex-row items-center justify-center gap-8 lg:gap-14 px-6 w-full max-w-[80rem] mx-auto">
    <!-- 左：封面 + 曲目信息 -->
    <div class="flex flex-col items-center gap-6 shrink-0">
      <div
        class="rounded-2xl overflow-hidden shadow-[0_24px_60px_rgba(0,0,0,0.35)] bg-(--lc-survol)"
        style="width:min(38vh,22rem);height:min(38vh,22rem)"
      >
        <img src={cover} alt="" class="w-full h-full object-cover" />
      </div>
      <div class="text-center max-w-[22rem] min-w-0 px-2 w-full">
        <h1 class="text-2xl sm:text-3xl font-bold tracking-tight truncate">{hasTrack ? title : $t("player.no_track")}</h1>
        {#if tags?.artist}<p class="mt-1.5 text-base font-medium text-(--lc-acc) truncate">{tags.artist}</p>{/if}
        {#if tags?.album}<p class="mt-0.5 text-sm text-(--lc-mu) truncate">{tags.album}</p>{/if}
      </div>
    </div>

    <!-- 右：歌词，与封面同处一层。小屏降级为封面下方。 -->
    {#if showLyrics}
      <div class="w-full lg:w-auto lg:flex-1 lg:max-w-[42rem] h-[32vh] lg:h-full lg:max-h-[min(62vh,34rem)] min-h-0">
        <InlineLyrics />
      </div>
    {/if}
  </main>

  <footer class="shrink-0 w-full max-w-[54rem] mx-auto px-6 pb-7 pt-2">
    <div class="flex items-center gap-3 font-mono text-[11px] tabular-nums text-(--lc-mu)">
      <span class="min-w-9 text-right">{minutesSeconds(position)}</span>
      <div class="flex-1 min-w-0"><PlayerProgressBar position={percent} onseek={seek} /></div>
      <span class="min-w-9">{minutesSeconds(duration)}</span>
    </div>

    <div class="mt-5 flex items-center justify-center gap-2">
      <button type="button" class="{ic} {$queueState.isShuffled ? on : ''}" title={$t("player.shuffle")} aria-label={$t("player.shuffle")} aria-pressed={$queueState.isShuffled}
              onclick={() => queueState.setIsShuffled(!$queueState.isShuffled)}>
        <Icon icon="material-symbols-light:shuffle-rounded" width="22" />
      </button>
      <button type="button" class={ic} title={$t("player.prev")} aria-label={$t("player.prev")} onclick={() => playerService.prevTrack()}>
        <Icon icon="material-symbols-light:skip-previous-rounded" width="30" />
      </button>
      <button type="button" class="relative w-15 h-15 mx-1 shrink-0 flex items-center justify-center rounded-full cursor-pointer bg-(--lc-play) text-(--lc-play-tx) transition-transform hover:scale-105 active:scale-95"
              title={isPlaying ? $t("player.pause") : $t("player.play")} aria-label={isPlaying ? $t("player.pause") : $t("player.play")}
              onclick={() => playerService.handleTogglePlay()}>
        <Icon icon={isPlaying ? "material-symbols-light:pause-rounded" : "material-symbols-light:play-arrow-rounded"} width="34" />
      </button>
      <button type="button" class={ic} title={$t("player.next")} aria-label={$t("player.next")} onclick={() => playerService.nextTrack()}>
        <Icon icon="material-symbols-light:skip-next-rounded" width="30" />
      </button>
      <button type="button" class="{ic} {$queueState.repeatMode !== 'off' ? on : ''}" title={repeatLabel} aria-label={repeatLabel} onclick={cycleRepeat}>
        <Icon icon={$queueState.repeatMode === "one" ? "material-symbols-light:repeat-one-rounded" : "material-symbols-light:repeat-rounded"} width="22" />
      </button>
    </div>

    <div class="mt-4 flex items-center justify-center gap-2.5 text-(--lc-mu)">
      <Icon icon="material-symbols-light:volume-up-rounded" width="19" />
      <input
        type="range" min="0" max="100" value={$volume} aria-label={$t("common.volume")}
        class="w-56 max-w-full accent-(--lc-acc) cursor-pointer"
        oninput={(e) => applyVolume(Number((e.currentTarget as HTMLInputElement).value))}
      />
    </div>
  </footer>
</div>
