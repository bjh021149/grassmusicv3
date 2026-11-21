<script lang="ts">
import Icon from "@iconify/svelte";
import { goto } from "$app/navigation";
import { page } from "$app/state";
import { t } from "#lib/i18n";
import { libraryStore } from "#lib/stores/library/library.store";
import { settingsStore } from "#lib/stores/settings/settings.store";
import { sidebarStore } from "#lib/stores/ui/sidebar.store";
import {
  readTabs,
  tabLink,
  readPlacement,
  rememberTab,
  ongletBarre,
  resolveTabs,
} from "#lib/config/libraryTabs";

let { replie = false }: { replie?: boolean } = $props();

type Tuile = { cle: string; label: string; icone: string; actif: boolean; aller: () => void };

const pathname = $derived(page.url.pathname);
// 入口层：四个视角都归到「音乐库」那一格。
const ouvert = $derived(ongletBarre(pathname));
const libraryId = $derived($libraryStore.librarySelected?.id ?? null);

// « Les deux » = barre latérale + onglets en haut. En haut seul, l'accueil et les
// sections sont dans la barre d'onglets : plus aucune tuile ici.
const tuiles = $derived.by((): Tuile[] => {
  if (readPlacement($settingsStore.library_tabs_position) === "top") return [];
  const accueil: Tuile = {
    cle: "home", label: $t("nav.home"), icone: "material-symbols:home-outline-rounded",
    actif: pathname === "/", aller: () => nav("/"),
  };
  // 歌单固定第二格：所有来源的歌单合集，不随「库内标签」勾选开关。
  const playlists: Tuile = {
    cle: "playlists", label: $t("nav.playlists"), icone: "material-symbols:queue-music-rounded",
    actif: pathname === "/playlists" || pathname.startsWith("/playlist/") || pathname.startsWith("/online/playlists"),
    aller: () => nav("/playlists"),
  };
  const id = libraryId;
  // Bibliothèque distante : pas de vue Dossiers.
  const onglets = resolveTabs(readTabs($settingsStore.library_tabs))
    .filter((o) => o.key !== "playlists")
    .filter((o) => !($libraryStore.librarySelected?.server_id && o.key === "folders"));

  // Sans bibliothèque, les sections mènent à l'import ; les playlists restent accessibles.
  if (id == null) {
    const section = pathname === "/import" ? page.url.searchParams.get("section") : null;
    return [accueil, playlists, ...onglets.map((o) => ({
      cle: o.key, label: $t(o.labelKey), icone: o.icon,
      // « 音乐库 » n'est pas une section : l'import démarre sur les morceaux.
      actif: section === (o.key === "library" ? "tracks" : o.key),
      aller: () => nav(`/import?section=${o.key === "library" ? "tracks" : o.key}`),
    }))];
  }

  return [accueil, playlists, ...onglets.map((o) => ({
    cle: o.key, label: $t(o.labelKey), icone: o.icon, actif: ouvert === o.key,
    aller: () => { rememberTab(id, o.key); nav(tabLink(id, o.key)); },
  }))];
});

function nav(path: string) {
  goto(path);
  sidebarStore.close();
}
</script>

{#if tuiles.length > 0}
<nav class="grid {replie ? 'grid-cols-[48px] gap-1.5 justify-center' : 'grid-cols-3 gap-1.5'}">
  {#each tuiles as tuile (tuile.cle)}
    <button
      type="button"
      class="flex flex-col items-center justify-center gap-1 rounded-xl border cursor-pointer transition-colors
             text-xs font-semibold {replie ? 'w-12 h-12' : 'h-16.5 px-1'}
             {tuile.actif
               ? 'bg-(--sb-gbg) border-(--sb-gbd) text-(--sb-g)'
               : 'bg-(--sb-s1) border-(--sb-bd) text-(--sb-tx2) hover:border-(--sb-bd2) hover:text-(--sb-tx)'}"
      onclick={tuile.aller}
      title={tuile.label}
      aria-current={tuile.actif ? "page" : undefined}
    >
      <Icon icon={tuile.icone} width="22" class="sb-icone" />
      {#if !replie}
        <span class="max-w-full truncate">{tuile.label}</span>
      {/if}
    </button>
  {/each}
</nav>
{/if}
