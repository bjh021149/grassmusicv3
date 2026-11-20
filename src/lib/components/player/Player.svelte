<script lang="ts">
import Icon from "@iconify/svelte";
import LoadingRing from "#lib/components/ui/loader/LoadingRing.svelte";
import { t } from "#lib/i18n";
import PlayerProgressBar from "./PlayerProgressBar.svelte";
import PlayerSoundBar from "./PlayerSoundBar.svelte";
import { toggleQueuePanel } from "#lib/stores/queue/queueUi.store";
import { toggleLyricsPanel, lyricsPanelOpened } from "#lib/stores/lyrics/lyricsPanel.store";
import LyricsPanel from "#lib/components/lyrics/LyricsPanel.svelte";
import { player } from "#lib/stores/player/player.store";
import { queueState } from "#lib/stores/queue/queueState.store";
import { displayTitle } from "#lib/helper/tools/stringTools";
import { dateToYear, minutesSeconds } from "#lib/helper/tools/dateTools";
import ImgZoom from "#lib/components/ui/tools/ImgZoom.svelte";
import { playerService } from "#lib/services/player/player.service";
import { liked } from "#lib/stores/playlist/like.store";
import StatusBar from "#lib/components/ui/statusbar/StatusBar.svelte";
import { couleurMorceau } from "#lib/stores/player/trackColor.store";
import { get } from "svelte/store";
import { locateOne, trackLink, artistLink, albumLink, yearLink, type TrackLocation } from "#lib/helper/library/trackLocation";
import { playbackCover } from "#lib/helper/tools/playbackCover";
import { goto } from "$app/navigation";
import { settingsStore } from "#lib/stores/settings/settings.store";
import { detectOS } from "#lib/helper/tools/osDetection";
import { networkPlayerStore } from "#lib/stores/audio/networkPlayer.store";
import NetworkMenu from "#lib/components/player/NetworkMenu.svelte";
import { openDecodePanel, openNowPlaying } from "#lib/stores/ui/nowPlaying.store";
import { resolveShortcuts } from "#lib/config/shortcuts";
import { radioPlayer } from "#lib/stores/radio/radioPlayer.store";
import RadioPlayerBar from "./RadioPlayerBar.svelte";
import LikeButton from "#lib/components/player/LikeButton.svelte";
import PlaybackSpeedButton from "./PlaybackSpeedButton.svelte";
import ChaptersButton from "./ChaptersButton.svelte";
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

// ─── Pied de carte ───
// Format, décodage, sortie et chemin ne vivent plus ici : ils sont dans le panneau
// de décodage, qu'on ouvre par le raccourci ou par le bouton du pied de carte.
const mac = detectOS() === "macos";
const toucheDecode = $derived.by(() => {
  const liant = resolveShortcuts($settingsStore.shortcuts).showPipeline?.[0] ?? "Mod+I";
  const touches = liant.split("+").map((p) =>
    p === "Mod" ? (mac ? "⌘" : "Ctrl") : p === "Alt" ? (mac ? "⌥" : "Alt") : p === "Shift" ? (mac ? "⇧" : "Shift") : p,
  );
  return mac ? touches.join("") : touches.join("+");
});

const pastille = "shrink-0 h-5.5 px-2 flex items-center gap-1.5 rounded-full whitespace-nowrap text-[10.5px] font-semibold border";
// Service actif : pastille verte, voyant allumé.
const voyant = "w-1.5 h-1.5 rounded-full bg-current shadow-[0_0_6px_currentColor]";
const pastilleCliquable = "cursor-pointer transition-colors hover:border-current/50";

function handleSeek(percent: number) {
  if (duration) playerService.seekTo((percent / 100) * duration);
}


