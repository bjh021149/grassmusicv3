<script lang="ts">
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { goto } from "$app/navigation";
  import Icon from "@iconify/svelte";
  import { settingsStore } from "#lib/stores/settings/settings.store";
  import { toggleMiniPlayer } from "#lib/stores/ui/miniPlayer.store";
  import { t } from "#lib/i18n";
  import { detectOS } from "#lib/helper/tools/osDetection";
  import LogoGrassMusic from "#lib/components/ui/logo/LogoGrassMusic.svelte";
  import type { Snippet } from "svelte";

  /**
   * 单行顶栏：logo + 分区导航（左）｜搜索（严格居中）｜动作 + 窗口控制（右）。
   * 三列 grid 让中列无论左右内容多宽都落在窗口正中。
   */
  let {
    nav,
    search,
    actions,
  }: { nav?: Snippet; search?: Snippet; actions?: Snippet } = $props();

  const appWindow = getCurrentWindow();

  let isMaximized = $state(false);
  let isFullscreen = $state(false);
  let osDetected = detectOS();

  let minimizeToTray = $derived($settingsStore.minimize_to_tray === 'true');

  // Style résolu : 'auto' → en fonction de l'OS, sinon valeur explicite
  let effectiveStyle = $derived.by<'macos' | 'windows' | 'linux'>(() => {
    const setting = $settingsStore.window_controls_style;
    if (setting === 'macos' || setting === 'windows' || setting === 'linux') return setting;
    if (osDetected === 'macos') return 'macos';
    if (osDetected === 'linux') return 'linux';
    return 'windows';
  });

  let effectivePosition = $derived<'right' | 'left'>(
    $settingsStore.window_controls_position === 'left' ? 'left' : 'right'
  );

  $effect(() => {
    const syncState = () => {
      appWindow.isMaximized().then((v) => { isMaximized = v; }).catch(() => {});
      appWindow.isFullscreen().then((v) => { isFullscreen = v; }).catch(() => {});
    };
    syncState();
    let arreter: (() => void) | null = null;
    let fini = false;
    appWindow.onResized(syncState).then((u) => { if (fini) u(); else arreter = u; }).catch(() => {});
    return () => { fini = true; arreter?.(); };
  });

  function minimize() { appWindow.minimize(); }
  function toggleMaximize() { appWindow.toggleMaximize(); }

  function handleGreenButton(e: MouseEvent) {
    if (osDetected !== 'macos' || e.altKey) toggleMaximize();
    else appWindow.isFullscreen().then((v) => appWindow.setFullscreen(!v)).catch(() => {});
  }

  function handleDoubleClick(e: MouseEvent) {
    if ((e.target as HTMLElement).hasAttribute('data-tauri-drag-region')) toggleMaximize();
  }
  function close() {
    if (minimizeToTray) appWindow.hide();
    else appWindow.close();
  }
</script>

