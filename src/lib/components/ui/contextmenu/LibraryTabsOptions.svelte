<script lang="ts">
  import Icon from "@iconify/svelte";
  import { t } from "#lib/i18n";
  import { settingsStore } from "#lib/stores/settings/settings.store";
  import { ONGLETS, ORDRE_ONGLETS, readTabs, type LibraryTabKey } from "#lib/config/libraryTabs";

  // 侧栏移除后，分区导航固定在顶部；这里只剩「显示哪些标签」。
  const retenus = $derived(readTabs($settingsStore.library_tabs));

  /** Conserve l'ordre d'origine, et refuse de tout décocher. */
  function toggleTab(cle: LibraryTabKey) {
    const suivant = retenus.includes(cle)
      ? retenus.filter((c) => c !== cle)
      : ORDRE_ONGLETS.filter((c) => c === cle || retenus.includes(c));
    if (suivant.length === 0) return;
    settingsStore.set('library_tabs', JSON.stringify(suivant));
  }

  const titre = "px-2.5 pt-1.5 pb-2 text-[10px] font-semibold uppercase tracking-widest text-neutral-400 dark:text-neutral-500";
  const ligne = "w-full flex items-center gap-2.5 px-2 py-1.5 rounded-xl cursor-pointer text-left transition-colors hover:bg-neutral-100 dark:hover:bg-white/5";
</script>

<p class={titre}>{$t('settings.library_tabs_shown')}</p>

{#each ONGLETS as onglet (onglet.key)}
  {@const affiche = retenus.includes(onglet.key)}
  {@const dernier = affiche && retenus.length === 1}
  <button
    class="{ligne} {dernier ? 'cursor-not-allowed' : ''}"
    disabled={dernier}
    onclick={() => toggleTab(onglet.key)}
    title={dernier ? $t('settings.library_tabs_last') : ''}
  >
    <span class="w-7 h-7 rounded-lg shrink-0 flex items-center justify-center border
                 bg-neutral-100 dark:bg-white/5 border-neutral-200/80 dark:border-white/8
                 transition-opacity {affiche ? '' : 'opacity-40'}">
      <Icon icon={onglet.icon} width="13"
            class={affiche ? 'text-neutral-600 dark:text-neutral-300' : 'text-neutral-400'} />
    </span>

    <span class="flex-1 min-w-0 text-[13px] truncate
                 {affiche
                   ? 'text-neutral-800 dark:text-neutral-100'
                   : 'text-neutral-400 dark:text-neutral-500'}">
      {$t(onglet.labelKey)}
    </span>

    <span class="w-8 h-4.5 rounded-full shrink-0 relative transition-colors
                 {affiche ? 'bg-emerald-500' : 'bg-neutral-300 dark:bg-neutral-700'}
                 {dernier ? 'opacity-50' : ''}">
      <span class="absolute top-0.5 left-0.5 w-3.5 h-3.5 rounded-full bg-white shadow-sm
                   transition-transform {affiche ? 'translate-x-3.5' : ''}"></span>
    </span>
  </button>
{/each}
