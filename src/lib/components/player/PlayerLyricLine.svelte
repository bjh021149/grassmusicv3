<script lang="ts">
  // 播放条歌词层：铺满整个播放控制块，只显示当前高亮行。
  // 控制按钮（进度、播放、模式、停止、右侧操作）悬浮时作为玻璃层盖在它上面。
  import { t } from "#lib/i18n";
  import { player } from "#lib/stores/player/player.store";
  import { getLyrics } from "#lib/services/lyrics/lyrics.service";
  import { parseLrc, type LrcLine } from "#lib/helper/lyrics/lrcParser";
  import LyricFill from "#lib/components/lyrics/LyricFill.svelte";
  import type { LyricLine } from "#lib/services/musicapi";

  const pathFile = $derived($player?.pathFile ?? null);
  const currentMs = $derived(($player?.jsPosition ?? 0) * 1000);

  let lines = $state<LyricLine[]>([]);
  let plain = $state<string | null>(null);

  /** 后端已统一给出 lines；这里只兜底「老缓存只有 synced 文本」的情况。 */
  function toLines(rows: LrcLine[]): LyricLine[] {
    return rows.map((r, i) => ({
      start_ms: r.timeMs,
      end_ms: i + 1 < rows.length ? rows[i + 1].timeMs : r.timeMs + 4000,
      text: r.text,
    }));
  }

  // 取词跟随当前曲目；切歌后旧请求不再写回。
  $effect(() => {
    const path = pathFile;
    if (!path) {
      lines = [];
      plain = null;
      return;
    }
    let vivant = true;
    getLyrics(path)
      .then((res) => {
        if (!vivant || path !== pathFile) return;
        if (!res || res.source === "none" || (!res.synced && !res.plain && !res.lines?.length)) {
          lines = [];
          plain = null;
          return;
        }
        // lines 由后端解析好（网易曲目 = yrc 逐字），本组件只管渲染。
        lines = res.lines?.length ? res.lines : res.synced ? toLines(parseLrc(res.synced)) : [];
        plain = res.plain;
      })
      .catch(() => {
        if (vivant && path === pathFile) {
          lines = [];
          plain = null;
        }
      });
    return () => { vivant = false; };
  });

  const activeIndex = $derived.by(() => {
    let idx = -1;
    for (let i = 0; i < lines.length; i++) {
      if (lines[i].start_ms <= currentMs) idx = i;
      else break;
    }
    return idx;
  });
  /** 当前行对象（逐字填充要用 words，不能只留文本）。 */
  const ligne = $derived(lines.length ? (lines[activeIndex >= 0 ? activeIndex : 0] ?? null) : null);
  const repli = $derived.by(() => {
    if (ligne) return "";
    if (plain) return plain.split("\n").find((l) => l.trim()) ?? "";
    return pathFile ? $t("lyrics.empty") : $t("lyrics.no_track");
  });

  // ─── 装不下时围绕中心左右摆动（两端对齐时停下换向）───
  let boite = $state<HTMLDivElement | null>(null);
  let piste = $state<HTMLSpanElement | null>(null);
  let largeurBoite = $state(0);
  let debord = $state(0);

  $effect(() => {
    void ligne;
    void repli;
    void largeurBoite;
    const el = piste;
    const box = boite;
    if (!el || !box || !box.clientWidth) return;
    const d = el.scrollWidth - box.clientWidth;
    debord = d > 2 ? d : 0;
  });

  const duree = $derived(debord ? Math.min(30, Math.max(5, 2 + debord / 40)) : 0);
  const stylePiste = $derived(
    debord > 0
      ? `--glisse:${debord / 2}px;animation:lyric-balance ${duree}s ease-in-out infinite alternate`
      : "",
  );
</script>

<div
  class="relative flex w-full min-w-0 flex-col items-center justify-center gap-0.5 overflow-hidden"
  bind:this={boite}
  bind:clientWidth={largeurBoite}
>
  <span
    bind:this={piste}
    class="bar-lyric inline-block shrink-0 whitespace-nowrap text-[15px] font-semibold leading-none {ligne ? 'text-(--lc-tx)' : 'text-(--lc-mu)'}"
    style={stylePiste}
  >
    {#if ligne}
      <LyricFill line={ligne} {currentMs} />
    {:else}
      {repli || (pathFile ? $t("lyrics.empty") : $t("lyrics.no_track"))}
    {/if}
  </span>
  <!-- 译文副行：整行 `tlyric`，不参与逐字填充，过长裁掉（不另开滚动）。 -->
  {#if ligne?.translation}
    <span class="bar-trunc text-[11px] font-medium leading-none text-(--lc-mu)">{ligne.translation}</span>
  {/if}
</div>

<style>
  @keyframes lyric-balance {
    from { transform: translateX(var(--glisse, 0px)); }
    to { transform: translateX(calc(-1 * var(--glisse, 0px))); }
  }

  .bar-lyric { will-change: transform; }

  /* 译文：一行封顶，超出用省略号，避免把播放条撑高。 */
  .bar-trunc {
    max-width: 100%;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  @media (prefers-reduced-motion: reduce) {
    .bar-lyric { animation: none !important; }
  }
</style>
