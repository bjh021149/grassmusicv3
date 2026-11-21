<script lang="ts">
  // 一行歌词的「逐字填充」渲染单元 —— 播放条、大播放层、在线预览共用。
  //
  // 原理（对齐 Flutter HighlightedLinePainter / KaraokeLyrics）：
  //   同一个字画两层，底层暗、顶层亮，顶层用 clip-path: inset(0 (1-p)*100% 0 0)
  //   裁掉右侧 → p=0.5 时只亮左半字。
  //   - 行有 words（YRC 逐字）→ 每个字用自己的 start/duration 算 p；
  //   - 行没有 words（LRC / 翻译）→ 整行按行时间算 p，退化成「扫过」效果。
  //
  // ⛔ 不要在调用方再判一次格式：格式由数据自身决定，有 words 就逐字。
  import type { LyricLine } from "#lib/services/musicapi";

  let {
    line,
    currentMs,
    /** 字间距（em）。默认 0：保持与原文本完全相同的总宽度，便于父级测量/滚动。 */
    gap = "0em",
    class: classes = "",
  }: {
    line: LyricLine;
    currentMs: number;
    gap?: string;
    class?: string;
  } = $props();

  function progress(start: number, duration: number): number {
    if (duration <= 0) return currentMs >= start ? 1 : 0;
    const p = (currentMs - start) / duration;
    return p < 0 ? 0 : p > 1 ? 1 : p;
  }

  const hasWords = $derived(!!line.words && line.words.length > 0);
  const lineP = $derived(progress(line.start_ms, Math.max(1, line.end_ms - line.start_ms)));
</script>

<span class="lyric-fill {classes}" style="--lf-gap: {gap}">
  {#if hasWords}
    {#each line.words! as w (w.start_ms)}
      {@const p = progress(w.start_ms, w.duration_ms)}
      <span class="lf-unit">
        <span class="lf-base">{w.word}</span>
        <span class="lf-hl" style="clip-path: inset(0 {(1 - p) * 100}% 0 0)">{w.word}</span>
      </span>
    {/each}
  {:else}
    <span class="lf-unit">
      <span class="lf-base">{line.text || "♪"}</span>
      <span class="lf-hl" style="clip-path: inset(0 {(1 - lineP) * 100}% 0 0)">{line.text || "♪"}</span>
    </span>
  {/if}
</span>

<style>
  .lyric-fill {
    display: inline;
  }
  /* 裁剪单元：宽度只由底层字撑开，顶层绝对定位重合，不改总宽。 */
  .lf-unit {
    position: relative;
    display: inline-block;
    white-space: pre;
    margin-right: var(--lf-gap, 0em);
  }
  .lf-base {
    opacity: 0.34;
  }
  .lf-hl {
    position: absolute;
    left: 0;
    top: 0;
    opacity: 1;
    text-shadow: 0 0 12px color-mix(in srgb, currentColor 40%, transparent);
    pointer-events: none;
    will-change: clip-path;
  }
</style>
