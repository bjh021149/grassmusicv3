<script lang="ts">
  // 网易云红心按钮：与播放条/大播放层/在线歌曲行复用。
  // 传入 songId（网易数字 id）；不传则从当前队列曲目的 netease:// 路径解析。
  import Icon from "@iconify/svelte";
  import { t } from "#lib/i18n";
  import { queueState } from "#lib/stores/queue/queueState.store";
  import { likedIds, toggleLiked } from "#lib/stores/netease/liked.store";

  let { songId = undefined, class: cls = "" }: { songId?: number | string | null; class?: string } = $props();

  const pathId = $derived.by(() => {
    const p = $queueState.tracks[$queueState.currentIndex]?.path ?? "";
    const m = /^netease:\/\/(\d+)\//.exec(p);
    return m ? Number(m[1]) : null;
  });
  const id = $derived(songId ?? pathId);
  const liked = $derived(id != null && $likedIds.has(Number(id)));

  let busy = $state(false);
  let hint = $state("");

  async function onClick() {
    if (id == null || busy) return;
    busy = true;
    hint = "";
    try {
      await toggleLiked(id);
    } catch (e) {
      hint = String(e instanceof Error ? e.message : e);
      setTimeout(() => (hint = ""), 3500);
    } finally {
      busy = false;
    }
  }
</script>

<button
  type="button"
  class="relative flex items-center justify-center rounded-full transition-colors disabled:opacity-50 {liked ? 'text-rose-500 dark:text-rose-400' : ''} {cls}"
  aria-label={liked ? $t("player.unlike_song") : $t("player.like_song")}
  aria-pressed={liked}
  title={hint || (liked ? $t("player.unlike_song") : $t("player.like_song"))}
  onclick={onClick}
  disabled={id == null || busy}
>
  <Icon icon={liked ? "material-symbols-light:favorite-rounded" : "material-symbols-light:favorite-outline-rounded"} width={20} />
  {#if hint}<span class="absolute -bottom-8 left-1/2 -translate-x-1/2 z-50 whitespace-nowrap rounded bg-red-600 px-2 py-1 text-[10px] text-white shadow-lg">{hint}</span>{/if}
</button>
