<script lang="ts">
  import { preventNativeContextMenu } from "#lib/helper/tools/nativeContextMenu";
import { t } from "#lib/i18n";
import "../app.css";
import "#lib/icons/preload";
import Player from "#lib/components/player/Player.svelte";
import QueuePanel from "#lib/components/queue/QueuePanel.svelte";
import AmpRemote from "#lib/components/remote/AmpRemote.svelte";
import SearchAutocomplete from "#lib/components/search/SearchAutocomplete.svelte";
import Toast from "#lib/components/ui/toast/Toast.svelte";
import UpdateBanner from "#lib/components/updater/UpdateBanner.svelte";
import SupportPrompt from "#lib/components/support/SupportPrompt.svelte";
import { onMount } from "svelte";
import { get } from "svelte/store";
import { invoke } from "@tauri-apps/api/core";
import { profilSelector } from "#lib/stores/profil/profil.store";
import { syncNeteaseProfileIfDefault } from "#lib/services/profil/neteaseProfileSync";
import { player } from "#lib/stores/player/player.store";
import ProfilSelectorInput from "#lib/components/header/ProfilSelectorInput.svelte"
import ProfilSelectorPopin from "#lib/components/header/ProfilSelectorPopin.svelte";
import Titlebar from "#lib/components/ui/titlebar/Titlebar.svelte";
import Popin from "#lib/components/ui/popin/Popin.svelte";
import { libraryStore } from "#lib/stores/library/library.store";
import { playlistStore } from "#lib/stores/playlist/playlist.store";
import { liked } from "#lib/stores/playlist/like.store";
import { queueState } from "#lib/stores/queue/queueState.store";
import { playerService } from "#lib/services/player/player.service";
import { importProgressStore } from "#lib/stores/library/importProgress.store";
import { settingsStore } from "#lib/stores/settings/settings.store";
import LibraryTabs from "#lib/components/library/common/LibraryTabs.svelte";
import { taskProgressStore } from "#lib/stores/ui/taskProgress.store";
import { artistImageReadyStore } from "#lib/stores/library/artistImageReady.store";
import { refreshDlnaStatus } from "#lib/stores/dlna/dlna.store";
import { initPlaybackPipelineListener } from "#lib/stores/player/playbackPipeline.store";
import { networkPlayerStore } from "#lib/stores/audio/networkPlayer.store";
import { ampRemoteStore } from "#lib/stores/audio/ampRemote.store";
import { initBatchListeners } from "#lib/stores/ui/batch.store";
import { initUnavailableDirsListener } from "#lib/stores/library/unavailableDirs.store";
import BatchPanel from "#lib/components/ui/batch/BatchPanel.svelte";
import { trackNotificationService } from "#lib/services/notification/trackNotification.service";
import { mediaControlsService } from "#lib/services/mediaControls/mediaControls.service";
import { initLaunchCommands } from "#lib/services/player/launchCommands.service";
import { artistCheck } from "#lib/stores/library/artistCheck.store";
import { onDestroy } from "svelte";
import { page } from "$app/state";
import { afterNavigate } from "$app/navigation";
import { rememberPage } from "#lib/stores/ui/settingsReturn.store";
import SelectionBar from "#lib/components/ui/selection/SelectionBar.svelte";
import MiniPlayer from "#lib/components/player/MiniPlayer.svelte";
import MicroPlayer from "#lib/components/player/MicroPlayer.svelte";
import { miniPlayerActive, microPlayerActive, ensureNormalSize, toggleMiniPlayer } from "#lib/stores/ui/miniPlayer.store";
import { resolveShortcuts, eventToBinding, findAction, type ShortcutAction } from "#lib/config/shortcuts";
import { applyAccent } from "#lib/helper/theme/accent";
import WhatsNewButton from "#lib/components/whatsnew/WhatsNewButton.svelte";
import NowPlayingFull from "#lib/components/player/NowPlayingFull.svelte";
import DecodeInfoPanel from "#lib/components/player/DecodeInfoPanel.svelte";
import { nowPlayingOpen, decodePanelOpen, toggleDecodePanel, closeOverlays } from "#lib/stores/ui/nowPlaying.store";
import { showWhatsNewIfDue } from "#lib/actions/whatsNew/WhatsNewAction";
import { radioPlayer } from "#lib/stores/radio/radioPlayer.store";
import { serverStore } from "#lib/stores/mediaServer/mediaServer.store";
import { fade } from "svelte/transition";
import { openExternalLinks } from "#lib/helper/tools/externalLinks";
import { lecture } from "#lib/stores/player/playback.store";
import { listen } from "@tauri-apps/api/event";
import { preventShiftSelection } from "#lib/helper/tools/shiftSelection";
import { volume, loadVolume, applyVolume } from "#lib/stores/player/volume.store";

