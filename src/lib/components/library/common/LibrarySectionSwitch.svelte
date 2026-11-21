<script lang="ts">
  // 「音乐库」入口内部的分段控件：曲目 / 艺术家 / 专辑 / 风格。
  //
  // 这四个是同一个本地库的四个视角（见 `config/libraryTabs.ts`），顶栏只留一格，
  // 切换在这里完成。路由不变：每个视角仍是独立路由，深链、搜索跳转、书签照样能用。
  import { goto } from "$app/navigation";
  import { t } from "#lib/i18n";
  import SegmentedControl from "#lib/components/ui/input/SegmentedControl.svelte";
  import {
    SECTIONS_GROUPE,
    sectionInfo,
    sectionLink,
    rememberTab,
    type SectionKey,
  } from "#lib/config/libraryTabs";

  let { libraryId, section }: { libraryId: number; section: SectionKey } = $props();

  const options = $derived(
    SECTIONS_GROUPE.map((cle) => {
      const o = sectionInfo(cle);
      return { value: cle, label: $t(o.labelKey), icon: o.icon };
    }),
  );

  function changer(valeur: string) {
    const cle = valeur as SectionKey;
    if (cle === section) return;
    rememberTab(libraryId, cle);
    // replace：来回切视角不该把返回栈塞满；reset:false：滚动与焦点由页面自己管。
    goto(sectionLink(libraryId, cle), { replace: true, reset: false });
  }
</script>

<div class="shrink-0 max-w-full overflow-x-auto scrollbar-none px-4 md:px-8 pt-1">
  <SegmentedControl
    variant="plein"
    label={$t("nav.library")}
    value={section}
    {options}
    onchange={changer}
  />
</div>
