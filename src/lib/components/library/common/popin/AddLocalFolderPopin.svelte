<script lang="ts">
  import Icon from "@iconify/svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { portal } from "#lib/helper/portal";
  import { t, currentLocale } from "#lib/i18n";
  import { toasts } from "#lib/stores/ui/toast.store";
  import { pickFolder } from "#lib/services/library/library.service";
  import { libraryStore } from "#lib/stores/library/library.store";
  import { libraryContentStore } from "#lib/stores/library/libraryContent.store";

  type LocalFsItem = {
    name: string;
    path: string;
    is_dir: boolean;
    size: number;
    modified?: string | null;
  };

  type LocalFsListing = {
    current_path: string;
    parent_path: string | null;
    items: LocalFsItem[];
    drives: string[];
    quick_locations: LocalFsItem[];
  };

  let {
    open = $bindable(true),
    libraryId,
    onadded,
  }: {
    open: boolean;
    libraryId: number;
    onadded?: () => void;
  } = $props();

  let currentPath = $state("");
  let customPath = $state("");
  let parentPath = $state<string | null>(null);
  let items = $state<LocalFsItem[]>([]);
  let drives = $state<string[]>([]);
  let quickLocations = $state<LocalFsItem[]>([]);
  let loading = $state(false);
  let adding = $state(false);
  let errorMsg = $state<string | null>(null);

  $effect(() => {
    if (open) {
      loadDir();
    }
  });

  async function loadDir(path?: string) {
    loading = true;
    errorMsg = null;

    try {
      const res = await invoke<LocalFsListing>("list_local_directory", { path: path ?? null });
      currentPath = res.current_path;
      customPath = res.current_path;
      parentPath = res.parent_path;
      items = res.items ?? [];
      drives = res.drives ?? [];
      quickLocations = res.quick_locations ?? [];
    } catch (e: any) {
      console.error("Failed to list local directory:", e);
      errorMsg = typeof e === "string" ? e : (e?.message ?? "无法获取本地目录");
    } finally {
      loading = false;
    }
  }

  function handleGoUp() {
    if (!parentPath) return;
    loadDir(parentPath);
  }

  function handleEnterDir(item: LocalFsItem) {
    if (!item.is_dir) return;
    loadDir(item.path);
  }

  async function handlePickSystem() {
    try {
      const chosen = await pickFolder();
      if (chosen) {
        customPath = chosen;
        loadDir(chosen);
      }
    } catch (e) {
      console.error("Pick system folder failed:", e);
    }
  }

  async function handleConfirmAdd() {
    let target = customPath.trim();
    if (!target) target = currentPath;
    if (!target) return;

    adding = true;
    libraryStore.setImporting(true);
    try {
      await invoke("add_directory", { libraryId, directory: target });
      await libraryContentStore.load(libraryId);
      await libraryStore.refresh();
      toasts.push({
        type: "success",
        title: "本地文件夹已添加",
        message: `正在后台同步并扫描曲目: ${target}`,
      });
      onadded?.();
      open = false;
    } catch (e: any) {
      console.error("Failed to add directory:", e);
      const msg = typeof e === "string" ? e : (e?.message ?? "添加文件夹失败");
      toasts.push({
        type: "error",
        title: "添加文件夹失败",
        message: msg === "deja_en_cours" ? "已有导入任务在运行中，请稍后再试" : msg,
      });
    } finally {
      adding = false;
      libraryStore.setImporting(false);
    }
  }

  // Split path for breadcrumbs
  const breadcrumbs = $derived(() => {
    if (!currentPath) return [];
    const isWindows = /^[a-zA-Z]:\\/.test(currentPath);
    if (isWindows) {
      const driveMatch = currentPath.match(/^([a-zA-Z]:\\)/);
      const drive = driveMatch ? driveMatch[1] : "";
      const rest = currentPath.slice(drive.length);
      const parts = rest.split(/[/\\]/).filter(Boolean);
      const crumbs = [{ name: drive, path: drive }];
      let acc = drive.replace(/[/\\]$/, "");
      for (const p of parts) {
        acc += `\\${p}`;
        crumbs.push({ name: p, path: acc });
      }
      return crumbs;
    } else {
      const parts = currentPath.split("/").filter(Boolean);
      const crumbs = [{ name: "根目录 ( / )", path: "/" }];
      let acc = "";
      for (const p of parts) {
        acc += `/${p}`;
        crumbs.push({ name: p, path: acc });
      }
      return crumbs;
    }
  });
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && (open = false)} />

