<script lang="ts">
  // 歌词显示由「歌词文件格式」决定，与来源（轨名 tab）无关：
  //   行带 words（逐字格式，如 YRC）→ 逐字填充，可精确到「半个字」；
  //   行不带 words（行格式，如 LRC/翻译/罗马音）→ 整行按时间填充。
  // 同一份数据无论来自哪个轨，都按自身格式渲染。
  //
  // 半字原理（对齐 Flutter HighlightedLinePainter）：
  //   progress p = clamp((now - start) / duration, 0, 1)
  //   底层灰字 + 顶层高亮字完全重叠，顶层用 clip-path: inset(0 (1-p)*100% 0 0)
  //   裁掉右侧 (1-p) → p=0.5 时只显示左半字高亮。
  //   字间距放在裁剪单元之外（margin-right），确保裁剪宽度严格等于字宽。
  import type { LyricLine } from "#lib/services/musicapi";

  let {
    lines = [],
    currentMs = 0,
    onSeek = null,
    showTimestamp = null,
    hlColor = "var(--rg-g)",
    dimColor = "var(--rg-mu)",
    class: classes = "",
  }: {
    lines: LyricLine[];
    currentMs?: number;
    onSeek?: ((ms: number) => void) | null;
    /** null = 由歌词格式自动决定（逐字格式隐藏行时间戳）；显式布尔可覆盖。 */
    showTimestamp?: boolean | null;
    hlColor?: string;
    dimColor?: string;
    class?: string;
  } = $props();

  // 「格式」从数据本身推断，不从来源轨名推断：有任意逐字行 ⇒ 整首按逐字格式处理。
  // 行级仍以自身 words 为准，兼容同一轨内混排（个别行无逐字数据则退化为整行）。
  let isWordFormat = $derived(lines.some((l) => !!l.words && l.words.length > 0));
  let wantTimestamp = $derived(showTimestamp === null ? !isWordFormat : showTimestamp);

  let scrollContainer = $state<HTMLDivElement | null>(null);
  let lineRefs: Record<number, HTMLElement> = {};
  let lastActive = -1;

  // 当前行 = 最后一个 start_ms <= currentMs 的行（线性扫描，歌词行数很小）。
  let activeIndex = $derived.by(() => {
    let idx = -1;
    for (let i = 0; i < lines.length; i++) {
      if (lines[i].start_ms <= currentMs) idx = i;
      else break;
    }
    return idx;
  });

  // 自动滚动：跟随当前行；大跨度跳转用 instant，正常推进用 smooth。
  $effect(() => {
    const idx = activeIndex;
    if (idx < 0 || !scrollContainer) return;
    const el = lineRefs[idx];
    if (!el) return;
    const isSeek = Math.abs(idx - lastActive) > 3 || lastActive === -1;
    lastActive = idx;
    el.scrollIntoView({ behavior: isSeek ? "instant" : "smooth", block: "center" });
  });

  const wordProgress = (start: number, duration: number, now: number): number => {
    if (duration <= 0) return now >= start ? 1 : 0;
    const p = (now - start) / duration;
    return p < 0 ? 0 : p > 1 ? 1 : p;
  };
  const lineProgress = (line: LyricLine, now: number): number => {
    const span = line.end_ms - line.start_ms;
    if (span <= 0) return now >= line.start_ms ? 1 : 0;
    const p = (now - line.start_ms) / span;
    return p < 0 ? 0 : p > 1 ? 1 : p;
  };
  const fmt = (ms: number) => {
    const s = Math.max(0, Math.floor(ms / 1000));
    return `${String(Math.floor(s / 60)).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`;
  };
</script>

<div
  bind:this={scrollContainer}
  class="kara-scroll overflow-y-auto scrollbar-app {classes}"
  style="--kara-hl: {hlColor}; --kara-dim: {dimColor};"
>
  <div class="flex flex-col gap-0.5 py-24">
    {#each lines as line, i (i)}
      {@const active = i === activeIndex}
      {@const past = i < activeIndex}
      {@const hasWords = !!line.words && line.words.length > 0}
      <button
        type="button"
        bind:this={lineRefs[i]}
        onclick={() => onSeek && onSeek(hasWords ? line.words![0].start_ms : line.start_ms)}
        class="kara-line w-full text-left cursor-pointer px-2 py-1.5 rounded-lg transition-all duration-300"
        class:kara-active={active}
        class:kara-past={past}
      >
        {#if wantTimestamp}
          <span class="kara-time">{fmt(line.start_ms)}</span>
        {/if}
        <span class="kara-text">
          {#if hasWords}
            {#each line.words! as w (w.start_ms)}
              {@const p = wordProgress(w.start_ms, w.duration_ms, currentMs)}
              <span class="kara-unit" title={`${w.word} · ${fmt(w.start_ms)} / ${w.duration_ms}ms`}>
                <span class="kara-base">{w.word}</span>
                <span class="kara-hl" style="clip-path: inset(0 {(1 - p) * 100}% 0 0)">{w.word}</span>
              </span>
            {/each}
          {:else}
            {@const p = lineProgress(line, currentMs)}
            <span class="kara-unit">
              <span class="kara-base">{line.text || "♪"}</span>
              <span class="kara-hl" style="clip-path: inset(0 {(1 - p) * 100}% 0 0)">{line.text || "♪"}</span>
            </span>
          {/if}
          {#if line.translation}
            <span class="kara-tr">{line.translation}</span>
          {/if}
        </span>
      </button>
    {/each}
  </div>
</div>

<style>
  .kara-scroll { scrollbar-width: thin; }
  .kara-line {
    display: flex;
    align-items: baseline;
    gap: 0.75rem;
    opacity: 0.72;
    transform: scale(0.97);
  }
  .kara-line.kara-active {
    opacity: 1;
    transform: scale(1.03);
  }
  .kara-line.kara-past { opacity: 0.4; }
  .kara-time {
    flex: 0 0 auto;
    font-size: 0.72rem;
    font-variant-numeric: tabular-nums;
    color: var(--rg-mu);
  }
  .kara-text {
    display: inline-flex;
    flex-wrap: wrap;
    align-items: baseline;
  }
  /* 裁剪单元：尺寸完全由 .kara-base 撑开，.kara-hl 绝对定位重合覆盖。 */
  .kara-unit {
    position: relative;
    display: inline-block;
    white-space: pre;
    line-height: 1.45;
    margin-right: 0.12em; /* 字间距在裁剪单元之外，保证裁剪宽度 == 字宽 */
  }
  .kara-base {
    color: var(--kara-dim);
  }
  .kara-hl {
    position: absolute;
    left: 0;
    top: 0;
    color: var(--kara-hl);
    text-shadow: 0 0 14px color-mix(in srgb, var(--kara-hl) 45%, transparent);
    pointer-events: none;
    will-change: clip-path;
  }
  .kara-active .kara-unit {
    font-weight: 800;
  }
  /* 译文副行：flex-basis 100% 强制独占一行，字号与对比度都降一档。 */
  .kara-tr {
    flex: 0 0 100%;
    display: block;
    font-size: 0.78em;
    font-weight: 600;
    line-height: 1.35;
    color: var(--kara-dim);
    opacity: 0.9;
  }
  @media (prefers-reduced-motion: reduce) {
    .kara-line { transition: none; }
  }
</style>