// Affichage du bouton « nouveautés » dans le header (désactivable dans les réglages).
// Le thème et le minuteur ont rejoint le menu du profil.
let showWhatsNew = $derived($settingsStore.show_whats_new_button !== 'false');
import type { Snippet } from "svelte";

let { children }: { children: Snippet } = $props();

// Sur /settings : mode pleine page — on cache la sidebar app + la barre de
// recherche pour laisser Paramètres prendre toute la largeur. Le Player en
// bas reste visible pour continuer à contrôler la lecture.
let isFullPageRoute = $derived(page.url.pathname.startsWith('/settings'));

const dansLaBibliotheque = $derived(page.url.pathname.startsWith('/library/'));
// Les réglages gèrent eux-mêmes le fondu entre sections : leur navigation reste en place.
// Dans une bibliothèque, son layout reste monté : le fondu des pages se fait dans ce layout.
const cleTransition = $derived(isFullPageRoute ? '/settings' : dansLaBibliotheque ? `/library/${page.params.library_id}` : page.url.pathname);

// L'écran de chargement d'app.html s'efface en fondu une fois le profil prêt.
$effect(() => {
  if (!$profilSelector.initialized) return;
  const ecran = document.getElementById("demarrage");
  if (!ecran) return;
  ecran.classList.add("fini");
  setTimeout(() => ecran.remove(), 250);
});

onMount(openExternalLinks);
onMount(() => void loadVolume());

onMount(preventShiftSelection);
onMount(preventNativeContextMenu);

// Pas de veille automatique tant que la musique joue (réglage) ; l'écran peut s'éteindre.
$effect(() => {
  const joue = $lecture.status === "playing" || ($radioPlayer.station !== null && $radioPlayer.status === "playing");
  const bloquer = joue && $settingsStore.prevent_sleep !== "false";
  invoke("set_sleep_blocked", { bloquer }).catch(() => {});
});

// Mise en veille annoncée (Linux) : pause, pour ne pas laisser la sortie audio ouverte. Au réveil, on reste en pause.
onMount(() => {
  const fin = listen<boolean>("systeme-veille", (e) => {
    if (e.payload && playerService.isPlaying()) playerService.pauseFile();
  });
  return () => { fin.then((f) => f()); };
});

