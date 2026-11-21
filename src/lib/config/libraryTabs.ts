/**
 * 本地库的导航模型：**区块（section）** 是路由，**入口（tab）** 是导航栏上的一格。
 *
 * 曲目 / 艺术家 / 专辑 / 风格 是同一个库的四个视角，撑成一排四个入口太碎
 * （顶部导航被挤满、设置里也要勾四次），所以合并成**一个「音乐库」入口**，
 * 进入后用页内分段控件切换 —— 见 `LibrarySectionSwitch.svelte`。
 * 路由本身不变：`/library/42/albums` 仍可深链、可被搜索结果直接打开。
 */

/** 路由级区块：地址栏里的那一段。 */
export type SectionKey =
  | "tracks"
  | "artists"
  | "albums"
  | "genres"
  | "years"
  | "folders"
  | "mixes"
  | "playlists";

/** 导航入口：合并后的「音乐库」用 `library` 代表上面四个视角。 */
export type LibraryTabKey = "library" | "years" | "folders" | "mixes" | "playlists";

export type LibrarySection = {
  key: SectionKey;
  labelKey: string;
  icon: string;
};

export type LibraryTab = {
  key: LibraryTabKey;
  labelKey: string;
  icon: string;
};

/** 所有区块（含四个被合并的视角），按参考顺序。 */
export const SECTIONS_BIBLIOTHEQUE: LibrarySection[] = [
  { key: "tracks", labelKey: "library.tracks", icon: "material-symbols:music-note-rounded" },
  { key: "artists", labelKey: "library.artists", icon: "material-symbols:mic-external-on-outline-rounded" },
  { key: "albums", labelKey: "library.albums", icon: "material-symbols:album-outline-rounded" },
  { key: "genres", labelKey: "library.genres", icon: "material-symbols:sell-outline-rounded" },
  { key: "years", labelKey: "library.years", icon: "material-symbols:calendar-month-outline-rounded" },
  { key: "folders", labelKey: "nav.folders", icon: "material-symbols:folder-outline-rounded" },
  { key: "mixes", labelKey: "library.mixes", icon: "material-symbols:shuffle-rounded" },
  // Hors bibliothèque（歌单在个人页）：见 `sectionLink`.
  { key: "playlists", labelKey: "nav.playlists", icon: "material-symbols:queue-music-rounded" },
];

/** 合并进「音乐库」入口的四个视角，顺序即页内分段控件的顺序。 */
export const SECTIONS_GROUPE: SectionKey[] = ["tracks", "artists", "albums", "genres"];

/** 点开「音乐库」时的默认落点。 */
export const SECTION_ACCUEIL: SectionKey = "tracks";

const PAR_SECTION = new Map(SECTIONS_BIBLIOTHEQUE.map((o) => [o.key, o]));

/** 该区块是否属于合并后的「音乐库」入口。 */
export function dansGroupe(cle: SectionKey | null | undefined): boolean {
  return !!cle && SECTIONS_GROUPE.includes(cle);
}

/** 某个视角的标签与图标（页内分段控件用）。 */
export function sectionInfo(cle: SectionKey): LibrarySection {
  return PAR_SECTION.get(cle) ?? PAR_SECTION.get(SECTION_ACCUEIL)!;
}

/** 导航栏上的一格，按参考顺序。 */
export const ONGLETS: LibraryTab[] = [
  { key: "library", labelKey: "nav.library", icon: "material-symbols:library-music-outline-rounded" },
  { key: "years", labelKey: "library.years", icon: "material-symbols:calendar-month-outline-rounded" },
  { key: "folders", labelKey: "nav.folders", icon: "material-symbols:folder-outline-rounded" },
  { key: "mixes", labelKey: "library.mixes", icon: "material-symbols:shuffle-rounded" },
  { key: "playlists", labelKey: "nav.playlists", icon: "material-symbols:queue-music-rounded" },
];

/** 所有入口的顺序；勾选后仍在参考顺序里就位。 */
export const ORDRE_ONGLETS: LibraryTabKey[] = ONGLETS.map((o) => o.key);

/** 年份、Mix、歌单默认不勾：再多几格就又回到拥挤的样子。 */
export const ONGLETS_PAR_DEFAUT: LibraryTabKey[] = ORDRE_ONGLETS.filter(
  (c) => c !== "mixes" && c !== "playlists",
);

const PAR_ONGLET = new Map(ONGLETS.map((o) => [o.key, o]));

/** 某个入口的标签与图标。 */
export function ongletInfo(cle: LibraryTabKey): LibraryTab {
  return PAR_ONGLET.get(cle) ?? PAR_ONGLET.get("library")!;
}

/**
 * 合并前的四个区块键 → 现在的入口。老设置里还是这些键，
 * 读设置时一律折成 `library`，否则用户会看到四个勾了却什么都不控制的开关。
 */
const ANCIENS_KEYS: Record<string, LibraryTabKey> = {
  tracks: "library",
  artists: "library",
  albums: "library",
  genres: "library",
};