{#snippet separateur()}
  <span class="w-px h-6 shrink-0 bg-(--c-bord) dark:bg-white/10"></span>
{/snippet}

{#snippet trafficLight(fill: string, border: string, glyph: string, label: string, action: (e: MouseEvent) => void, kind: "close" | "minimize" | "fullscreen" | "exit_fullscreen")}
  <button
    type="button"
    class="w-3 h-3 rounded-full flex items-center justify-center cursor-pointer"
    style="background: {fill}; box-shadow: inset 0 0 0 0.5px {border}"
    onclick={action}
    aria-label={label}
    title={label}
  >
    <svg viewBox="0 0 12 12" class="w-3 h-3" style="color: {glyph}" aria-hidden="true">
      {#if kind === "close"}
        <path d="M3.8 3.8l4.4 4.4M8.2 3.8l-4.4 4.4" stroke="currentColor" stroke-width="1.1" stroke-linecap="round" />
      {:else if kind === "minimize"}
        <path d="M3 6h6" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" />
      {:else if kind === "fullscreen"}
        <path d="M3 3h3.6L3 6.6zM9 9H5.4L9 5.4z" fill="currentColor" />
      {:else}
        <path d="M5.5 2.8v2.7H2.8zM6.5 9.2V6.5h2.7z" fill="currentColor" />
      {/if}
    </svg>
  </button>
{/snippet}

{#snippet miniPlayerButton(style: 'macos' | 'windows' | 'linux')}
  <button
    class="cursor-pointer transition-colors
           {style === 'windows'
             ? 'flex items-center justify-center w-11 h-full text-neutral-500 dark:text-neutral-400 hover:bg-neutral-200/60 dark:hover:bg-white/8 hover:text-neutral-700 dark:hover:text-neutral-200'
             : style === 'linux'
               ? 'flex items-center justify-center w-6 h-6 rounded-full bg-neutral-200 dark:bg-white/10 text-neutral-700 dark:text-neutral-300 hover:bg-neutral-300 dark:hover:bg-white/20'
               : 'flex items-center justify-center w-5 h-5 text-neutral-400 dark:text-neutral-500 hover:text-neutral-700 dark:hover:text-neutral-200'}"
    onclick={() => toggleMiniPlayer()}
    aria-label={$t('mini.enter')}
    title={$t('mini.enter')}
  >
    <Icon icon="lucide:picture-in-picture-2" width={style === 'linux' ? 11 : 13} height={style === 'linux' ? 11 : 13} />
  </button>
{/snippet}

{#snippet windowControls()}
  {#if effectiveStyle === 'macos'}
    <div class="flex items-center gap-2 h-full">
      {@render miniPlayerButton('macos')}
      <div class="flex items-center gap-2">
        {@render trafficLight("#ff5f57", "#e0443e", "#4d0000", $t("common.close"), close, "close")}
        {@render trafficLight("#febc2e", "#dea123", "#985700", $t("window.minimize"), minimize, "minimize")}
        {@render trafficLight("#28c840", "#1aab29", "#006500",
          osDetected !== 'macos' ? $t("window.maximize") : isFullscreen ? $t("window.exit_fullscreen") : $t("window.fullscreen"),
          handleGreenButton, isFullscreen ? "exit_fullscreen" : "fullscreen")}
      </div>
    </div>
  {:else if effectiveStyle === 'linux'}
    <div class="flex items-center gap-1.5 h-full">
      {@render miniPlayerButton('linux')}
      <button
        class="flex items-center justify-center w-6 h-6 rounded-full cursor-pointer
               bg-neutral-200 dark:bg-white/10 text-neutral-700 dark:text-neutral-300
               hover:bg-neutral-300 dark:hover:bg-white/20 transition-colors"
        onclick={minimize} aria-label={$t("window.minimize")}
      >
        <svg viewBox="0 0 12 12" width="9" height="9" fill="currentColor"><rect x="2" y="5.5" width="8" height="1" /></svg>
      </button>
      <button
        class="flex items-center justify-center w-6 h-6 rounded-full cursor-pointer
               bg-neutral-200 dark:bg-white/10 text-neutral-700 dark:text-neutral-300
               hover:bg-neutral-300 dark:hover:bg-white/20 transition-colors"
        onclick={toggleMaximize} aria-label={$t("window.maximize")}
      >
        {#if isMaximized}
          <svg viewBox="0 0 12 12" width="9" height="9" fill="none" stroke="currentColor" stroke-width="1.2">
            <rect x="2.5" y="3.5" width="6" height="6" /><path d="M4 3.5V2.5h6V8.5H8.5" />
          </svg>
        {:else}
          <svg viewBox="0 0 12 12" width="9" height="9" fill="none" stroke="currentColor" stroke-width="1.2">
            <rect x="2.5" y="2.5" width="7" height="7" />
          </svg>
        {/if}
      </button>
      <button
        class="flex items-center justify-center w-6 h-6 rounded-full cursor-pointer
               bg-neutral-200 dark:bg-white/10 text-[#5e625d] dark:text-neutral-300
               hover:bg-red-500 hover:text-white transition-colors"
        onclick={close} aria-label={$t("common.close")}
      >
        <svg viewBox="0 0 12 12" width="9" height="9" fill="none" stroke="currentColor" stroke-width="1.2">
          <path d="M2.5 2.5l7 7M9.5 2.5l-7 7" />
        </svg>
      </button>
    </div>
  {:else}
    <div class="flex items-center h-full">
      {@render miniPlayerButton('windows')}
      <button
        class="flex items-center justify-center w-11 h-full cursor-pointer text-[#5e625d] dark:text-neutral-300
               hover:bg-[#e5e1d8] dark:hover:bg-white/8 transition-colors"
        onclick={minimize} aria-label={$t("window.minimize")}
      >
        <svg viewBox="0 0 12 12" width="12" height="12" fill="currentColor"><rect x="2" y="5.5" width="8" height="1" /></svg>
      </button>
      <button
        class="flex items-center justify-center w-11 h-full cursor-pointer text-[#5e625d] dark:text-neutral-300
               hover:bg-[#e5e1d8] dark:hover:bg-white/8 transition-colors"
        onclick={toggleMaximize} aria-label={$t("window.maximize")}
      >
        {#if isMaximized}
          <svg viewBox="0 0 12 12" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1">
            <rect x="2.5" y="3.5" width="6" height="6" /><path d="M4 3.5V2.5h6V8.5H8.5" />
          </svg>
        {:else}
          <svg viewBox="0 0 12 12" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1">
            <rect x="2.5" y="2.5" width="7" height="7" />
          </svg>
        {/if}
      </button>
      <button
        class="flex items-center justify-center w-11 h-full cursor-pointer text-[#5e625d] dark:text-neutral-300
               hover:bg-red-500 hover:text-white transition-colors"
        onclick={close} aria-label={$t("common.close")}
      >
        <svg viewBox="0 0 12 12" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.1">
          <path d="M2.5 2.5l7 7M9.5 2.5l-7 7" />
        </svg>
      </button>
    </div>
  {/if}
{/snippet}

<div
  data-tauri-drag-region
  role="toolbar"
  tabindex="-1"
  class="relative z-30 grid grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)] items-center h-15 select-none shrink-0
         bg-(--c-barre) dark:bg-zinc-950/50 backdrop-blur-md
         border-b border-(--c-bord) dark:border-white/6"
  ondblclick={handleDoubleClick}
>
  <!-- 左列：窗口控制（可选靠左）+ 品牌 + 分区导航 -->
  <div data-tauri-drag-region class="flex items-center gap-2 min-w-0 h-full pl-4">
    {#if effectivePosition === 'left'}
      {@render windowControls()}
      {@render separateur()}
    {/if}
    <button
      type="button"
      class="flex items-center shrink-0 cursor-pointer rounded-md transition-opacity hover:opacity-75 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-(--lc-acc)"
      onclick={() => goto("/")}
      aria-label={$t("nav.home")}
      title={$t("nav.home")}
    >
      <LogoGrassMusic width={140} />
    </button>
    {#if nav}
      {@render separateur()}
      <div class="min-w-0 overflow-x-auto scrollbar-none">{@render nav()}</div>
    {/if}
  </div>

  <!-- 中列：搜索，严格居中 -->
  {#if search}
    <div class="w-[clamp(200px,26vw,400px)] px-2">{@render search()}</div>
  {:else}
    <div></div>
  {/if}

  <!-- 右列：动作 + 窗口控制（可选靠右） -->
  <div data-tauri-drag-region class="flex items-center justify-end gap-2 min-w-0 h-full pr-1">
    {#if actions}{@render actions()}{/if}
    {#if effectivePosition === 'right'}
      {@render separateur()}
      {@render windowControls()}
    {/if}
  </div>
</div>
