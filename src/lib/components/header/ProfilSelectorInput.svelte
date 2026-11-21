<script lang="ts">
  import { avatarSrc } from "#lib/helper/tools/avatarSrc";
  import { profilSelector } from "#lib/stores/profil/profil.store";
  import { profilPopinStore } from "#lib/stores/profil/profilPopin.store";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { goto } from "$app/navigation";
  import Icon from "@iconify/svelte";
  import { scale, slide } from "svelte/transition";
  import { t } from "#lib/i18n";
  import { settingsStore } from "#lib/stores/settings/settings.store";
  import { sleepTimer, formatSleepRemaining } from "#lib/stores/player/sleepTimer.store";

  let isOpen = $state(false);
  let menuEl: HTMLElement | null = $state(null);

  const profil = $derived($profilSelector.profilSelected);
  const profilColor = $derived(profil?.color ?? '#22c55e');
  // Fond du panneau : image du profil Netease (sync vers settings), vide = pas de fond.
  const panelBackground = $derived(avatarSrc($settingsStore.netease_background_url));

  // Ces deux réglages cassaient l'affichage des boutons dans la barre ; ils
  // pilotent maintenant la présence des mêmes entrées dans ce menu.
  let showThemeEntry = $derived($settingsStore.show_theme_toggle !== 'false');
  let showTimerEntry = $derived($settingsStore.show_sleep_timer !== 'false');

  // ─── Thème (ex-bouton de la barre) ───
  let isDarkTheme = $state(document.documentElement.classList.contains("dark"));
  $effect(() => {
    const root = document.documentElement;
    const obs = new MutationObserver(() => (isDarkTheme = root.classList.contains("dark")));
    obs.observe(root, { attributes: true, attributeFilter: ["class"] });
    return () => obs.disconnect();
  });
  function toggleTheme() {
    settingsStore.set("theme", isDarkTheme ? "light" : "dark");
  }

  // ─── Minuteur de veille (ex-bouton de la barre) ───
  let timerOpen = $state(false);
  let customMin = $state(20);
  const timerActive = $derived($sleepTimer.mode !== "off");
  const endOfTrackActive = $derived($sleepTimer.mode === "end-of-track");
  const durees = [15, 30, 45, 60];
  function pickDuration(min: number) { sleepTimer.startDuration(min); }
  function pickEndOfTrack() { sleepTimer.startEndOfTrack(); }
  function pickCustom() {
    const m = Math.max(1, Math.min(600, Math.round(customMin)));
    sleepTimer.startDuration(m);
  }
  const libelleTimer = $derived(
    !timerActive ? $t("sleep.title")
      : $sleepTimer.mode === "duration"
        ? $t("sleep.remaining").replace("{time}", formatSleepRemaining($sleepTimer.remaining))
        : $t("sleep.until_end")
  );

  function toggleMenu() {
    isOpen = !isOpen;
  }

  function openProfileSwitch() {
    isOpen = false;
    profilPopinStore.open();
  }

  function openSettings() {
    isOpen = false;
    goto('/settings');
  }

  function openAbout() {
    isOpen = false;
    goto('/settings/about');
  }

  function openFeedback() {
    isOpen = false;
    goto('/feedback');
  }

  async function quitApp() {
    isOpen = false;
    const appWindow = getCurrentWindow();
    await appWindow.close();
  }

  // Fermer au clic extérieur
  $effect(() => {
    if (!isOpen) return;

    function handleClickOutside(e: MouseEvent) {
      if (menuEl && !menuEl.contains(e.target as Node)) {
        isOpen = false;
      }
    }

    const timer = setTimeout(() => {
      document.addEventListener('click', handleClickOutside);
    }, 50);

    return () => {
      clearTimeout(timer);
      document.removeEventListener('click', handleClickOutside);
    };
  });
</script>