/** 一个区块地址。歌单不属于某个库。 */
export function sectionLink(libraryId: number, cle: SectionKey): string {
  return cle === "playlists" ? "/playlists" : `/library/${libraryId}/${cle}`;
}

/** 一个入口地址：`library` 回到上次看的那一面，不是死板地回曲目。 */
export function tabLink(libraryId: number, cle: LibraryTabKey): string {
  if (cle === "playlists") return "/playlists";
  if (cle === "library") return sectionLink(libraryId, lastSection(libraryId));
  return `/library/${libraryId}/${cle}`;
}

/**
 * Où les sections sont proposées.
 *
 * « en haut » par défaut, et non « les deux » : les mêmes tuiles aux deux
 * endroits doublaient chaque bouton de navigation, pour la même destination.
 */
export type PlacementOnglets = "sidebar" | "top" | "both";

export const PLACEMENT_PAR_DEFAUT: PlacementOnglets = "top";

export function readPlacement(brut: string | undefined): PlacementOnglets {
  return brut === "sidebar" || brut === "top" || brut === "both"
    ? brut
    : PLACEMENT_PAR_DEFAUT;
}

/** Lit les entrées retenues ; un réglage abîmé (clés inconnues, doublons, vide) retombe sur le défaut. */
export function readTabs(brut: string | undefined): LibraryTabKey[] {
  if (!brut) return [...ONGLETS_PAR_DEFAUT];
  try {
    const v = JSON.parse(brut);
    if (!Array.isArray(v)) return [...ONGLETS_PAR_DEFAUT];
    const sortie: LibraryTabKey[] = [];
    for (const c of v) {
      if (typeof c !== "string") continue;
      // 旧设置里的 tracks/artists/albums/genres 一律折成 library。
      const cle = ANCIENS_KEYS[c] ?? (c as LibraryTabKey);
      if (!PAR_ONGLET.has(cle) || sortie.includes(cle)) continue;
      sortie.push(cle);
    }
    // Toujours dans l'ordre de référence : un nouvel ordre s'applique aussi aux réglages enregistrés.
    sortie.sort((a, b) => ORDRE_ONGLETS.indexOf(a) - ORDRE_ONGLETS.indexOf(b));
    return sortie.length > 0 ? sortie : [...ONGLETS_PAR_DEFAUT];
  } catch {
    return [...ONGLETS_PAR_DEFAUT];
  }
}

/**
 * Les entrées à afficher. `courant` est ajouté même masqué : on arrive sur une
 * année depuis un album, et une barre qui n'indique pas où l'on est ment.
 */
export function resolveTabs(
  cles: LibraryTabKey[],
  courant?: LibraryTabKey | null,
): LibraryTab[] {
  const sortie = cles.map((c) => PAR_ONGLET.get(c)).filter((o): o is LibraryTab => Boolean(o));

  if (courant && PAR_ONGLET.has(courant) && !cles.includes(courant)) {
    // À sa place d'origine : le voir sauter en le cochant désorienterait.
    const rang = ORDRE_ONGLETS.indexOf(courant);
    const avant = sortie.filter((o) => ORDRE_ONGLETS.indexOf(o.key) < rang).length;
    sortie.splice(avant, 0, PAR_ONGLET.get(courant)!);
  }

  return sortie;
}

/** 地址对应的**区块**（路由层）。`null` hors d'une bibliothèque. */
export function ongletCourant(pathname: string): SectionKey | null {
  if (pathname === "/playlists" || pathname.startsWith("/playlist/")) return "playlists";
  const segments = pathname.split("/").filter(Boolean);
  if (segments[0] !== "library") return null;
  const cle = segments[2];
  if (!cle) return "tracks"; // `/library/42` montre les morceaux
  return PAR_SECTION.has(cle as SectionKey) ? (cle as SectionKey) : null;
}

/** 地址对应的**入口**（导航层）：四个视角都归到 `library`。 */
export function ongletBarre(pathname: string): LibraryTabKey | null {
  const section = ongletCourant(pathname);
  if (!section) return null;
  if (section === "playlists") return "playlists";
  return dansGroupe(section) ? "library" : (section as LibraryTabKey);
}

/**
 * Retenu pour rouvrir la bibliothèque là où on l'a laissée.
 *
 * 只记四个视角（它们是「音乐库」入口的内部状态）；年份/文件夹/Mix 是独立入口，
 * 记进去会让「音乐库」跳到一个不属于它的地址。
 */
export function rememberTab(libraryId: number, cle: LibraryTabKey | SectionKey) {
  if (!dansGroupe(cle as SectionKey)) return;
  try {
    localStorage.setItem(`lib-tab-${libraryId}`, cle);
  } catch {
    // Stockage bloqué : on perd la mémoire, pas la navigation.
  }
}

/** 上次看的视角；没记过或记坏了都回曲目。 */
export function lastSection(libraryId: number): SectionKey {
  try {
    const cle = localStorage.getItem(`lib-tab-${libraryId}`) as SectionKey | null;
    if (cle && dansGroupe(cle)) return cle;
  } catch {
    // Voir `rememberTab`.
  }
  return SECTION_ACCUEIL;
}