<div use:portal>
  <div class="fixed inset-0 z-9995 flex items-center justify-center p-4">
    <button
      type="button"
      class="absolute inset-0 bg-black/60 backdrop-blur-sm cursor-default"
      onclick={() => (open = false)}
      aria-label={$t("common.close")}
    ></button>

    <div
      role="dialog"
      aria-modal="true"
      class="relative w-full max-w-2xl max-h-[85vh] flex flex-col overflow-hidden rounded-2xl text-(--rg-tx)
             bg-(--rg-carte) border border-(--rg-bd) dark:border-[#2a312d]
             shadow-[0_24px_60px_-12px_rgba(0,0,0,0.25)] dark:shadow-[0_30px_80px_-20px_rgba(0,0,0,0.9)]"
    >
      <!-- 头部 -->
      <div
        class="shrink-0 flex items-center gap-3 px-6 pt-5 pb-4 border-b border-(--rg-bd)
               bg-linear-135 from-(--rg-g)/12 to-transparent to-60%"
      >
        <span
          class="w-10 h-10 rounded-xl shrink-0 flex items-center justify-center
                 bg-(--rg-gbg) border border-(--rg-gbd) text-(--rg-g)"
        >
          <Icon icon="material-symbols:folder-open-outline-rounded" width="22" />
        </span>
        <div class="flex-1 min-w-0">
          <h2 class="text-[17px] font-extrabold tracking-[-0.01em] leading-tight text-(--rg-tx)">
            添加本地音乐文件夹
          </h2>
          <p class="mt-0.5 text-xs text-(--rg-mu) truncate">
            支持应用内快速浏览选择、识别整轨 CUE / FPL 分轨及内嵌目录封面
          </p>
        </div>
        <button
          type="button"
          class="-mr-1.5 w-8 h-8 shrink-0 rounded-[9px] flex items-center justify-center cursor-pointer transition-colors
                 text-(--rg-mu) hover:bg-(--rg-hover) hover:text-(--rg-tx)"
          onclick={() => (open = false)}
          title={$t("common.close")}
          aria-label={$t("common.close")}
        >
          <Icon icon="material-symbols:close-rounded" width="18" />
        </button>
      </div>

      <!-- 磁盘与快捷位置选择 -->
      {#if drives.length > 0 || quickLocations.length > 0}
        <div class="px-6 py-2.5 border-b border-(--rg-bd) bg-(--rg-carte) flex items-center gap-2 overflow-x-auto smart-scroll text-xs">
          {#if drives.length > 0}
            <span class="text-(--rg-mu2) shrink-0 font-medium">磁盘:</span>
            {#each drives as d}
              {@const isSel = currentPath.toLowerCase().startsWith(d.toLowerCase())}
              <button
                type="button"
                class="px-2.5 py-1 rounded-lg font-semibold shrink-0 transition-colors border
                       {isSel
                         ? 'bg-(--rg-gbg) text-(--rg-g) border-(--rg-gbd)'
                         : 'bg-(--rg-s2) text-(--rg-tx2) border-transparent hover:border-(--rg-bd) hover:text-(--rg-tx)'}"
                onclick={() => loadDir(d)}
              >
                {d}
              </button>
            {/each}
          {/if}

          {#if quickLocations.length > 0}
            <span class="text-(--rg-mu2) shrink-0 ml-2 font-medium">快捷:</span>
            {#each quickLocations as q}
              {@const isSel = currentPath === q.path}
              <button
                type="button"
                class="px-2 py-1 rounded-lg shrink-0 transition-colors flex items-center gap-1 border
                       {isSel
                         ? 'bg-(--rg-gbg) text-(--rg-g) border-(--rg-gbd) font-semibold'
                         : 'bg-(--rg-s2) text-(--rg-tx2) border-transparent hover:border-(--rg-bd) hover:text-(--rg-tx)'}"
                onclick={() => loadDir(q.path)}
                title={q.path}
              >
                <Icon
                  icon={q.name === '音乐'
                    ? 'material-symbols:music-note-rounded'
                    : q.name === '桌面'
                    ? 'material-symbols:desktop-windows-outline-rounded'
                    : 'material-symbols:folder-outline-rounded'}
                  width="14"
                />
                {q.name}
              </button>
            {/each}
          {/if}
        </div>
      {/if}

      <!-- 面包屑导航与路径输入 -->
      <div class="px-6 py-3 border-b border-(--rg-bd) bg-(--rg-creux) flex flex-col gap-2">
        <div class="flex items-center gap-1.5 overflow-x-auto text-xs py-1 smart-scroll">
          <button
            type="button"
            class="px-2 py-1 rounded-lg transition-colors flex items-center gap-1 shrink-0
                   {parentPath ? 'text-(--rg-g) hover:bg-(--rg-gbg) font-medium' : 'text-(--rg-mu2) opacity-50 cursor-not-allowed'}"
            onclick={handleGoUp}
            disabled={!parentPath}
            title="返回上一级"
          >
            <Icon icon="material-symbols:arrow-upward-rounded" width="15" />
            上一级
          </button>
          <span class="text-(--rg-mu2)">|</span>
          {#each breadcrumbs() as crumb, idx}
            {#if idx > 0}
              <Icon icon="material-symbols:chevron-right-rounded" width="14" class="text-(--rg-mu2) shrink-0" />
            {/if}
            <button
              type="button"
              class="px-2 py-0.5 rounded-md transition-colors shrink-0 truncate max-w-44
                     {crumb.path.toLowerCase() === currentPath.toLowerCase()
                       ? 'bg-(--rg-gbg) text-(--rg-g) font-bold'
                       : 'text-(--rg-tx2) hover:bg-(--rg-hover) hover:text-(--rg-tx)'}"
              onclick={() => loadDir(crumb.path)}
            >
              {crumb.name}
            </button>
          {/each}
        </div>

        <div class="flex items-center gap-2">
          <div class="relative flex-1">
            <span class="absolute left-3 top-1/2 -translate-y-1/2 text-(--rg-mu2)">
              <Icon icon="material-symbols:folder-outline-rounded" width="16" />
            </span>
            <input
              type="text"
              bind:value={customPath}
              placeholder="例如: E:\Music 或 D:\Jay Chou"
              class="w-full h-9 pl-9 pr-3 rounded-xl border border-(--rg-bd) bg-(--rg-carte) text-xs font-mono text-(--rg-tx)
                     focus:outline-hidden focus:border-(--rg-g) focus:ring-1 focus:ring-(--rg-g)/30 transition-all"
            />
          </div>
          <button
            type="button"
            class="h-9 px-3 rounded-xl cursor-pointer text-xs font-semibold shrink-0 transition-colors
                   bg-(--rg-s2) text-(--rg-tx2) hover:text-(--rg-tx) hover:bg-(--rg-hover) border border-(--rg-bd)"
            onclick={() => loadDir(customPath)}
            title="跳转到该路径"
          >
            转到
          </button>
        </div>
      </div>

      <!-- 目录浏览区域 -->
      <div class="flex-1 overflow-y-auto px-6 py-3 smart-scroll min-h-60 max-h-96">
        {#if loading}
          <div class="flex flex-col items-center justify-center py-16 text-(--rg-mu)">
            <Icon icon="lucide:loader-2" width="24" class="animate-spin mb-2 text-(--rg-g)" />
            <p class="text-xs">正在读取本地目录...</p>
          </div>
        {:else if errorMsg}
          <div class="flex flex-col items-center justify-center py-12 text-center rounded-2xl border border-dashed border-red-500/30 bg-red-500/5 p-4">
            <Icon icon="material-symbols:error-outline-rounded" width="32" class="text-red-500 mb-2" />
            <p class="text-sm font-semibold text-red-500">读取目录失败</p>
            <p class="text-xs text-(--rg-mu) mt-1 max-w-md break-all">{errorMsg}</p>
            <button
              type="button"
              class="mt-3 px-3 py-1.5 rounded-xl text-xs font-semibold bg-(--rg-g) text-(--rg-on-g) hover:brightness-110 transition"
              onclick={() => loadDir(currentPath)}
            >
              重试
            </button>
          </div>
        {:else if items.length === 0}
          <div class="flex flex-col items-center justify-center py-14 text-center rounded-2xl border border-dashed border-(--rg-bd2) bg-(--rg-creux)">
            <Icon icon="material-symbols:folder-open-outline-rounded" width="32" class="text-(--rg-mu2) mb-2" />
            <p class="text-sm font-semibold text-(--rg-tx2)">当前目录下无子文件夹或音频文件</p>
            <p class="text-xs text-(--rg-mu) mt-0.5">您可以直接点击下方按钮将此文件夹添加进音乐库</p>
          </div>
        {:else}
          <div class="grid grid-cols-1 gap-1">
            {#each items as item}
              <button
                type="button"
                class="w-full flex items-center gap-3 px-3 py-2 rounded-xl text-left transition-colors cursor-pointer
                       {item.is_dir ? 'hover:bg-(--rg-gbg)/40 text-(--rg-tx)' : 'text-(--rg-mu) hover:bg-(--rg-s2)'}"
                onclick={() => {
                  if (item.is_dir) {
                    handleEnterDir(item);
                  } else {
                    customPath = item.path;
                  }
                }}
              >
                <span class="w-8 h-8 rounded-lg shrink-0 flex items-center justify-center {item.is_dir ? 'bg-(--rg-gbg) text-(--rg-g)' : 'bg-(--rg-s2) text-(--rg-mu2)'}">
                  <Icon
                    icon={item.is_dir
                      ? 'material-symbols:folder-rounded'
                      : item.name.endsWith('.cue') || item.name.endsWith('.fpl')
                      ? 'material-symbols:album-outline-rounded'
                      : 'material-symbols:music-note-rounded'}
                    width="18"
                  />
                </span>
                <div class="flex-1 min-w-0">
                  <div class="flex items-center gap-2">
                    <span class="text-xs font-semibold truncate {item.is_dir ? 'text-(--rg-tx)' : 'text-(--rg-tx2)'}">
                      {item.name}
                    </span>
                    {#if item.name.toLowerCase().endsWith('.cue')}
                      <span class="px-1.5 py-0.2 rounded text-[10px] font-bold bg-amber-500/15 text-amber-500">CUE</span>
                    {:else if item.name.toLowerCase().endsWith('.fpl')}
                      <span class="px-1.5 py-0.2 rounded text-[10px] font-bold bg-emerald-500/15 text-emerald-500">FPL</span>
                    {/if}
                  </div>
                  <span class="text-[10px] font-mono text-(--rg-mu2)">
                    {item.is_dir ? '文件夹' : `${(item.size / 1024 / 1024).toFixed(1)} MB`}
                    {#if item.modified} · {item.modified}{/if}
                  </span>
                </div>
                {#if item.is_dir}
                  <Icon icon="material-symbols:chevron-right-rounded" width="16" class="text-(--rg-mu2) shrink-0" />
                {/if}
              </button>
            {/each}
          </div>
        {/if}
      </div>

      <!-- 底部操作栏 -->
      <div class="shrink-0 flex items-center justify-between gap-3 px-6 py-3.5 border-t border-(--rg-bd) bg-(--rg-creux)">
        <div class="flex items-center gap-2 text-xs text-(--rg-mu) min-w-0 flex-1">
          <span class="shrink-0 font-semibold text-(--rg-tx2)">将添加:</span>
          <span class="font-mono text-(--rg-g) truncate" title={customPath}>{customPath}</span>
        </div>

        <div class="flex items-center gap-2 shrink-0">
          <button
            type="button"
            class="h-9 px-3 rounded-xl cursor-pointer text-xs font-medium transition-colors border border-(--rg-bd)
                   text-(--rg-mu) hover:text-(--rg-tx) hover:bg-(--rg-s2) flex items-center gap-1.5"
            onclick={handlePickSystem}
            title="打开系统原生文件选择窗口"
          >
            <Icon icon="material-symbols:open-in-new-rounded" width="15" />
            系统窗口选择
          </button>
          <button
            type="button"
            class="h-10 px-4 rounded-xl cursor-pointer text-sm font-semibold transition-colors
                   text-(--rg-tx2) hover:bg-(--rg-hover) hover:text-(--rg-tx)"
            onclick={() => (open = false)}
            disabled={adding}
          >
            {$t("common.cancel")}
          </button>
          <button
            type="button"
            class="flex items-center gap-2 h-10 px-5 rounded-xl cursor-pointer text-sm font-bold transition
                   bg-(--rg-g) text-(--rg-on-g) hover:brightness-110 disabled:opacity-50 disabled:cursor-not-allowed shadow-sm"
            onclick={handleConfirmAdd}
            disabled={adding}
          >
            {#if adding}
              <Icon icon="lucide:loader-2" width="16" class="animate-spin" />
              正在添加...
            {:else}
              <Icon icon="material-symbols:check-rounded" width="18" />
              确定添加此文件夹
            {/if}
          </button>
        </div>
      </div>
    </div>
  </div>
</div>
