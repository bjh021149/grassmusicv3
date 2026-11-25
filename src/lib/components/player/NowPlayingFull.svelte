<script lang="ts">
  // 全屏大播放：由 mini 条展开。沉浸式背景模糊、自动隐藏控件、底部严格对称。
  // 需带 `.lecteur` 类，播放器配色变量（--lc-*）才生效；--lh/--ls 跟随曲目封面色。
  import Icon from "@iconify/svelte";
  import { t } from "#lib/i18n";
  import { player } from "#lib/stores/player/player.store";
  import { queueState } from "#lib/stores/queue/queueState.store";
  import { playerService } from "#lib/services/player/player.service";
  import { volume, applyVolume } from "#lib/stores/player/volume.store";
  import { playbackPipelineStore } from "#lib/stores/player/playbackPipeline.store";
  import { couleurMorceau } from "#lib/stores/player/trackColor.store";
  import { liked } from "#lib/stores/playlist/like.store";
  import PlayerProgressBar from "./PlayerProgressBar.svelte";
  import { closeNowPlaying, decodePanelOpen, toggleDecodePanel } from "#lib/stores/ui/nowPlaying.store";
  import InlineLyrics from "./InlineLyrics.svelte";
  import LikeButton from "./LikeButton.svelte";
  import { displayTitle } from "#lib/helper/tools/stringTools";
  import { playbackCover } from "#lib/helper/tools/playbackCover";
  import { currentPlayMode, nextPlayMode, playModeFlags, playModeIcon, playModeLabelKey } from "#lib/helper/tools/playMode";
  import { minutesSeconds } from "#lib/helper/tools/dateTools";

  // 歌词与封面同层显示，顶部按钮切换显隐。
  let showLyrics = $state(true);

  // 沉浸模式自动隐藏顶栏与底栏控件；暂停、悬停控件或解码面板打开时保持显示。
  let controlsVisible = $state(true);
  let hoverControls = $state(false);
  let idleTimer: ReturnType<typeof setTimeout> | null = null;

  const audioFile = $derived($player?.audioFile);
  const tags = $derived(audioFile?.tags);
  const episode = $derived(tags?.media_type === "podcast");
  const hasTrack = $derived(!!$player?.pathFile);
  const isPlaying = $derived($player?.status === "playing");
  const duration = $derived($player?.duration ?? 0);
  const position = $derived($player?.jsPosition ?? 0);
  const percent = $derived(duration ? Math.min(100, Math.max(0, (position / duration) * 100)) : 0);
  const cover = $derived(
    playbackCover($queueState.tracks[$queueState.currentIndex]?.cover, tags?.attached_images?.[0]?.image_src),
  );
  const hasRealCover = $derived(!!cover && cover !== "/images/no-cd.png");
  const title = $derived(displayTitle(tags?.title, $player?.pathFile, $t("common.unknown_title")));

  const dopActive = $derived($playbackPipelineStore?.backend?.endsWith("DoP") === true);
  const isMuted = $derived($volume === 0);
  let previousVolume = 80;
  function toggleMute() {
    if (dopActive) return;
    if (isMuted) {
      applyVolume(previousVolume > 0 ? previousVolume : 80);
    } else {
      previousVolume = $volume;
      applyVolume(0);
    }
  }

  // 一个按钮循环四种播放模式：顺序 → 列表循环 → 单曲循环 → 随机。
  const modeLecture = $derived(currentPlayMode($queueState.isShuffled, $queueState.repeatMode));
  const libelleMode = $derived($t(playModeLabelKey(modeLecture)));
  async function changerMode() {
    const suivant = playModeFlags(nextPlayMode(modeLecture));
    if ($queueState.isShuffled !== suivant.isShuffled) await queueState.setIsShuffled(suivant.isShuffled);
    if ($queueState.repeatMode !== suivant.repeatMode) await queueState.setRepeatMode(suivant.repeatMode);
  }
  function seek(p: number) {
    if (duration) playerService.seekTo((p / 100) * duration);
  }

  function clearIdleTimer() {
    if (idleTimer !== null) {
      clearTimeout(idleTimer);
      idleTimer = null;
    }
  }

  function scheduleHide(delay = 2800) {
    clearIdleTimer();
    if (!isPlaying || hoverControls || $decodePanelOpen) return;
    idleTimer = setTimeout(() => {
      controlsVisible = false;
    }, delay);
  }

  function revealControls(e?: Event) {
    if (e && e.target instanceof HTMLElement) {
      hoverControls = e.target.closest("[data-np-controls]") !== null;
    }
    if (!controlsVisible) controlsVisible = true;
    scheduleHide(2800);
  }

  function handleMouseLeave() {
    hoverControls = false;
    scheduleHide(900);
  }

  $effect(() => {
    if (!isPlaying || hoverControls || $decodePanelOpen) {
      clearIdleTimer();
      controlsVisible = true;
    } else {
      scheduleHide(2800);
    }
    return () => clearIdleTimer();
  });

  const ic = "flex items-center justify-center rounded-full cursor-pointer transition-colors text-(--lc-ic) hover:text-(--lc-ic-fort) hover:bg-(--lc-survol)";
  const chromeBtn = "w-10 h-10 flex items-center justify-center rounded-full cursor-pointer transition-colors text-(--lc-ic) hover:text-(--lc-ic-fort) bg-black/6 dark:bg-white/6 hover:bg-black/12 dark:hover:bg-white/12 backdrop-blur-md";
  const on = "text-(--lc-acc)!";
