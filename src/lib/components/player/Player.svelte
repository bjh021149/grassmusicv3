<script lang="ts">
import Icon from "@iconify/svelte";
import LoadingRing from "#lib/components/ui/loader/LoadingRing.svelte";
import { t } from "#lib/i18n";
import PlayerProgressBar from "./PlayerProgressBar.svelte";
import PlayerSoundBar from "./PlayerSoundBar.svelte";
import { toggleQueuePanel } from "#lib/stores/queue/queueUi.store";

import { player } from "#lib/stores/player/player.store";
import { queueState } from "#lib/stores/queue/queueState.store";
import { displayTitle } from "#lib/helper/tools/stringTools";
import { dateToYear, minutesSeconds } from "#lib/helper/tools/dateTools";
import ImgZoom from "#lib/components/ui/tools/ImgZoom.svelte";
import { playerService } from "#lib/services/player/player.service";
import { liked } from "#lib/stores/playlist/like.store";
import { couleurMorceau } from "#lib/stores/player/trackColor.store";
import { get } from "svelte/store";
import { locateOne, trackLink, artistLink, albumLink, yearLink, type TrackLocation } from "#lib/helper/library/trackLocation";
import { playbackCover } from "#lib/helper/tools/playbackCover";
import { currentPlayMode, nextPlayMode, playModeFlags, playModeIcon, playModeLabelKey } from "#lib/helper/tools/playMode";
import { goto } from "$app/navigation";
import { networkPlayerStore } from "#lib/stores/audio/networkPlayer.store";
import { openNowPlaying } from "#lib/stores/ui/nowPlaying.store";
import { radioPlayer } from "#lib/stores/radio/radioPlayer.store";
import RadioPlayerBar from "./RadioPlayerBar.svelte";
import PlayerLyricLine from "./PlayerLyricLine.svelte";
import LikeButton from "#lib/components/player/LikeButton.svelte";
import PlaybackSpeedButton from "./PlaybackSpeedButton.svelte";
import ChaptersButton from "./ChaptersButton.svelte";
import TrackContextMenu from "#lib/components/ui/contextmenu/TrackContextMenu.svelte";

let contextMenu = $state<{ x: number; y: number } | null>(null);

import { chapters, chapterAt } from "#lib/stores/podcast/chapters.store";

const audioFile = $derived($player?.audioFile);
const audioTags = $derived(audioFile?.tags);
// Épisode de podcast : pas de cœur, il ne rejoint pas les titres aimés.
const episode = $derived(audioTags?.media_type === "podcast");
// Chapitres de l'épisode : repères sur la barre, chapitre en cours sous le titre.
const listeChapitres = $derived(episode ? $chapters.list : []);
const hasTrack = $derived(!!$player?.pathFile);
const isPlaying = $derived($player?.status === "playing");
// Le son n'a pas encore démarré (ouverture du DAC, décodage).
const enAttente = $derived(isPlaying && !!$player?.isPreparing);
const duration = $derived($player?.duration ?? 0);
const jsPosition = $derived($player?.jsPosition ?? 0);
const jsPositionPercent = $derived(duration ? Math.min(100, Math.max(0, (jsPosition / duration) * 100)) : 0);
const coverSrc = $derived(
  playbackCover($queueState.tracks[$queueState.currentIndex]?.cover, audioTags?.attached_images?.[0]?.image_src),
);

const annee = $derived(audioTags?.year ? dateToYear(audioTags.year) : "");

// Titre du tag, sinon nom de fichier (DSF/DFF sans DITI ni ID3).
const trackTitle = $derived(displayTitle(audioTags?.title, $player?.pathFile, $t("common.unknown_title")));

// ─── Fiche du morceau : titre, artiste et album mènent quelque part ───
// Le chemin seul, pas `$player` : la boucle de progression relançait l'effet à chaque image.
let lieu = $state<TrackLocation | null>(null);
const cheminLu = $derived($player?.pathFile ?? null);
let cheminResolu: string | null = null;

$effect(() => {
  const chemin = cheminLu;
  if (chemin === cheminResolu) return;
  cheminResolu = chemin;
  lieu = null;
  if (!chemin) return;
  locateOne(chemin).then((trouve) => {
    if (get(player)?.pathFile === chemin) lieu = trouve;
  });
});

