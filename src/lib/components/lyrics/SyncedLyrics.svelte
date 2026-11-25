<script lang="ts">
  // 同步歌词滚动区 —— 大播放层（InlineLyrics）与迷你窗（MiniPlayer）共用的唯一实现。
  //
  // 逻辑只有一份：取词 → 后端 lines 优先（网易 yrc 逐字 + tlyric 译文）+ 老缓存 synced 兜底
  //            → 定位激活行 → 居中滚动（跳转瞬时 / 逐行平滑）→ 激活行逐字填充 → 点击跳转。
  // 两个调用方的差别只有外观：variant="inline"（大播放层）/ variant="mini"（迷你窗），
  // ⛔ 不要再在任何调用方里复制一份解析或滚动代码。
  import Icon from "@iconify/svelte";
  import { t } from "#lib/i18n";
  import { player } from "#lib/stores/player/player.store";
  import { playerService } from "#lib/services/player/player.service";
  import { getLyrics, type Lyrics } from "#lib/services/lyrics/lyrics.service";
  import { parseLrc } from "#lib/helper/lyrics/lrcParser";
  import LyricFill from "#lib/components/lyrics/LyricFill.svelte";
  import type { LyricLine } from "#lib/services/musicapi";

  type Status = "idle" | "loading" | "ready" | "empty" | "error";
  type Variant = "inline" | "mini";

  let {
    variant = "inline" as Variant,
    /** 容器是否真的可见：从 display:none 变可见时要重新居中（此时 offset 才有值）。 */
    visible = true,
  }: { variant?: Variant; visible?: boolean } = $props();

  const mini = $derived(variant === "mini");
  const pathFile = $derived($player?.pathFile ?? null);
  const currentMs = $derived(($player?.jsPosition ?? 0) * 1000);

  let status = $state<Status>("idle");
  let lines = $state<LyricLine[]>([]);
  let plainText = $state<string | null>(null);
  let source = $state<Lyrics["source"] | null>(null);

  /** 已发起过取词的曲目。普通变量（非 rune）：不参与响应式，避免 effect 自我触发。 */
  let charge = "";

  /** 后端已统一给出 lines；这里只兜底「老缓存只有 synced 文本」的情况。 */
  function toLines(rows: { timeMs: number; text: string }[]): LyricLine[] {
    return rows.map((r, i) => ({
      start_ms: r.timeMs,
      end_ms: i + 1 < rows.length ? rows[i + 1].timeMs : r.timeMs + 4000,
      text: r.text,
    }));
  }

  function reset() {
    lines = [];
    plainText = null;
    source = null;
  }

  function apply(res: Lyrics | null) {
    if (!res || res.source === "none" || (!res.plain && !res.synced && !res.lines?.length)) {
      reset();
      status = "empty";
      return;
    }
    // lines 已由后端解析好（网易曲目 = yrc，逐字带 words，lrc 行带 translation）。
    lines = res.lines?.length ? res.lines : res.synced ? toLines(parseLrc(res.synced)) : [];
    plainText = res.plain ?? null;
    source = res.source;
    status = "ready";
  }

  // 取词跟随当前曲目。
  // visible 同时是「要不要取词」的开关：迷你窗里另一个标签打开时本组件仍在 DOM 里（hidden），
  // 不该为一段看不见的歌词发请求。
  // ⛔ 这里不注册清理函数：visible 翻回 false 会让 effect 重跑，若在那里丢弃在飞的请求，
  //    status 会永远停在 loading。改用「返回时校验曲目是否还是当前曲目」来丢弃过期结果。
  $effect(() => {
    const path = pathFile;
    if (!path) {
      status = "idle";
      reset();
      charge = "";
      return;
    }
    if (!visible || charge === path) return;
    charge = path;
    status = "loading";
    getLyrics(path)
      .then((res) => {
        if (path !== pathFile) return;
        apply(res);
      })
      .catch(() => {
        if (path !== pathFile) return;
        reset();
        status = "error";
      });
  });

  const activeIndex = $derived.by(() => {
    let idx = -1;
    for (let i = 0; i < lines.length; i++) {
      if (lines[i].start_ms <= currentMs) idx = i;
      else break;
    }
    return idx;
  });

  // 自动滚动只依赖 activeIndex；跳转 (>3 行) 用瞬时定位，逐行推进用平滑。
  let scrollContainer = $state<HTMLDivElement | null>(null);
  let lineRefs: Record<number, HTMLElement> = {};
  let lastScrolledIndex = -1;

  $effect(() => {
    const idx = activeIndex;
    void visible;   // 可见性变化（如迷你窗切换标签）时重新居中
    if (status !== "ready" || lines.length === 0 || idx < 0 || !scrollContainer) return;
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

  // 迷你窗底部状态条：说明歌词是否带时间轴、来源是哪一个。
  const SOURCES: Record<string, string> = {
    sidecar: "mini.src_sidecar",
    lrclib: "mini.src_lrclib",
    manual: "mini.src_manual",
    server: "mini.src_server",
  };
</script>

{#snippet hint(icone: string, texte: string, tourne = false)}
  {#if mini}
    <p class="py-24 text-center text-xs text-(--lc-mu)">{texte}</p>
  {:else}
    <div class="h-full flex flex-col items-center justify-center text-center gap-2 text-(--lc-mu)">
      <Icon icon={icone} width={tourne ? 24 : 26} class={tourne ? "animate-spin" : ""} />
      <p class="text-sm">{texte}</p>
    </div>
  {/if}
{/snippet}

<div class="syl flex flex-col flex-1 min-h-0" class:syl-inline={!mini} class:syl-mini={mini}>
  <div
    class="flex-1 min-h-0 overflow-y-auto {mini ? 'scrollbar-app mini-paroles' : 'scrollbar-none inline-paroles'}"
    bind:this={scrollContainer}
  >
    {#if status === "idle" || !pathFile}
      {@render hint("lucide:music", $t("lyrics.no_track"))}
    {:else if status === "loading"}
      {@render hint("lucide:loader-2", mini ? $t("mini.lyrics_loading") : $t("lyrics.searching"), true)}
    {:else if status === "error"}
      {@render hint("lucide:wifi-off", $t("lyrics.offline"))}
    {:else if status === "empty"}
      {@render hint("lucide:file-x", mini ? $t("mini.lyrics_empty") : $t("lyrics.empty"))}
    {:else if lines.length > 0}
      <div class="flex flex-col {mini ? '' : 'gap-1'}">
        {#if mini}
          <div class="h-27.5 shrink-0"></div>
        {:else}
          <div class="h-[28%] shrink-0"></div>
        {/if}
        {#each lines as line, i (i)}
          <button
            type="button"
            bind:this={lineRefs[i]}
            class="syl-line"
            class:is-active={i === activeIndex}
            class:is-past={i < activeIndex}
            title={mini ? $t("mini.jump_line") : undefined}
            onclick={() => seekTo(line.words?.[0]?.start_ms ?? line.start_ms)}
          >
            {#if i === activeIndex}
              <LyricFill {line} {currentMs} />
            {:else}
              {line.text || "♪"}
            {/if}
            {#if line.translation}
              <span class="syl-tr">{line.translation}</span>
            {/if}
          </button>
        {/each}
        {#if mini}
          <div class="h-27.5 shrink-0"></div>
        {:else}
          <div class="h-[45%] shrink-0"></div>
        {/if}
      </div>
    {:else if plainText}
      <p class="px-3 py-8 whitespace-pre-line {mini ? 'text-sm leading-relaxed text-(--lc-tx2)' : 'text-base leading-relaxed font-medium text-(--lc-tx2)'}">
        {plainText}
      </p>
    {/if}
  </div>

  {#if mini && status === "ready"}
    <span class="shrink-0 h-6.5 flex items-center px-4 text-[10px] text-(--lc-mu2) border-t border-(--lc-trait)">
      {lines.length > 0 ? $t("mini.lyrics_synced") : $t("mini.lyrics_plain")}{#if source && SOURCES[source]} · {$t(SOURCES[source])}{/if}
    </span>
  {/if}
</div>

<style>
  .syl {
    min-width: 0;
  }

  /* ── 共用 ── */
  .syl-line {
    display: block;
    width: 100%;
    text-align: left;
    cursor: pointer;
    border: 0;
    background: none;
    font: inherit;
    color: inherit;
  }
  .syl-tr {
    display: block;
    font-weight: 600;
    opacity: 0.72;
  }

  /* ── 大播放层：上下柔光渐隐、隐藏滚动条、悬停仅微亮文字以免出现框块 ── */
  .inline-paroles {
    mask-image: linear-gradient(180deg, transparent, #000 14%, #000 84%, transparent);
    -webkit-mask-image: linear-gradient(180deg, transparent, #000 14%, #000 84%, transparent);
  }
  .syl-inline .syl-line {
    padding: 0.5rem 0.25rem;
    border-radius: 0.5rem;
    font-size: 20px;
    line-height: 1.4;
    font-weight: 600;
    color: var(--lc-mu);
    transform-origin: left center;
    transform: scale(0.96);
    transition: color 0.4s ease, transform 0.45s cubic-bezier(0.22, 1, 0.36, 1), opacity 0.4s ease;
    will-change: color, transform;
  }
  .syl-inline .syl-line:hover {
    color: var(--lc-tx2);
  }
  .syl-inline .syl-line.is-active {
    color: var(--lc-acc-soft);
    transform: scale(1);
    font-weight: 800;
  }
  .syl-inline .syl-line.is-past {
    color: var(--lc-mu2);
    opacity: 0.78;
    transform: scale(0.94);
  }
  .syl-inline .syl-tr {
    margin-top: 0.12em;
    font-size: 0.66em;
    line-height: 1.35;
  }

  /* ── 迷你窗：字号小一档，激活行放大并让首字取强调色 ── */
  .syl-mini .syl-line {
    padding: 0.3125rem 1.25rem;
    font-size: 17px;
    line-height: 1.35;
    font-weight: 700;
    color: var(--lc-ly);
    transform-origin: left center;
    transition: color 0.25s, transform 0.25s;
    text-wrap: pretty;
  }
  .syl-mini .syl-line:hover {
    color: var(--lc-tx2);
  }
  .syl-mini .syl-line.is-active {
    color: var(--lc-tx);
    transform: scale(1.04);
  }
  .syl-mini .syl-line.is-active::first-letter {
    color: var(--lc-acc);
  }
  .syl-mini .syl-line.is-past {
    color: var(--lc-ly-passe);
  }
  .syl-mini .syl-tr {
    margin-top: 0.1em;
    font-size: 0.72em;
    line-height: 1.3;
  }
</style>
