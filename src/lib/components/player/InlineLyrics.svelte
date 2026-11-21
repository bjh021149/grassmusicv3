<script lang="ts">
  // 大播放层内嵌歌词：与封面同处一层，右侧滚动显示同步歌词。
  // 取词/解析/滚动/逐字填充/译文/点击跳转全部在 SyncedLyrics 里，与迷你窗共用同一份逻辑；
  // 本组件只负责「歌词」小标题与外层布局。
  import Icon from "@iconify/svelte";
  import { t } from "#lib/i18n";
  import SyncedLyrics from "#lib/components/lyrics/SyncedLyrics.svelte";
</script>

<div class="inline-lyrics flex flex-col h-full min-h-0">
  <div class="flex items-center gap-2 mb-2 px-1 text-(--lc-mu)">
    <Icon icon="lucide:mic-vocal" width={15} />
    <span class="text-[10px] font-bold uppercase tracking-[0.16em]">{$t("player.lyrics")}</span>
  </div>

  <SyncedLyrics variant="inline" />
</div>