const currentContextTrack = $derived(hasTrack ? {
  id: lieu?.library_track_id,
  path: $player?.pathFile,
  title: trackTitle,
  artist: audioTags?.artist,
  album: audioTags?.album,
  duration: duration,
  cover: coverSrc,
  album_id: lieu?.library_album_id,
  artist_id: lieu?.artist_id,
  library_id: lieu?.library_id,
} : null);

function handleSeek(percent: number) {
  if (duration) playerService.seekTo((percent / 100) * duration);
}


// 一个按钮循环四种播放模式：顺序 → 列表循环 → 单曲循环 → 随机。
const modeLecture = $derived(currentPlayMode($queueState.isShuffled, $queueState.repeatMode));
const libelleMode = $derived($t(playModeLabelKey(modeLecture)));

async function changerMode() {
  const suivant = playModeFlags(nextPlayMode(modeLecture));
  if ($queueState.isShuffled !== suivant.isShuffled) await queueState.setIsShuffled(suivant.isShuffled);
  if ($queueState.repeatMode !== suivant.repeatMode) await queueState.setRepeatMode(suivant.repeatMode);
}

const ib = "relative w-9.5 h-9.5 shrink-0 flex items-center justify-center rounded-full cursor-pointer transition-colors text-(--lc-ic) hover:text-(--lc-ic-fort) hover:bg-(--lc-survol)";
const actif = "text-(--lc-acc)! after:absolute after:bottom-0.75 after:left-1/2 after:-ml-[1.5px] after:w-0.75 after:h-0.75 after:rounded-full after:bg-current";
const gros = "w-11 h-11 shrink-0 flex items-center justify-center rounded-full cursor-pointer transition-colors text-(--lc-ic-fort) hover:bg-(--lc-survol)";
</script>