const repetitions = ["off", "one", "all"] as const;
const libelleRepetition = $derived(
  $queueState.repeatMode === "one" ? $t("player.repeat_one") : $queueState.repeatMode === "all" ? $t("player.repeat_all") : $t("player.repeat_off"),
);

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
  <div class="lecteur relative rounded-[18px]" style:--lh={$couleurMorceau.h} style:--ls={$couleurMorceau.s}>
    <!-- ─── Pochette et titres · commandes et progression · actions ─── -->
    {#if $radioPlayer.station}
      <RadioPlayerBar {ib} {gros} />
    {:else}
    <div
      class="grid grid-cols-[minmax(220px,1fr)_minmax(300px,1.4fr)_minmax(max-content,1fr)] items-center gap-7 max-[1250px]:gap-5 h-23 pl-2 pr-5
             max-lg:grid-cols-[minmax(0,1fr)_auto] max-lg:h-auto max-lg:py-3 max-lg:gap-x-3 max-lg:gap-y-2"
    >
      <div class="flex items-center gap-4 min-w-0">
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
          <div class="min-w-0 flex flex-col gap-0.75 leading-tight">
            {@render info(trackTitle, "text-[17px] font-bold tracking-[-0.01em] text-(--lc-tx)", trackLink(lieu))}
            <span class="flex items-center gap-1 min-w-0 text-sm font-medium text-(--lc-tx2) whitespace-nowrap">
              {#if audioTags?.artist}{@render info(audioTags.artist, "text-(--lc-acc) shrink-0 max-w-[75%]", artistLink(lieu))}{/if}
              {#if audioTags?.album}
                <span class="shrink-0 text-(--lc-mu)">·</span>
                {@render info(audioTags.album, "text-(--lc-mu)", albumLink(lieu))}
              {/if}
            </span>
            {#if listeChapitres.length}
              {@const i = chapterAt(listeChapitres, jsPosition)}
              {#if i >= 0}
                <button type="button" class="self-start flex items-center gap-1 max-w-full min-w-0 text-xs font-medium text-(--lc-mu) cursor-pointer hover:text-(--lc-tx2)"
                        title={$t("podcasts.chapters")} onclick={() => chapters.setOpen(true)}>
                  <Icon icon="material-symbols-light:toc-rounded" width="15" class="shrink-0" />
                  <span class="truncate">{listeChapitres[i].title || $t("podcasts.chapter_untitled").replace("{n}", String(i + 1))}</span>
                </button>
              {/if}
            {/if}
            {#if annee}
              {@const cible = yearLink(lieu, annee)}
              {#if cible}
                <button type="button" class="self-start text-xs font-medium tabular-nums text-(--lc-mu) cursor-pointer hover:text-(--lc-tx2) hover:underline underline-offset-3"
                        title={$t("player.year_albums").replace("{y}", annee)} onclick={() => goto(cible)}>{annee}</button>
              {:else}
                <span class="text-xs font-medium tabular-nums text-(--lc-mu)">{annee}</span>
              {/if}
            {/if}
          </div>
        {:else}
          <div class="lecteur-pochette w-19 h-19 shrink-0 rounded-xl overflow-hidden">
            <img src="/images/no-cd.png" alt="" class="w-full h-full object-cover" />
          </div>
          <span class="text-sm text-(--lc-mu)">{$t("player.no_track")}</span>
        {/if}
      </div>

      <div class="justify-self-center w-full max-w-155 flex flex-col items-center gap-1.5 min-w-0 max-lg:max-w-none max-lg:col-span-2 max-lg:row-start-2">
        <div class="flex items-center gap-1.5">
          <button type="button" class="{ib} {$queueState.isShuffled ? actif : ''}" title={$t("player.shuffle")} aria-label={$t("player.shuffle")} aria-pressed={$queueState.isShuffled}
                  onclick={() => queueState.setIsShuffled(!$queueState.isShuffled)}>
            <Icon icon="material-symbols-light:shuffle-rounded" width="22" />
          </button>
          <button type="button" class="{ib} max-[1250px]:hidden" title={$t("player.back10")} aria-label={$t("player.back10")}
                  onclick={() => playerService.seekTo(Math.max(0, jsPosition - 10))}>
            <Icon icon="material-symbols-light:replay-10-rounded" width="22" />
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
          <button type="button" class="{ib} max-[1250px]:hidden" title={$t("player.fwd10")} aria-label={$t("player.fwd10")}
                  onclick={() => duration && playerService.seekTo(Math.min(duration, jsPosition + 10))}>
            <Icon icon="material-symbols-light:forward-10-rounded" width="22" />
          </button>
          <button type="button" class="{ib} {$queueState.repeatMode !== 'off' ? actif : ''}" title={libelleRepetition} aria-label={libelleRepetition}
                  onclick={() => queueState.setRepeatMode(repetitions[(repetitions.indexOf($queueState.repeatMode) + 1) % 3])}>
            <Icon icon={$queueState.repeatMode === "one" ? "material-symbols-light:repeat-one-rounded" : "material-symbols-light:repeat-rounded"} width="22" />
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

      <div class="flex items-center justify-end gap-0.5 max-lg:col-start-2 max-lg:row-start-1">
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
        <button type="button" class="{ib} {$lyricsPanelOpened ? actif : ''}" title={$t("player.lyrics")} aria-label={$t("player.lyrics")} aria-pressed={$lyricsPanelOpened}
                onclick={toggleLyricsPanel}>
          <Icon icon="material-symbols-light:lyrics-outline-rounded" width="22" />
        </button>
        <span class="w-px h-5.5 mx-2 shrink-0 bg-(--lc-trait) max-md:hidden"></span>
        <PlayerSoundBar />
      </div>
    </div>
    {/if}

    <!-- ─── Pied de carte : le détail (format, décodage, sortie, chemin) est dans le panneau ─── -->
    <div class="flex items-center gap-2 h-8 pl-2.5 pr-2 rounded-b-[18px] text-[11px] text-(--lc-mu) border-t border-(--lc-statut-bd) bg-(--lc-statut)">
      <button
        type="button"
        class="shrink-0 h-6 pl-1.5 pr-2 flex items-center gap-1.5 rounded-md cursor-pointer transition-colors hover:text-(--lc-tx) hover:bg-(--lc-survol)"
        title={$t("decode.open_hint").replace("{key}", toucheDecode)}
        aria-label={$t("decode.open_hint").replace("{key}", toucheDecode)}
        onclick={openDecodePanel}
      >
        <Icon icon="material-symbols-light:info-outline-rounded" width="15" class="shrink-0" />
        <span class="font-medium">{$t("decode.title")}</span>
        <kbd class="h-4.5 px-1.5 flex items-center rounded-[5px] border border-(--lc-trait) bg-(--lc-survol) font-mono text-[9.5px] leading-none">{toucheDecode}</kbd>
      </button>

      <div class="min-w-0 ml-auto flex items-center gap-1.5">
        {#if !isPlaying && !$radioPlayer.station && $player?.trackId}
          <button type="button" class="shrink-0 w-6 h-6 flex items-center justify-center rounded-md cursor-pointer hover:text-red-500 hover:bg-(--lc-survol)"
                  title={$t("player.close_track")} aria-label={$t("player.close_track")} onclick={() => player.clearTrack($player.trackId as string)}>
            <Icon icon="material-symbols-light:close-rounded" width="15" />
          </button>
        {/if}
        <NetworkMenu {pastille} {voyant} cliquable={pastilleCliquable} />
        <StatusBar />
      </div>
    </div>
  </div>
</div>

<LyricsPanel />
