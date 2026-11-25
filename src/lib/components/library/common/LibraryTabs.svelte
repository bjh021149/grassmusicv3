<script lang="ts">
import { goto } from "$app/navigation";
import { page } from "$app/state";
import Icon from "@iconify/svelte";
import { t } from "#lib/i18n";
import { settingsStore } from "#lib/stores/settings/settings.store";
import { sidebarStore } from "#lib/stores/ui/sidebar.store";
import { libraryStore } from "#lib/stores/library/library.store";
import {
  tabLink,
  readTabs,
  rememberTab,
  ongletBarre,
  resolveTabs,
  type LibraryTabKey,
} from "#lib/config/libraryTabs";

// Accueil puis les sections cochées ; sans bibliothèque, Playlists seule (elle n'en dépend pas).
let { libraryId }: { libraryId: number | null } = $props();

const currentLibrary = $derived($libraryStore.librarySelected ?? $libraryStore.libraries[0] ?? null);

// `courant` = 入口格（五个视角都归到「音乐库」），不是路由区块。
const courant = $derived(ongletBarre(page.url.pathname));
  // 歌单入口固定在最前：它不属于「某个音乐库」，是所有来源的歌单合集
  // （本地 / OpenList / 网易云只是来源不同），所以不做成可勾选的库内标签。
  const surPlaylists = $derived(
    page.url.pathname === "/playlists" ||
    page.url.pathname.startsWith("/playlist/") ||
    page.url.pathname.startsWith("/online/playlists")
  );
  // 侧栏移除后，在线音源 / 播客 / 电台这三个独立分区改由顶部标签承载。
  // 播客、电台沿用各自开关（默认关闭时不占位）；在线音源始终可达。
  const podcastsActifs = $derived($settingsStore.podcasts === "true");
  const radiosActives = $derived($settingsStore.radios === "true");
  const pathname = $derived(page.url.pathname);
const tabs = $derived(
  resolveTabs(readTabs($settingsStore.library_tabs), courant)
    // 固定的「歌单」按钮已占位，配置里的同名标签不再重复渲染。
    .filter((o) => o.key !== "playlists")
);

function navigateTab(key: LibraryTabKey) {
  const targetId = libraryId ?? currentLibrary?.id;
  if (targetId != null) {
    rememberTab(targetId, key);
    goto(tabLink(targetId, key));
  } else {
    goto("/import");
  }
  sidebarStore.close(); // sur mobile elle recouvre la page
}

// 小窗口只放图标（方形紧凑），大窗口恢复图标 + 文字的胶囊。
const onglet = "relative flex items-center justify-center gap-1.5 lg:gap-2 size-9 lg:size-auto px-0 lg:px-3.5 py-0 lg:py-1.5 rounded-full text-xs lg:text-sm font-medium transition-all duration-200 cursor-pointer shrink-0";
const actif = "bg-emerald-500/10 text-emerald-600 dark:text-emerald-400 shadow-[0_0_0_1px_rgba(16,185,129,0.25)]";
const inactif = "text-neutral-500 hover:text-neutral-800 dark:hover:text-neutral-200 hover:bg-neutral-100 dark:hover:bg-neutral-800/60";
</script>

<!-- Marge de 2 px : le défilement coupait le liseré de l'onglet actif au bord gauche. -->
<div class="flex items-center gap-0.5 lg:gap-1.5 overflow-x-auto scrollbar-none min-w-0 p-0.5">
  <!-- 歌单合集：本地与云端同处一页，来源只是筛选条件。 -->
  <button onclick={() => { goto("/playlists"); sidebarStore.close(); }} class="{onglet} {surPlaylists ? actif : inactif}" aria-label={$t("nav.playlists")} title={$t("nav.playlists")} aria-current={surPlaylists ? "page" : undefined}>
    <Icon icon="material-symbols:queue-music-rounded" width={17} />
    <span class="hidden lg:inline">{$t("nav.playlists")}</span>
  </button>
  <!-- 原侧栏独占的分区：在线音源 / 播客 / 电台。 -->
  <button onclick={() => { goto("/online"); sidebarStore.close(); }} class="{onglet} {pathname.startsWith('/online') && !pathname.startsWith('/online/playlists') ? actif : inactif}" aria-label={$t("online.kicker")} title={$t("online.kicker")} aria-current={pathname.startsWith('/online') && !pathname.startsWith('/online/playlists') ? 'page' : undefined}>
    <Icon icon="material-symbols:cloud-outline-rounded" width={17} />
    <span class="hidden lg:inline">{$t("online.kicker")}</span>
  </button>
  {#if podcastsActifs}
    <button onclick={() => { goto("/podcasts"); sidebarStore.close(); }} class="{onglet} {pathname.startsWith('/podcasts') ? actif : inactif}" aria-label={$t("podcasts.title")} title={$t("podcasts.title")} aria-current={pathname.startsWith('/podcasts') ? 'page' : undefined}>
      <Icon icon="material-symbols:podcasts-rounded" width={17} />
      <span class="hidden lg:inline">{$t("podcasts.title")}</span>
    </button>
  {/if}
  {#if radiosActives}
    <button onclick={() => { goto("/radios"); sidebarStore.close(); }} class="{onglet} {pathname.startsWith('/radios') ? actif : inactif}" aria-label={$t("radios.title")} title={$t("radios.title")} aria-current={pathname.startsWith('/radios') ? 'page' : undefined}>
      <Icon icon="material-symbols:radio-rounded" width={17} />
      <span class="hidden lg:inline">{$t("radios.title")}</span>
    </button>
  {/if}
  {#if tabs.length > 0}<span class="shrink-0 w-px h-4 bg-neutral-300/70 dark:bg-white/10 mx-0.5" aria-hidden="true"></span>{/if}
  {#each tabs as tab (tab.key)}
    <button
      onclick={() => navigateTab(tab.key)}
      class="{onglet} {courant === tab.key ? actif : inactif}"
      aria-label={$t(tab.labelKey)}
      title={$t(tab.labelKey)}
      aria-current={courant === tab.key ? "page" : undefined}
    >
      <Icon icon={tab.icon} width={17} />
      <span class="hidden lg:inline">{$t(tab.labelKey)}</span>

      {#if courant === tab.key}
        <span class="absolute inset-0 rounded-full bg-emerald-500/5 pointer-events-none"></span>
      {/if}
    </button>
  {/each}
</div>