</script>

<svelte:window onkeydown={revealControls} />

<div
  role="dialog"
  aria-modal="true"
  aria-label={hasTrack ? title : $t("player.no_track")}
  tabindex="-1"
  class="lecteur np-fullscreen fixed inset-0 z-[90] flex flex-col overflow-hidden select-none text-(--lc-tx) {controlsVisible ? '' : 'cursor-none'}"
  style:--lh={$couleurMorceau.h}
  style:--ls={$couleurMorceau.s}
  onpointermove={revealControls}
  onpointerdown={revealControls}
  onwheel={revealControls}
  onmouseleave={handleMouseLeave}
>
  <!-- 沉浸式大面积虚化背景层：彻底隔绝底层页面，用当前专辑封面柔光晕染 -->
  <div class="pointer-events-none absolute inset-0 z-0 overflow-hidden bg-(--c-fond) dark:bg-[#090b0a]" aria-hidden="true">
    {#if hasRealCover}
      <img
        src={cover}
        alt=""
        class="absolute inset-0 w-full h-full object-cover scale-150 blur-[100px] saturate-150 opacity-60 dark:opacity-45 transition-all duration-1000"
      />
    {/if}
    <div
      class="absolute inset-0 backdrop-blur-3xl bg-white/55 dark:bg-black/50 transition-colors duration-700"
      style:background-image="radial-gradient(circle at 32% 46%, oklch(0.55 calc(0.14 * var(--ls)) var(--lh) / 0.24), transparent 68%)"
    ></div>
  </div>

  <!-- 顶栏：左退出、右仅保留实用开关；闲置自动隐退 -->
  <header
    data-tauri-drag-region
    data-np-controls
    class="relative z-10 shrink-0 flex items-center justify-between px-6 h-16 transition-all duration-500 ease-out
           {controlsVisible ? 'opacity-100 translate-y-0' : 'opacity-0 -translate-y-2 pointer-events-none'}"
  >
    <button type="button" class={chromeBtn} title={$t("common.close")} aria-label={$t("common.close")} onclick={closeNowPlaying}>
      <Icon icon="lucide:chevron-down" width="22" />
    </button>

    <div class="flex items-center gap-2">
      <button type="button" class="{chromeBtn} {showLyrics ? on : ''}" title={$t("player.lyrics")} aria-label={$t("player.lyrics")} aria-pressed={showLyrics} onclick={() => (showLyrics = !showLyrics)}>
        <Icon icon="material-symbols-light:lyrics-outline-rounded" width="21" />
      </button>
      <button type="button" class={chromeBtn} title={$t("decode.title")} aria-label={$t("decode.title")} onclick={toggleDecodePanel}>
        <Icon icon="material-symbols-light:graphic-eq-rounded" width="21" />
      </button>
    </div>
  </header>

  <main class="relative z-10 flex-1 min-h-0 flex flex-col lg:flex-row items-center justify-center gap-8 lg:gap-16 px-8 w-full max-w-[78rem] mx-auto transition-transform duration-700 ease-out {controlsVisible ? 'translate-y-0' : 'translate-y-4'}">
    <!-- 左：封面 + 曲目信息 -->
    <div class="flex flex-col items-center gap-6 shrink-0 transition-transform duration-500">
      <div
        class="squircle-cover rounded-2xl overflow-hidden shadow-[0_28px_72px_rgba(0,0,0,0.45)] ring-1 ring-black/10 dark:ring-white/12 bg-(--lc-survol)"
        style="width:min(40vh,22.5rem);height:min(40vh,22.5rem)"
      >
        <img src={cover} alt="" class="w-full h-full object-cover" />
      </div>
      <div class="text-center max-w-[22.5rem] min-w-0 px-2 w-full">
        <h1 class="text-2xl sm:text-3xl font-bold tracking-tight truncate">{hasTrack ? title : $t("player.no_track")}</h1>
        {#if tags?.artist}<p class="mt-1.5 text-base font-medium text-(--lc-acc) truncate">{tags.artist}</p>{/if}
        {#if tags?.album}<p class="mt-0.5 text-sm text-(--lc-mu) truncate">{tags.album}</p>{/if}
      </div>
    </div>

    <!-- 右：歌词，与封面同处一层。小屏降级为封面下方。 -->
    {#if showLyrics}
      <div class="w-full lg:w-auto lg:flex-1 lg:max-w-[42rem] h-[32vh] lg:h-full lg:max-h-[min(64vh,36rem)] min-h-0">
        <InlineLyrics />
      </div>
    {/if}
  </main>

  <!-- 底栏：进度条、5 键左右严格对称控制、自定义音量条；闲置自动隐退 -->
  <footer
    data-np-controls
    class="relative z-10 shrink-0 w-full max-w-[46rem] mx-auto px-6 pb-8 pt-2 transition-all duration-500 ease-out
           {controlsVisible ? 'opacity-100 translate-y-0' : 'opacity-0 translate-y-2 pointer-events-none'}"
  >
    <!-- 进度条行 -->
    <div class="flex items-center gap-3 font-mono text-[11px] tabular-nums text-(--lc-mu)">
      <span class="w-11 shrink-0 text-right">{minutesSeconds(position)}</span>
      <div class="flex-1 min-w-0"><PlayerProgressBar position={percent} onseek={seek} /></div>
      <span class="w-11 shrink-0 text-left">{minutesSeconds(duration)}</span>
    </div>

    <!-- 主控制按钮行：以播放键为中轴，左右各 2 个同尺寸按钮（播放模式 · 上一首 · 播放/暂停 · 下一首 · 红心收藏） -->
    <div class="mt-5 flex items-center justify-center gap-4">
      <button type="button" class="w-10 h-10 {ic} {modeLecture !== 'sequence' ? on : ''}" title={libelleMode} aria-label={libelleMode} onclick={changerMode}>
        <Icon icon={playModeIcon(modeLecture)} width="22" />
      </button>

      <button type="button" class="w-11 h-11 {ic}" title={$t("player.prev")} aria-label={$t("player.prev")} onclick={() => playerService.prevTrack()}>
        <Icon icon="material-symbols-light:skip-previous-rounded" width="32" />
      </button>

      <button
        type="button"
        class="lecteur-lecture relative w-14 h-14 mx-1 shrink-0 flex items-center justify-center rounded-full cursor-pointer bg-(--lc-play) text-(--lc-play-tx) transition-transform hover:scale-105 active:scale-95"
        title={isPlaying ? $t("player.pause") : $t("player.play")}
        aria-label={isPlaying ? $t("player.pause") : $t("player.play")}
        onclick={() => playerService.handleTogglePlay()}
      >
        <Icon icon={isPlaying ? "material-symbols-light:pause-rounded" : "material-symbols-light:play-arrow-rounded"} width="34" />
      </button>

      <button type="button" class="w-11 h-11 {ic}" title={$t("player.next")} aria-label={$t("player.next")} onclick={() => playerService.nextTrack()}>
        <Icon icon="material-symbols-light:skip-next-rounded" width="32" />
      </button>

      {#if hasTrack && $player?.pathFile && !episode}
        {#if $player.pathFile.startsWith("netease://")}
          <LikeButton class="w-10 h-10 {ic}" />
        {:else}
          {@const aime = $liked.paths.has($player.pathFile)}
          <button
            type="button"
            class="w-10 h-10 {ic} {aime ? 'text-rose-500! dark:text-rose-400!' : ''}"
            title={$t("player.like")}
            aria-label={$t("player.like")}
            aria-pressed={aime}
            onclick={() => $player?.pathFile && liked.toggle($player.pathFile)}
          >
            <Icon icon={aime ? "material-symbols-light:favorite-rounded" : "material-symbols-light:favorite-outline-rounded"} width="21" />
          </button>
        {/if}
      {:else}
        <button
          type="button"
          disabled
          class="w-10 h-10 flex items-center justify-center rounded-full opacity-35 cursor-default text-(--lc-ic)"
          aria-label={$t("player.like")}
        >
          <Icon icon="material-symbols-light:favorite-outline-rounded" width="21" />
        </button>
      {/if}
    </div>

    <!-- 音量控制行：左右等宽（静音键 w-9 + 音量条 + 百分比 w-9），保持居中对齐 -->
    <div class="mt-4 flex items-center justify-center gap-3 text-(--lc-mu)">
      <button
        type="button"
        disabled={dopActive}
        class="w-9 h-9 shrink-0 flex items-center justify-center rounded-full cursor-pointer transition-colors disabled:opacity-40 disabled:cursor-not-allowed
               {isMuted && !dopActive ? 'text-rose-500/90 dark:text-rose-400/90 hover:bg-(--lc-survol)' : 'text-(--lc-ic) hover:text-(--lc-ic-fort) hover:bg-(--lc-survol)'}"
        title={dopActive ? $t("player.volume_dop_locked") : isMuted ? $t("player.unmute") : $t("player.mute")}
        aria-label={isMuted ? $t("player.unmute") : $t("player.mute")}
        onclick={toggleMute}
      >
        <Icon
          icon={isMuted ? "material-symbols-light:no-sound-outline-rounded" : $volume < 50 ? "material-symbols-light:volume-down-outline-rounded" : "material-symbols-light:volume-up-outline-rounded"}
          width="22"
        />
      </button>

      <div
        class="group/vol relative w-44 h-5 flex items-center {dopActive ? 'opacity-40' : ''}"
        title={dopActive ? $t("player.volume_dop_locked") : `${$volume}%`}
      >
        <div class="relative w-full h-1 group-hover/vol:h-1.5 rounded-full bg-(--lc-rail) transition-[height] duration-150">
          <div
            class="absolute inset-y-0 left-0 rounded-full {dopActive ? 'bg-(--lc-mu2)' : isMuted ? 'bg-rose-500/60' : 'bg-(--lc-acc)'}"
            style:width={dopActive ? "100%" : `calc((100% - 12px) * ${$volume / 100} + 6px)`}
          ></div>
          {#if !dopActive}
            <div
              class="absolute top-1/2 w-3 h-3 -mt-1.5 rounded-full bg-white shadow-[0_1px_4px_rgba(0,0,0,0.45)] pointer-events-none opacity-0 group-hover/vol:opacity-100 transition-opacity duration-150"
              style:left="calc((100% - 12px) * {$volume / 100})"
            ></div>
          {/if}
        </div>
        {#if !dopActive}
          <input
            type="range" min="0" max="100" step="1" value={$volume} aria-label={$t("common.volume")}
            class="absolute inset-0 w-full h-full cursor-pointer opacity-0"
            oninput={(e) => applyVolume(Number((e.currentTarget as HTMLInputElement).value))}
          />
        {/if}
      </div>

      <span class="w-9 shrink-0 text-left font-mono text-[11px] tabular-nums text-(--lc-mu)">
        {dopActive ? "DoP" : `${$volume}%`}
      </span>
    </div>
  </footer>
</div>

<style>
  /* 覆盖 .lecteur 默认的半透明背景，避免主页文字透出影响沉浸感 */
  .lecteur.np-fullscreen {
    background: var(--c-fond);
  }
  :global(.dark) .lecteur.np-fullscreen {
    background: #090b0a;
  }
</style>