onMount(async () => {
  // Fermée en mode mini, la fenêtre rouvrirait toute petite : plancher et taille d'origine.
  void ensureNormalSize();

  // Sentinelle anti-crash GPU (Linux) : on ne confirme le boot qu'après deux
  // frames réellement peintes. Si le compositing WebKit est cassé (fenêtre
  // blanche), requestAnimationFrame ne fire jamais → la sentinelle reste
  // armée et le prochain lancement basculera en rendu logiciel.
  requestAnimationFrame(() => requestAnimationFrame(() => {
    invoke('notify_ui_ready').catch(() => {});
  }));

  // Les réglages d'abord : ils décident ce que la barre latérale affiche, et
  // l'écran d'attente ne se lève qu'au profil. Chargés après, les raccourcis
  // masqués apparaissaient deux secondes avant de disparaître.
  await settingsStore.init();

  await profilSelector.init();

  // 默认档案（name=Default / 无头像）且网易已登录时，套用其昵称与头像。
  // 网络请求不阻塞启动：服务不可达时保持默认资料，等待下次启动重试。
  void syncNeteaseProfileIfDefault();

  // 网易红心：拉登录 uid + 喜欢列表，再把「我喜欢的音乐」镜像到本地 Liked tracks。
  // 必须在 profile 之后（镜像要 profilId）；失败静默，不影响离线使用。
  {
    const { loadLikedState, syncNeteaseLikedToLocal } = await import("#lib/stores/netease/liked.store");
    await loadLikedState();
    void syncNeteaseLikedToLocal();
  }

  await libraryStore.init();
  await playlistStore.init();
  void liked.refresh();
  // Serveurs : pastille verte ou rouge sur les bibliothèques distantes.
  serverStore.watch();
  await queueState.init();
  playerService.init();
  importProgressStore.init();
  taskProgressStore.init();
  // Artistes multiples : progression, bilan, vérification après un scan si l'option est active.
  void artistCheck.init();
  artistImageReadyStore.init();
  showWhatsNewIfDue();

  // Refresh DLNA status (server may have auto-started in Rust setup)
  refreshDlnaStatus();

  // Subscribe to the backend playback-pipeline event so the player status
  // bar can show "source → output" when a conversion happens.
  initPlaybackPipelineListener();
  // Lecteur réseau mémorisé : retrouvé par le moteur au lancement.
  networkPlayerStore.init();
  // Ampli mémorisé : rejoint par le moteur au lancement si la télécommande est active.
  ampRemoteStore.init();
  initBatchListeners();
  // Dossier introuvable au scan : propose de suivre le partage remonté ailleurs.
  void initUnavailableDirsListener();

  // Notif OS sur changement de morceau (cover + titre + artiste).
  // Skip la 1re émission (restore de la queue au démarrage).
  trackNotificationService.init();

  // SMTC / MPRIS / Now Playing — intégration aux contrôles média OS.
  // sync() lit le réglage `system_media_controls` et active/désactive en
  // conséquence. Appel après settingsStore.init() ci-dessus pour avoir la
  // valeur persistée. Erreurs silencieuses (logged) pour ne pas bloquer
  // le démarrage si l'OS refuse (Linux sans D-Bus, etc.).
  mediaControlsService.sync().catch((e) => console.warn('[smtc] sync init failed:', e));

  // WASAPI exclusive — pousser la valeur persistée vers l'atomic global Rust
  // dès le boot pour que le 1er morceau lu utilise déjà la bonne sortie.
  try {
    const wasapiOn = settingsStore.get('wasapi_exclusive') === 'true';
    await invoke('set_wasapi_exclusive_preference', { enabled: wasapiOn });
    const dopOn = settingsStore.get('dsd_dop') === 'true';
    await invoke('set_dop_preference', { enabled: dopOn });
  } catch (e) {
    console.warn('[settings] WASAPI/DoP preference init failed:', e);
  }

  // Le `playback-preparing` event est désormais écouté par taskProgressStore
  // (déjà init plus haut), pas besoin d'un listener dédié.

  // `GrassMusic /play`, ou lecture au démarrage : après les préférences de sortie, pour partir sur la bonne.
  initLaunchCommands().catch((e) => console.warn('[startup] commandes de lancement :', e));

  // Scan automatique au démarrage si activé
  if (settingsStore.get('scan_on_startup') === 'true') {
    const lib = get(libraryStore).librarySelected;
    if (lib?.id) {
      invoke('rescan_library', { libraryId: lib.id }).catch(e =>
        console.warn('[startup] Scan auto échoué:', e)
      );
    }
  }

  // Auto-update : vérifie en silence 5s après le démarrage (anti cold-start
  // slow). Si une update est dispo, le store updaterState passe en
  // "available" et UpdateBanner s'affiche en bas à droite.
  const { initUpdaterAutoCheck } = await import('#lib/services/updater/updater.service');
  initUpdaterAutoCheck(5000);
});

onDestroy(() => {
  playerService.destroy();
  importProgressStore.destroy();
  taskProgressStore.destroy();
  trackNotificationService.destroy();
  mediaControlsService.disable().catch(() => {});
});

// Raccourcis clavier globaux
// Page à retrouver en sortant des réglages.
afterNavigate(({ to }) => { if (to) rememberPage(to.url); });

// Couleur d'accent choisie dans Apparence (vide = vert d'origine).
$effect(() => applyAccent($settingsStore.accent_color));

