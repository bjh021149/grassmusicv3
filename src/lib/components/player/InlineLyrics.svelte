<script lang="ts">
  // 大播放层内嵌歌词：与封面同处一层，右侧滚动显示同步歌词。
  // 逻辑与 LyricsPanel 一致（取词 → 解析 → 自动滚动 → 点击跳转），
  // 但不依赖侧滑面板的遮罩/背景色，配色跟随 .lecteur 的浅一档强调色。
  import Icon from "@iconify/svelte";
  import { t } from "#lib/i18n";
  import { player } from "#lib/stores/player/player.store";
  import { playerService } from "#lib/services/player/player.service";
  import { getLyrics, type Lyrics } from "#lib/services/lyrics/lyrics.service";
  import { parseLrc, findActiveLineIndex, type LrcLine } from "#lib/helper/lyrics/lrcParser";

  type Status = "idle" | "loading" | "ready" | "empty" | "error";

  let status = $state<Status>("idle");
  let syncedLines = $state<LrcLine[]>([]);
  let plainText = $state<string | null>(null);

  const pathFile = $derived($player?.pathFile ?? null);
  const currentMs = $derived(($player?.jsPosition ?? 0) * 1000);
  const activeIndex = $derived(syncedLines.length ? findActiveLineIndex(syncedLines, currentMs) : -1);

  let scrollContainer = $state<HTMLDivElement | null>(null);
  let lineRefs: Record<number, HTMLElement> = {};
  let lastScrolledIndex = -1;

  // 取词跟随当前曲目；alive 守卫防止切歌后旧请求覆盖新歌词。
  $effect(() => {
    const path = pathFile;
    if (!path) {
      status = "idle";
      syncedLines = [];
      plainText = null;
      return;
    }
    let alive = true;
    status = "loading";
    getLyrics(path)
      .then((res) => {
        if (!alive || path !== pathFile) return;
        apply(res);
      })
      .catch(() => {
        if (alive && path === pathFile) status = "error";
      });
    return () => { alive = false; };
  });

  function apply(res: Lyrics | null) {
    if (!res || res.source === "none" || (!res.plain && !res.synced)) {
      syncedLines = [];
      plainText = null;
      status = "empty";
      return;
    }
    syncedLines = res.synced ? parseLrc(res.synced) : [];
    plainText = res.plain ?? null;
    status = "ready";
  }

  // 自动滚动只依赖 activeIndex；跳转 (>3 行) 用瞬时定位，逐行推进用平滑。
  $effect(() => {
    const idx = activeIndex;
    if (status !== "ready" || syncedLines.length === 0 || idx < 0) return;
    if (!scrollContainer) return;
    const el = lineRefs[idx];
    if (!el) {
      lastScrolledIndex = idx;
      return;
    }
    const isSeek = Math.abs(idx - lastScrolledIndex) > 3 || lastScrolledIndex === -1;
    lastScrolledIndex = idx;
    el.scrollIntoView({ behavior: isSeek ? "instant" : "smooth", block: "center" });
  });

  function seekTo(timeMs: number) {
    playerService.seekTo(timeMs / 1000);
  }
</script>

<div class="inline-lyrics flex flex-col h-full min-h-0">
  <div class="flex items-center gap-2 mb-2 px-1 text-(--lc-mu)">
    <Icon icon="lucide:mic-vocal" width={15} />
    <span class="text-[10px] font-bold uppercase tracking-[0.16em]">{$t("player.lyrics")}</span>
  </div>

  <div class="flex-1 min-h-0 overflow-y-auto scrollbar-app" bind:this={scrollContainer}>
    {#if !pathFile || status === "idle"}
      <div class="h-full flex flex-col items-center justify-center text-center gap-2 text-(--lc-mu)">
        <Icon icon="lucide:music" width={30} />
        <p class="text-sm">{$t("lyrics.no_track")}</p>
      </div>
    {:else if status === "loading"}
      <div class="h-full flex flex-col items-center justify-center text-center gap-2 text-(--lc-mu)">
        <Icon icon="lucide:loader-2" width={24} class="animate-spin" />
        <p class="text-sm">{$t("lyrics.searching")}</p>
      </div>
    {:else if status === "error"}
      <div class="h-full flex flex-col items-center justify-center text-center gap-2 text-(--lc-mu)">
        <Icon icon="lucide:wifi-off" width={26} />
        <p class="text-sm">{$t("lyrics.offline")}</p>
      </div>
    {:else if status === "empty"}
      <div class="h-full flex flex-col items-center justify-center text-center gap-2 text-(--lc-mu)">
        <Icon icon="lucide:file-x" width={26} />
        <p class="text-sm">{$t("lyrics.empty")}</p>
      </div>
    {:else if syncedLines.length > 0}
      <div class="flex flex-col gap-0.5">
        <div class="h-[18%] shrink-0"></div>
        {#each syncedLines as line, i (i)}
          <button
            type="button"
            bind:this={lineRefs[i]}
            onclick={() => seekTo(line.timeMs)}
            class="inline-lyric-line block w-full text-left cursor-pointer px-3 py-2 rounded-lg
                   text-[19px] leading-snug font-semibold transition-all duration-500
                   hover:bg-(--lc-survol)"
            class:inline-active={i === activeIndex}
            class:inline-past={i < activeIndex}
            class:inline-future={i > activeIndex}
          >
            {line.text || "♪"}
          </button>
        {/each}
        <div class="h-[55%] shrink-0"></div>
      </div>
    {:else if plainText}
      <div class="text-base leading-relaxed font-medium text-(--lc-tx2) whitespace-pre-line px-3 py-8">
        {plainText}
      </div>
    {/if}
  </div>
</div>

<style>
  /* 大播放层歌词：未激活用中性色，激活行用比强调色浅一档的 --lc-acc-soft。 */
  .inline-lyric-line {
    color: var(--lc-mu);
    transform: scale(0.97);
    will-change: color, transform;
  }
  .inline-lyric-line.inline-active {
    color: var(--lc-acc-soft) !important;
    transform: scale(1) !important;
    font-weight: 800;
  }
  .inline-lyric-line.inline-past {
    color: var(--lc-mu2) !important;
    transform: scale(0.93) !important;
  }
  .inline-lyric-line.inline-future {
    color: var(--lc-mu) !important;
    transform: scale(0.97) !important;
  }
</style>