<div class="relative" bind:this={menuEl}>
  <!-- Bouton profil -->
  <button
    type="button"
    class="group flex items-center gap-2 rounded-full border py-1 pl-1 pr-2.5
           transition backdrop-blur-md cursor-pointer
           bg-white border-(--c-bord) hover:border-(--c-bord2)
           dark:bg-neutral-900/60 dark:border-white/10 dark:hover:bg-neutral-900/75 dark:hover:border-white/20"
    aria-label={$t("profil.menu_aria")}
    onclick={toggleMenu}
  >
    <!-- Avatar -->
    <span class="relative grid place-items-center w-7.5 h-7.5 rounded-full overflow-hidden text-[11px] font-bold text-white"
          style={profil?.avatar ? "" : `background: ${profilColor};`}>
      {#if profil?.avatar}
        <img src={avatarSrc(profil.avatar)} alt={$t("profil.avatar_alt")} class="w-full h-full object-cover" draggable="false" />
      {:else}
        {profil?.name?.charAt(0)?.toUpperCase() ?? "?"}
      {/if}
    </span>

    <!-- Nom -->
    <span class="hidden lg:block text-sm font-medium text-neutral-900 dark:text-neutral-100 max-w-24 truncate">
      {profil?.name ?? $t("profil.fallback_name")}
    </span>

    <!-- Chevron -->
    <svg class="w-3.5 h-3.5 text-neutral-400 transition-transform duration-200 {isOpen ? 'rotate-180' : ''}"
         viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">
      <path d="m6 9 6 6 6-6"/>
    </svg>
  </button>

  <!-- Dropdown menu -->
  {#if isOpen}
    <div
      class="absolute top-full right-0 mt-2 z-50 w-56"
      transition:scale={{ duration: 120, start: 0.97 }}
    >
      <div class="relative isolate rounded-xl border overflow-hidden
                  bg-white/98 dark:bg-neutral-900/98 backdrop-blur-xl
                  border-neutral-200/60 dark:border-white/8
                  shadow-xl shadow-black/10 dark:shadow-black/40">

        {#if panelBackground}
          <!-- Fond du profil Netease : image plein panneau + voile pour garder le texte lisible. -->
          <img src={panelBackground} alt="" aria-hidden="true" draggable="false"
               class="absolute inset-0 -z-10 h-full w-full object-cover object-center opacity-55 dark:opacity-45 pointer-events-none" />
          <div class="absolute inset-0 -z-10 pointer-events-none
                      bg-[linear-gradient(to_bottom,rgba(255,255,255,0.35)_0%,rgba(255,255,255,0.88)_45%,rgba(255,255,255,0.97)_100%)]
                      dark:bg-[linear-gradient(to_bottom,rgba(23,23,23,0.25)_0%,rgba(23,23,23,0.78)_45%,rgba(23,23,23,0.96)_100%)]"></div>
        {/if}

        <!-- Header profil -->
        <div class="px-4 py-3 border-b border-neutral-200/60 dark:border-white/6">
          <div class="flex items-center gap-2.5">
            <div class="w-8 h-8 rounded-full shrink-0 flex items-center justify-center text-[11px] font-bold text-white overflow-hidden"
                 style={profil?.avatar ? "" : `background: ${profilColor};`}>
              {#if profil?.avatar}
                <img src={avatarSrc(profil.avatar)} alt={$t("profil.avatar_alt")} class="w-full h-full object-cover" draggable="false" />
              {:else}
                {profil?.name?.charAt(0)?.toUpperCase() ?? "?"}
              {/if}
            </div>
            <div class="min-w-0">
              <p class="text-[13px] font-medium text-neutral-800 dark:text-neutral-200 truncate">
                {profil?.name ?? $t("profil.fallback_name")}
              </p>
              <p class="text-[10px] text-neutral-400 dark:text-neutral-500">
                {profil?.role === "admin" ? $t('profil.admin') : $t('profil.user')}
              </p>
            </div>
          </div>
        </div>

        <!-- Items -->
        <div class="py-1 px-1">
          <button
            class="w-full flex items-center gap-2.5 px-3 py-2 rounded-lg text-left cursor-pointer
                   text-[13px] text-neutral-700 dark:text-neutral-300
                   hover:bg-neutral-100/80 dark:hover:bg-white/5
                   transition-colors duration-100"
            onclick={openProfileSwitch}
          >
            <Icon icon="lucide:users" width="15" class="text-neutral-400 dark:text-neutral-500" />
            {$t('menu.change_profil')}
          </button>

          <!-- Thème : bascule directe (ex-interrupteur de la barre). -->
          {#if showThemeEntry}
            <button
              class="w-full flex items-center gap-2.5 px-3 py-2 rounded-lg text-left cursor-pointer
                     text-[13px] text-neutral-700 dark:text-neutral-300
                     hover:bg-neutral-100/80 dark:hover:bg-white/5
                     transition-colors duration-100"
              onclick={toggleTheme}
              aria-label={$t("settings.theme")}
            >
              <Icon icon={isDarkTheme ? "tabler:moon" : "tabler:sun"} width="15"
                    class={isDarkTheme ? "text-indigo-400" : "text-amber-500"} />
              <span class="flex-1">{$t("settings.theme")}</span>
              <span class="text-[11px] text-neutral-400 dark:text-neutral-500">
                {isDarkTheme ? $t("settings.theme_dark") : $t("settings.theme_light")}
              </span>
            </button>
          {/if}

          {#if showTimerEntry}
                      <!-- Minuteur de veille : panneau repliable (ex-bouton de la barre). -->
                      <button
                        class="w-full flex items-center gap-2.5 px-3 py-2 rounded-lg text-left cursor-pointer
                               text-[13px] text-neutral-700 dark:text-neutral-300
                               hover:bg-neutral-100/80 dark:hover:bg-white/5
                               transition-colors duration-100"
                        onclick={() => (timerOpen = !timerOpen)}
                        aria-expanded={timerOpen}
                      >
                        <Icon icon="tabler:alarm-snooze" width="15"
                              class={timerActive ? "text-emerald-500" : "text-neutral-400 dark:text-neutral-500"} />
                        <span class="flex-1">{$t("sleep.title")}</span>
                        {#if timerActive}
                          <span class="text-[11px] font-semibold tabular-nums text-emerald-600 dark:text-emerald-400">{libelleTimer}</span>
                        {/if}
                        <Icon icon="material-symbols:keyboard-arrow-down-rounded" width="14"
                              class="text-neutral-400 transition-transform {timerOpen ? 'rotate-180' : ''}" />
                      </button>

                      {#if timerOpen}
                        <div transition:slide={{ duration: 140 }} class="px-2 pb-1.5">
                          <div class="grid grid-cols-4 gap-1">
                            {#each durees as d}
                              {@const sel = $sleepTimer.mode === "duration" && Math.round(($sleepTimer.remaining ?? 0) / 60) === d}
                              <button
                                class="px-1 py-1.5 rounded-lg text-[12px] font-medium cursor-pointer border transition-colors
                                       {sel
                                         ? 'bg-emerald-500/12 border-emerald-500/30 text-emerald-600 dark:text-emerald-400'
                                         : 'bg-neutral-50 dark:bg-white/3 border-neutral-200/60 dark:border-white/6 text-neutral-700 dark:text-neutral-300 hover:border-emerald-500/25'}"
                                onclick={() => pickDuration(d)}
                              >{d}m</button>
                            {/each}
                          </div>
                          <button
                            class="mt-1 w-full flex items-center gap-2 px-2 py-1.5 rounded-lg text-[12px] cursor-pointer border transition-colors
                                   {endOfTrackActive
                                     ? 'bg-emerald-500/12 border-emerald-500/30 text-emerald-600 dark:text-emerald-400'
                                     : 'bg-neutral-50 dark:bg-white/3 border-neutral-200/60 dark:border-white/6 text-neutral-700 dark:text-neutral-300 hover:border-emerald-500/25'}"
                            onclick={pickEndOfTrack}
                          >
                            <Icon icon="lucide:flag" width="13" />{$t("sleep.end_of_track")}
                            {#if endOfTrackActive}<Icon icon="lucide:check" width="14" class="ml-auto text-emerald-500" />{/if}
                          </button>
                          <div class="mt-1 flex items-center gap-1.5 px-2 py-1 rounded-lg bg-neutral-50 dark:bg-white/3 border border-neutral-200/60 dark:border-white/6">
                            <input type="number" min="1" max="600" bind:value={customMin}
                                   class="w-12 bg-transparent text-[12px] tabular-nums text-neutral-800 dark:text-neutral-200 focus:outline-none"
                                   aria-label={$t("sleep.custom")} />
                            <span class="text-[11px] text-neutral-400">min</span>
                            <button class="ml-auto px-2 py-0.5 rounded-md text-[11px] font-semibold cursor-pointer bg-emerald-500 text-white hover:bg-emerald-600 transition-colors"
                                    onclick={pickCustom}>{$t("sleep.set")}</button>
                          </div>
                          {#if timerActive}
                            <button class="mt-1 w-full flex items-center justify-center gap-1 px-2 py-1.5 rounded-lg text-[12px] cursor-pointer text-red-500 hover:bg-red-500/10 transition-colors"
                                    onclick={() => sleepTimer.cancel()}>
                              <Icon icon="lucide:x" width="13" />{$t("sleep.cancel")}
                            </button>
                          {/if}
                        </div>
                      {/if}
          {/if}

          <button
            class="w-full flex items-center gap-2.5 px-3 py-2 rounded-lg text-left cursor-pointer
                   text-[13px] text-neutral-700 dark:text-neutral-300
                   hover:bg-neutral-100/80 dark:hover:bg-white/5
                   transition-colors duration-100"
            onclick={() => { isOpen = false; goto('/stats'); }}
          >
            <Icon icon="lucide:bar-chart-3" width="15" class="text-neutral-400 dark:text-neutral-500" />
            {$t('stats.title')}
          </button>

          <button
            class="w-full flex items-center gap-2.5 px-3 py-2 rounded-lg text-left cursor-pointer
                   text-[13px] text-neutral-700 dark:text-neutral-300
                   hover:bg-neutral-100/80 dark:hover:bg-white/5
                   transition-colors duration-100"
            onclick={openSettings}
          >
            <Icon icon="lucide:settings" width="15" class="text-neutral-400 dark:text-neutral-500" />
            {$t('menu.settings')}
          </button>

          <button
            class="w-full flex items-center gap-2.5 px-3 py-2 rounded-lg text-left cursor-pointer
                   text-[13px] text-neutral-700 dark:text-neutral-300
                   hover:bg-neutral-100/80 dark:hover:bg-white/5
                   transition-colors duration-100"
            onclick={openFeedback}
          >
            <Icon icon="lucide:message-circle" width="15" class="text-neutral-400 dark:text-neutral-500" />
            {$t('menu.feedback')}
          </button>

          <button
            class="w-full flex items-center gap-2.5 px-3 py-2 rounded-lg text-left cursor-pointer
                   text-[13px] text-neutral-700 dark:text-neutral-300
                   hover:bg-neutral-100/80 dark:hover:bg-white/5
                   transition-colors duration-100"
            onclick={openAbout}
          >
            <Icon icon="lucide:info" width="15" class="text-neutral-400 dark:text-neutral-500" />
            {$t('menu.about')}
          </button>
        </div>

        <!-- Séparateur -->
        <div class="h-px mx-3 bg-neutral-200/60 dark:bg-white/6"></div>

        <!-- Quitter -->
        <div class="py-1 px-1">
          <button
            class="w-full flex items-center gap-2.5 px-3 py-2 rounded-lg text-left cursor-pointer
                   text-[13px] text-red-500/70 dark:text-red-400/70
                   hover:bg-red-500/8 dark:hover:bg-red-500/10
                   hover:text-red-500 dark:hover:text-red-400
                   transition-colors duration-100"
            onclick={quitApp}
          >
            <Icon icon="lucide:log-out" width="15" />
            {$t('menu.quit')}
          </button>
        </div>
      </div>
    </div>
  {/if}
</div>