<!-- Info cliquable quand elle mène à une fiche. -->
{#snippet info(texte: string, classes: string, cible: string | null)}
  {#if cible}
    <button type="button" class="{classes} min-w-0 truncate text-left cursor-pointer hover:underline underline-offset-3" title={texte} onclick={() => goto(cible)}>{texte}</button>
  {:else}
    <span class="{classes} min-w-0 truncate" title={texte}>{texte}</span>
  {/if}
{/snippet}

<div class="shrink-0 px-2.5 pt-1.5 pb-2.5">
  <!-- Pas d'overflow-hidden : le menu Sortie et le détail de la chaîne débordent vers le haut. -->
  <div class="lecteur group/lecteur relative rounded-[18px]" style:--lh={$couleurMorceau.h} style:--ls={$couleurMorceau.s}>
    <!-- ─── Pochette et titres · commandes et progression · actions ─── -->
    {#if $radioPlayer.station}
      <RadioPlayerBar {ib} {gros} />
    {:else}
    <!-- 歌词层：相对整个播放控制框（.lecteur）绝对居中，不随左侧歌名/歌手宽度变化而偏移 -->
    <div
      class="pointer-events-none absolute inset-y-0 left-1/2 -translate-x-1/2 z-0
             flex items-center justify-center max-lg:hidden
             w-[min(42rem,calc(100%-40rem))]"
    >
      <PlayerLyricLine />
    </div>

    <!-- 歌词与按钮之间的模糊间隔层：悬浮时盖上来，把居中歌词磨虚。 -->
    <div class="pointer-events-none absolute inset-y-1.5 left-[19.5rem] right-1.5 z-[1] max-lg:hidden
                opacity-0 group-hover/lecteur:opacity-100 group-focus-within/lecteur:opacity-100 transition-opacity duration-200
                group-hover/lecteur:backdrop-blur-[3px] group-focus-within/lecteur:backdrop-blur-[3px]
                bg-(--lc-survol)/40 rounded-[14px]" aria-hidden="true"></div>

    <div
      class="relative z-10 flex items-stretch gap-7 max-[1250px]:gap-5 h-23 pl-2 pr-5
             max-lg:flex-col max-lg:h-auto max-lg:py-3 max-lg:gap-y-2"
    >
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class="shrink-0 max-w-[19rem] max-lg:max-w-full min-w-0 flex items-center gap-3.5"
        oncontextmenu={(e) => {
          if (hasTrack) {
            e.preventDefault();
            contextMenu = { x: e.clientX, y: e.clientY };
          }
        }}
      >
        {#if hasTrack}
          <div class="relative shrink-0 group/cover">
            <div class="lecteur-pochette w-19 h-19 rounded-xl overflow-hidden">
              <ImgZoom src={coverSrc} />
            </div>
            <!-- Pastille de lecture, détourée de la couleur du lecteur. -->
            {#if isPlaying}
              <span class="absolute -bottom-0.5 -right-0.5 w-3 h-3 rounded-full bg-emerald-500 ring-2 ring-white dark:ring-[#141816]"></span>
            {/if}
            <!-- 展开全屏大播放（封面本体仍可点击放大）。 -->
            <button
              type="button"
              class="absolute top-1 right-1 w-6 h-6 rounded-md flex items-center justify-center bg-black/55 text-white opacity-0 group-hover/cover:opacity-100 focus-visible:opacity-100 transition-opacity cursor-pointer"
              title={$t("now_playing.expand")}
              aria-label={$t("now_playing.expand")}
              onclick={openNowPlaying}
            >
              <Icon icon="material-symbols-light:open-in-full-rounded" width="14" />
            </button>
          </div>
          <!-- 歌名与歌手各自独立容器与弹性宽度，外部容器随最长一行自适应（受 max-w 封顶，不相互挤压） -->
          <div class="w-fit max-w-full min-w-0 flex flex-col gap-0.75 leading-tight">
            <div class="w-fit max-w-full min-w-0 flex">
              {@render info(trackTitle, "text-[17px] font-bold tracking-[-0.01em] text-(--lc-tx)", trackLink(lieu))}
            </div>
            {#if audioTags?.artist}
              <div class="w-fit max-w-full min-w-0 flex">
                {@render info(audioTags.artist, "text-sm font-medium text-(--lc-acc)", artistLink(lieu))}
              </div>
            {/if}
            {#if listeChapitres.length}
              {@const i = chapterAt(listeChapitres, jsPosition)}
              {#if i >= 0}
                <button type="button" class="self-start flex items-center gap-1 max-w-full min-w-0 text-xs font-medium text-(--lc-mu) cursor-pointer hover:text-(--lc-tx2)"
                        title={$t("podcasts.chapters")} onclick={() => chapters.setOpen(true)}>
                  <Icon icon="material-symbols-light:toc-rounded" width="15" class="shrink-0" />
                  <span class="truncate">{listeChapitres[i].title || $t("podcasts.chapter_untitled").replace("{n}", String(i + 1))}</span>
                </button>
              {/if}
            {:else if audioTags?.album || annee}
              <div class="w-fit max-w-full min-w-0 flex items-center gap-1 text-xs text-(--lc-mu) whitespace-nowrap">
                {#if audioTags?.album}{@render info(audioTags.album, "text-(--lc-mu)", albumLink(lieu))}{/if}
                {#if audioTags?.album && annee}<span class="shrink-0">·</span>{/if}
                {#if annee}
                  {@const cible = yearLink(lieu, annee)}
                  {#if cible}
                    <button type="button" class="shrink-0 font-medium tabular-nums text-(--lc-mu) cursor-pointer hover:text-(--lc-tx2) hover:underline underline-offset-3"
                            title={$t("player.year_albums").replace("{y}", annee)} onclick={() => goto(cible)}>{annee}</button>
                  {:else}
                    <span class="shrink-0 font-medium tabular-nums text-(--lc-mu)">{annee}</span>
                  {/if}
                {/if}
              </div>
            {/if}
          </div>
        {:else}
          <div class="lecteur-pochette w-19 h-19 shrink-0 rounded-xl overflow-hidden">
            <img src="/images/no-cd.png" alt="" class="w-full h-full object-cover" />
          </div>
          <span class="text-sm text-(--lc-mu)">{$t("player.no_track")}</span>
        {/if}
      </div>

      <!-- 右侧控制层：悬浮才出现，盖在居中歌词上。 -->
      <div class="relative flex-1 min-w-0 flex items-center max-lg:w-full">
        <div class="relative z-10 w-full flex items-center gap-7 max-[1250px]:gap-5
                    max-lg:opacity-100 max-lg:pointer-events-auto
                    opacity-0 pointer-events-none transition-opacity duration-200
                    group-hover/lecteur:opacity-100 group-hover/lecteur:pointer-events-auto
                    group-focus-within/lecteur:opacity-100 group-focus-within/lecteur:pointer-events-auto">
          <div class="flex-1 min-w-0 flex flex-col items-center gap-1.5">
        <div class="flex items-center gap-1.5">
          <button type="button" class="{ib} {modeLecture !== 'sequence' ? actif : ''}" title={libelleMode} aria-label={libelleMode} onclick={changerMode}>
            <Icon icon={playModeIcon(modeLecture)} width="22" />
          </button>
          <button type="button" class={gros} title={$t("player.prev")} aria-label={$t("player.prev")} onclick={() => playerService.prevTrack()}>
            <Icon icon="material-symbols-light:skip-previous-rounded" width="32" />
          </button>
          <button
            type="button"
            class="lecteur-lecture relative w-12.5 h-12.5 mx-2 shrink-0 flex items-center justify-center rounded-full cursor-pointer
                   bg-(--lc-play) text-(--lc-play-tx) transition-transform hover:scale-105 active:scale-95"
            title={enAttente ? $t("player.preparing") : isPlaying ? $t("player.pause") : $t("player.play")}
            aria-label={isPlaying ? $t("player.pause") : $t("player.play")}
            aria-busy={enAttente}
            onclick={() => playerService.handleTogglePlay()}
          >
            <Icon icon={isPlaying ? "material-symbols-light:pause-rounded" : "material-symbols-light:play-arrow-rounded"} width="32" />
            <LoadingRing actif={enAttente} />
          </button>
          <button type="button" class={gros} title={$t("player.next")} aria-label={$t("player.next")} onclick={() => playerService.nextTrack()}>
            <Icon icon="material-symbols-light:skip-next-rounded" width="32" />
          </button>
          <button type="button" class="{ib} max-[1080px]:hidden disabled:opacity-40 disabled:cursor-default" disabled={!hasTrack}
                  title={$t("player.stop")} aria-label={$t("player.stop")} onclick={() => playerService.stopPlay()}>
            <Icon icon="material-symbols-light:stop-outline-rounded" width="22" />
          </button>
        </div>
        <div class="flex items-center gap-3 w-full font-mono text-[11px] tabular-nums text-(--lc-mu)">
          <span class="min-w-9 text-right">{minutesSeconds(jsPosition)}</span>
          <div class="flex-1 min-w-0"><PlayerProgressBar position={jsPositionPercent} marks={duration ? listeChapitres.map((c) => (c.start / duration) * 100) : []} onseek={handleSeek} /></div>
          <span class="min-w-9">{minutesSeconds(audioFile?.duration ?? 0)}</span>
        </div>
      </div>

          <div class="shrink-0 flex items-center justify-end gap-0.5">
        {#if listeChapitres.length}
          <ChaptersButton />
        {/if}
        {#if episode && $networkPlayerStore.selected?.kind !== "upnp"}
          <PlaybackSpeedButton />
        {/if}
        {#if hasTrack && $player?.pathFile && !episode}
          {#if $player.pathFile.startsWith("netease://")}
            <!-- 网易在线曲目：红心走网易账号，与参考项目的 ♡/♥ 一致。 -->
            <LikeButton class="{ib} favori" />
          {:else}
          {@const aime = $liked.paths.has($player.pathFile)}
          <button type="button" class="favori {ib} {aime ? 'text-[#e2566a]! dark:text-[#ff7a88]!' : ''}" title={$t("player.like")} aria-label={$t("player.like")} aria-pressed={aime}
                  onclick={() => $player?.pathFile && liked.toggle($player.pathFile)}>
            <Icon icon={aime ? "material-symbols-light:favorite-rounded" : "material-symbols-light:favorite-outline-rounded"} width="22" />
            </button>
          {/if}
        {/if}
        <button type="button" class={ib} title={$t("player.queue")} aria-label={$t("player.queue")} onclick={toggleQueuePanel}>
          <Icon icon="material-symbols-light:queue-music-rounded" width="22" />
        </button>

          <span class="w-px h-5.5 mx-2 shrink-0 bg-(--lc-trait) max-md:hidden"></span>
          <PlayerSoundBar />
          </div>
        </div>
      </div>
    </div>
    {/if}
  </div>
</div>

{#if contextMenu && currentContextTrack}
  <TrackContextMenu
    track={currentContextTrack}
    x={contextMenu.x}
    y={contextMenu.y}
    onclose={() => (contextMenu = null)}
  />
{/if}