// Touches choisies dans les réglages, sinon celles par défaut.
const shortcuts = $derived(resolveShortcuts($settingsStore.shortcuts));

const shortcutHandlers: Record<ShortcutAction, () => void> = {
  playPause: () => playerService.handleTogglePlay(),
  seekForward: () => playerService.seekTo((get(player).jsPosition ?? 0) + 10),
  seekBackward: () => playerService.seekTo(Math.max(0, (get(player).jsPosition ?? 0) - 10)),
  next: () => playerService.nextTrack(),
  previous: () => playerService.prevTrack(),
  volumeUp: () => applyVolume(get(volume) + 5),
  volumeDown: () => applyVolume(get(volume) - 5),
  mute: () => { invoke('mute').then(loadVolume); },
  search: () => (document.querySelector('input[type="search"]') as HTMLInputElement | null)?.focus(),
  toggleMini: () => { void toggleMiniPlayer(); },
  showPipeline: () => { if (!get(miniPlayerActive)) toggleDecodePanel(); },
};

function handleKeydown(e: KeyboardEvent) {
  // Échap ferme les calques (grand lecteur, détail du décodage).
  if (e.key === "Escape" && (get(nowPlayingOpen) || get(decodePanelOpen))) {
    e.preventDefault();
    closeOverlays();
    return;
  }
  // Ignorer si on est dans un champ, ou sur une glissière qui gère ses flèches
  const target = e.target as HTMLElement;
  const tag = target?.tagName;
  if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || target?.getAttribute?.('role') === 'slider') return;

  const binding = eventToBinding(e);
  const action = binding ? findAction(shortcuts, binding) : undefined;
  if (!action) return;
  e.preventDefault();
  shortcutHandlers[action]();
}
</script>

<svelte:window onkeydown={handleKeydown} />


{#if !$profilSelector.initialized}
  <!-- L'écran de chargement d'app.html reste affiché. -->
{:else if $miniPlayerActive}
  <!-- Mode mini-player : la fenêtre est réduite et always-on-top ; le micro n'en garde que la pochette -->
  {#if $microPlayerActive}<MicroPlayer />{:else}<MiniPlayer />{/if}
{:else}
<main class="w-screen h-screen flex flex-col bg-(--c-fond) dark:bg-zinc-950 text-gray-900 dark:text-gray-100 overflow-hidden">
  <!-- Barre unique : la barre de titre porte la navigation, la recherche et les
       actions. Les pages plein écran (réglages) n'en gardent que la marque. -->
  <Titlebar>
    {#snippet nav()}
      {#if !isFullPageRoute}
        <LibraryTabs libraryId={($libraryStore.librarySelected?.id as number | undefined) ?? null} />
      {/if}
    {/snippet}
    {#snippet search()}
      {#if !isFullPageRoute}<SearchAutocomplete />{/if}
    {/snippet}
    {#snippet actions()}
      {#if !isFullPageRoute}
        {#if showWhatsNew}<WhatsNewButton />{/if}
        <ProfilSelectorInput />
      {/if}
    {/snippet}
  </Titlebar>
  <div class="flex grow overflow-hidden relative">

    <!-- ═══ CONTENU PRINCIPAL ═══ -->
    <div class="grow overflow-hidden flex flex-col min-w-0">

      <!-- Contenu scrollable avec transition -->
      <div class="flex-1 overflow-hidden">
        {#key cleTransition}
          <div class="h-full" in:fade={{ duration: 120, delay: 60 }}>
            {@render children()}
          </div>
        {/key}
      </div>
    </div>
  </div>

  <Player />
  <AmpRemote />
  <QueuePanel />
  <SelectionBar />
  <Toast />
  <UpdateBanner />
  <SupportPrompt />
  <Popin />
  <!-- Panneau flottant : un lot peut durer des minutes, l'application doit
       rester utilisable pendant ce temps. -->
  <BatchPanel />
  <ProfilSelectorPopin />

  <!-- Calques du lecteur : grand lecteur (mini barre dépliée) et détail du décodage. -->
  {#if $nowPlayingOpen}<NowPlayingFull />{/if}
  {#if $decodePanelOpen}<DecodeInfoPanel />{/if}
</main>
{/if}
