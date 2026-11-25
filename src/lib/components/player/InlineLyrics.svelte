<script lang="ts">
  // 大播放层内嵌歌词：与封面同处一层，右侧滚动显示同步歌词。
  // 取词/解析/滚动/逐字填充/译文/点击跳转全部在 SyncedLyrics 里，与迷你窗共用同一份逻辑。
  import SyncedLyrics from "#lib/components/lyrics/SyncedLyrics.svelte";
</script>

<div class="inline-lyrics flex flex-col h-full min-h-0">
  <SyncedLyrics variant="inline" />
</div>
